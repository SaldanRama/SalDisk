//! Pemanggilan langsung ke Windows API. Semua `unsafe` ada di berkas ini.
//! Path selalu diberi awalan \\?\ agar path panjang tetap terbaca.

use std::collections::HashSet;
use std::ptr::{null, null_mut};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR};
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::Storage::Packaging::Appx::{GetCurrentPackageFamilyName, GetCurrentPackagePath};
use windows_sys::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Memory::{CreateFileMappingW, GetProcessHeap, HeapCompact, MapViewOfFile, FILE_MAP_READ, PAGE_READONLY};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const ATTR_READONLY: u32 = FILE_ATTRIBUTE_READONLY;
pub const ATTR_SYSTEM: u32 = FILE_ATTRIBUTE_SYSTEM;
pub const ATTR_DIR: u32 = FILE_ATTRIBUTE_DIRECTORY;
pub const ATTR_REPARSE: u32 = FILE_ATTRIBUTE_REPARSE_POINT;
pub const ATTR_SPARSE: u32 = FILE_ATTRIBUTE_SPARSE_FILE;
pub const ATTR_COMPRESSED: u32 = FILE_ATTRIBUTE_COMPRESSED;
pub const ATTR_OFFLINE: u32 = FILE_ATTRIBUTE_OFFLINE;
pub const ATTR_RECALL_OPEN: u32 = 0x40000;
pub const ATTR_RECALL_DATA: u32 = 0x400000;
/// Bit pada reparse tag yang menandai junction dan symlink.
const NAME_SURROGATE: u32 = 0x2000_0000;

pub const DAY: i64 = 864_000_000_000;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn from_wide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())])
}

unsafe fn from_ptr(p: *const u16) -> String {
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

pub fn long(path: &str) -> String {
    if path.starts_with(r"\\?\") {
        path.to_string()
    } else if let Some(rest) = path.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{rest}")
    } else {
        format!(r"\\?\{path}")
    }
}

fn wlong(path: &str) -> Vec<u16> {
    wide(&long(path))
}

fn ticks(t: FILETIME) -> i64 {
    ((t.dwHighDateTime as i64) << 32) | t.dwLowDateTime as i64
}

/// Waktu sekarang sebagai FILETIME (satuan 100 nanodetik sejak 1601, UTC).
pub fn now() -> i64 {
    let mut t = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    unsafe { GetSystemTimeAsFileTime(&mut t) };
    ticks(t)
}

/// [tahun, bulan, hari, jam, menit, detik] waktu setempat.
pub fn local_time(t: i64) -> [u16; 6] {
    let f = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    unsafe {
        let mut utc: SYSTEMTIME = std::mem::zeroed();
        let mut loc: SYSTEMTIME = std::mem::zeroed();
        FileTimeToSystemTime(&f, &mut utc);
        SystemTimeToTzSpecificLocalTime(null(), &utc, &mut loc);
        [loc.wYear, loc.wMonth, loc.wDay, loc.wHour, loc.wMinute, loc.wSecond]
    }
}

// ---------------------------------------------------------------- membaca

pub struct Entry {
    /// None bila nama berisi karakter yang tidak sah; file seperti itu hanya dihitung, tidak pernah ditawarkan.
    pub name: Option<String>,
    pub attr: u32,
    pub size: u64,
    pub created: i64,
    pub accessed: i64,
    pub written: i64,
    tag: u32,
}

impl Entry {
    fn new(d: &WIN32_FIND_DATAW) -> Entry {
        let n = d.cFileName.iter().position(|&c| c == 0).unwrap_or(d.cFileName.len());
        Entry {
            name: String::from_utf16(&d.cFileName[..n]).ok(),
            attr: d.dwFileAttributes,
            size: ((d.nFileSizeHigh as u64) << 32) | d.nFileSizeLow as u64,
            created: ticks(d.ftCreationTime),
            accessed: ticks(d.ftLastAccessTime),
            written: ticks(d.ftLastWriteTime),
            tag: d.dwReserved0,
        }
    }

    pub fn is_dir(&self) -> bool {
        self.attr & ATTR_DIR != 0
    }

    /// Junction atau symlink: menunjuk ke tempat lain.
    pub fn is_link(&self) -> bool {
        self.attr & ATTR_REPARSE != 0 && self.tag & NAME_SURROGATE != 0
    }
}

/// Baca isi satu folder. Err berisi kode error Windows.
pub fn read_dir(path: &str, mut each: impl FnMut(Entry) -> bool) -> Result<(), u32> {
    let pattern = if path.ends_with('\\') { format!("{path}*") } else { format!("{path}\\*") };
    unsafe {
        let mut d: WIN32_FIND_DATAW = std::mem::zeroed();
        let h = FindFirstFileExW(
            wlong(&pattern).as_ptr(),
            FindExInfoBasic,
            &mut d as *mut _ as *mut _,
            FindExSearchNameMatch,
            null(),
            FIND_FIRST_EX_LARGE_FETCH,
        );
        if h == INVALID_HANDLE_VALUE {
            return Err(GetLastError());
        }
        loop {
            let e = Entry::new(&d);
            let dots = matches!(e.name.as_deref(), Some(".") | Some(".."));
            if !dots && !each(e) {
                break;
            }
            if FindNextFileW(h, &mut d) == 0 {
                break;
            }
        }
        FindClose(h);
    }
    Ok(())
}

/// Data terbaru satu file atau folder. None bila sudah tidak ada.
pub fn stat(path: &str) -> Option<Entry> {
    unsafe {
        let mut d: WIN32_FIND_DATAW = std::mem::zeroed();
        let h = FindFirstFileExW(wlong(path).as_ptr(), FindExInfoBasic, &mut d as *mut _ as *mut _, FindExSearchNameMatch, null(), 0);
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        FindClose(h);
        Some(Entry::new(&d))
    }
}

pub fn exists(path: &str) -> bool {
    unsafe { GetFileAttributesW(wlong(path).as_ptr()) != INVALID_FILE_ATTRIBUTES }
}

/// True hanya bila Windows memastikan file itu tidak ada, bukan sekadar tidak boleh dibaca.
pub fn missing(path: &str) -> bool {
    !exists(path) && matches!(unsafe { GetLastError() }, 2 | 3)
}

/// Program yang dibuka oleh sebuah pintasan (.lnk). None bila pintasannya tidak menyimpan path biasa.
pub fn shortcut_target(path: &str) -> Option<String> {
    let b = std::fs::read(path).ok()?;
    let int = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize);
    let flags = int(20)?;
    let mut at = 76;
    if int(0)? != 76 || flags & 2 == 0 {
        return None;
    }
    if flags & 1 != 0 {
        at += 2 + u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize;
    }
    if int(at + 4)? >= 0x24 {
        let from = at + int(at + 28)?;
        let wide: Vec<u16> = b.get(from..)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        return Some(String::from_utf16_lossy(&wide)).filter(|s| !s.is_empty());
    }
    let local = int(at + 16)?;
    let raw: Vec<u8> = b.get(at + local..)?.iter().copied().take_while(|c| *c != 0).collect();
    // Huruf di luar ASCII bergantung pada bahasa Windows, jadi tidak ditebak.
    (local != 0 && raw.is_ascii() && !raw.is_empty()).then(|| String::from_utf8_lossy(&raw).into_owned())
}

pub fn size_on_disk(path: &str, fallback: u64) -> u64 {
    unsafe {
        let mut high = 0;
        let low = GetCompressedFileSizeW(wlong(path).as_ptr(), &mut high);
        if low == INVALID_FILE_SIZE && GetLastError() != 0 {
            return fallback;
        }
        ((high as u64) << 32) | low as u64
    }
}

/// Buka file untuk dibaca tanpa mengubah tanggal "terakhir diakses", karena saran bergantung padanya.
pub fn open_quietly(path: &str) -> Option<std::fs::File> {
    use std::os::windows::io::FromRawHandle;
    unsafe {
        let h = CreateFileW(
            wlong(path).as_ptr(),
            GENERIC_READ | FILE_WRITE_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        // Nilai khusus Windows: jangan perbarui waktu akses selama handle ini terbuka.
        let keep = FILETIME { dwLowDateTime: u32::MAX, dwHighDateTime: u32::MAX };
        SetFileTime(h, null(), &keep, null());
        Some(std::fs::File::from_raw_handle(h as _))
    }
}

// ---------------------------------------------------------------- menghapus

/// Hapus permanen hanya bila tidak ada program yang sedang membuka file itu: file dibuka tanpa berbagi akses,
/// lalu Windows menghapusnya saat handle ditutup.
pub fn delete_exclusive(path: &str) -> Result<(), u32> {
    let p = wlong(path);
    unsafe {
        let attr = GetFileAttributesW(p.as_ptr());
        let readonly = attr != INVALID_FILE_ATTRIBUTES && attr & ATTR_READONLY != 0;
        if readonly {
            SetFileAttributesW(p.as_ptr(), attr & !ATTR_READONLY);
        }
        let flags = FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_OPEN_REPARSE_POINT;
        let h = CreateFileW(p.as_ptr(), DELETE, 0, null(), OPEN_EXISTING, flags, null_mut());
        if h == INVALID_HANDLE_VALUE {
            let error = GetLastError();
            if readonly {
                SetFileAttributesW(p.as_ptr(), attr);
            }
            return Err(error);
        }
        CloseHandle(h);
    }
    if exists(path) {
        Err(ERROR_SHARING_VIOLATION)
    } else {
        Ok(())
    }
}

/// Apakah file sedang dibuka program lain. Tidak mengubah apa pun.
pub fn in_use(path: &str) -> bool {
    unsafe {
        let h = CreateFileW(wlong(path).as_ptr(), DELETE, 0, null(), OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT, null_mut());
        if h == INVALID_HANDLE_VALUE {
            return GetLastError() == ERROR_SHARING_VIOLATION;
        }
        CloseHandle(h);
        false
    }
}

/// Windows sendiri menolak bila folder masih berisi.
pub fn remove_empty_dir(path: &str) -> bool {
    unsafe { RemoveDirectoryW(wlong(path).as_ptr()) != 0 }
}

/// Inisialisasi COM untuk thread yang memakai Recycle Bin.
pub struct Com;

impl Com {
    pub fn new() -> Com {
        unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
        Com
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

pub fn send_to_recycle_bin(paths: &[String]) {
    let mut from: Vec<u16> = Vec::new();
    for p in paths {
        from.extend(p.encode_utf16());
        from.push(0);
    }
    from.push(0);
    unsafe {
        let mut op: SHFILEOPSTRUCTW = std::mem::zeroed();
        op.wFunc = FO_DELETE;
        op.pFrom = from.as_ptr();
        op.fFlags = (FOF_SILENT | FOF_NOCONFIRMATION | FOF_ALLOWUNDO | FOF_NOERRORUI | FOF_WANTNUKEWARNING) as u16;
        SHFileOperationW(&mut op);
    }
}

/// (byte, jumlah item) di Recycle Bin sebuah drive.
pub fn query_recycle_bin(root: &str) -> (u64, u64) {
    unsafe {
        let mut info: SHQUERYRBINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHQUERYRBINFO>() as u32;
        if SHQueryRecycleBinW(wide(root).as_ptr(), &mut info) != 0 {
            return (0, 0);
        }
        (info.i64Size.max(0) as u64, info.i64NumItems.max(0) as u64)
    }
}

pub fn empty_recycle_bin(root: &str) {
    unsafe { SHEmptyRecycleBinW(null_mut(), wide(root).as_ptr(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) };
}

/// Sisa ruang Recycle Bin sebuah drive. 0 berarti drive itu langsung menghapus permanen.
pub fn recycle_bin_room(root: &str) -> u64 {
    if drive_type(root) != DRIVE_FIXED {
        return 0;
    }
    let assumed = drive_space(root).0 / 20; // perkiraan rendah bila Windows belum menyimpan pengaturannya
    let mut name = [0u16; 64];
    if unsafe { GetVolumeNameForVolumeMountPointW(wide(root).as_ptr(), name.as_mut_ptr(), 64) } == 0 {
        return 0;
    }
    let name = from_wide(&name);
    let capacity = match (name.find('{'), name.find('}')) {
        (Some(a), Some(b)) if a < b => {
            let key = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{}", &name[a..=b]);
            match winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(key) {
                Err(_) => assumed,
                Ok(k) if k.get_value::<u32, _>("NukeOnDelete").unwrap_or(0) != 0 => 0,
                Ok(k) => k.get_value::<u32, _>("MaxCapacity").map(|mb| mb as u64 * 1024 * 1024).unwrap_or(assumed),
            }
        }
        _ => assumed,
    };
    capacity.saturating_sub(query_recycle_bin(root).0)
}

// ---------------------------------------------------------------- drive

pub const DRIVE_REMOVABLE: u32 = 2;
pub const DRIVE_FIXED: u32 = 3;

pub fn drive_type(root: &str) -> u32 {
    unsafe { GetDriveTypeW(wide(root).as_ptr()) }
}

/// (total, kosong)
pub fn drive_space(root: &str) -> (u64, u64) {
    let (mut total, mut free) = (0, 0);
    unsafe { GetDiskFreeSpaceExW(wide(root).as_ptr(), null_mut(), &mut total, &mut free) };
    (total, free)
}

pub fn volume_label(root: &str) -> String {
    let mut name = [0u16; 261];
    unsafe { GetVolumeInformationW(wide(root).as_ptr(), name.as_mut_ptr(), 261, null_mut(), null_mut(), null_mut(), null_mut(), 0) };
    from_wide(&name)
}

pub fn drive_roots() -> Vec<String> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| format!("{}:\\", (b'A' + i) as char)).collect()
}

// ---------------------------------------------------------------- lingkungan

pub fn known_folder(id: &GUID) -> Option<String> {
    unsafe {
        let mut p = null_mut();
        let ok = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY as u32, null_mut(), &mut p) == 0;
        let s = if ok { Some(from_ptr(p)) } else { None };
        CoTaskMemFree(p as _);
        s
    }
}

fn each_process(mut f: impl FnMut(&PROCESSENTRY32W)) {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            f(&e);
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
}

/// Nama program yang sedang berjalan, huruf kecil, tanpa ".exe".
pub fn running_programs() -> HashSet<String> {
    let mut set = HashSet::new();
    each_process(|e| {
        let n = from_wide(&e.szExeFile).to_lowercase();
        set.insert(n.strip_suffix(".exe").unwrap_or(&n).to_string());
    });
    set
}

/// Waktu proses tertua di sesi ini dimulai, kira-kira sama dengan waktu login.
pub fn logon_time() -> i64 {
    let mut first = now();
    let mut mine = 0;
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut mine) };
    each_process(|e| unsafe {
        let mut session = u32::MAX;
        if ProcessIdToSessionId(e.th32ProcessID, &mut session) == 0 || session != mine {
            return;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, e.th32ProcessID);
        if h.is_null() {
            return;
        }
        let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut a, mut b, mut c, mut d) = (z, z, z, z);
        if GetProcessTimes(h, &mut a, &mut b, &mut c, &mut d) != 0 && ticks(a) > 0 {
            first = first.min(ticks(a));
        }
        CloseHandle(h);
    });
    first
}

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

/// Buka file, folder, atau alamat pengaturan lewat Windows.
pub fn launch(file: &str, args: &str, as_admin: bool) -> bool {
    let verb = wide(if as_admin { "runas" } else { "open" });
    unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), wide(file).as_ptr(), wide(args).as_ptr(), null(), SW_SHOWNORMAL) as isize > 32 }
}

fn package(read: unsafe extern "system" fn(*mut u32, *mut u16) -> u32) -> Option<String> {
    let mut n = 0u32;
    unsafe { read(&mut n, null_mut()) };
    let mut b = vec![0u16; n as usize];
    (n > 1 && unsafe { read(&mut n, b.as_mut_ptr()) } == 0).then(|| String::from_utf16_lossy(&b[..n as usize - 1]))
}

/// Alamat untuk membuka SalDisk lagi. Versi Microsoft Store pindah folder tiap kali diperbarui,
/// jadi dipakai nama tetap yang disediakan Windows.
pub fn me() -> String {
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let fixed = || {
        let local = known_folder(&FOLDERID_LocalAppData)?;
        stable_name(&exe, &package(GetCurrentPackagePath)?, &package(GetCurrentPackageFamilyName)?, &local)
    };
    fixed().filter(|p| exists(p)).unwrap_or(exe)
}

/// None bila .exe ini bukan bagian dari paket itu, misalnya dibuka oleh aplikasi Store lain.
pub fn stable_name(exe: &str, package: &str, family: &str, local: &str) -> Option<String> {
    let inside = exe.to_lowercase().strip_prefix(&package.to_lowercase()).is_some_and(|r| r.starts_with('\\'));
    inside.then(|| format!(r"{local}\Microsoft\WindowsApps\{family}\SalDisk.exe"))
}

pub fn message_box(text: &str) {
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("SalDisk").as_ptr(), MB_OK | MB_ICONERROR) };
}

/// Apakah pengguna mengizinkan animasi di pengaturan aksesibilitas Windows.
pub fn animations_enabled() -> bool {
    let mut on: i32 = 1;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut _ as *mut _, 0) };
    on != 0
}

/// Petakan file Windows yang dipakai bersama (huruf) tanpa menyalinnya ke memori aplikasi. Berlaku sampai aplikasi ditutup.
pub fn map_file(path: &str) -> Option<&'static [u8]> {
    let size = stat(path)?.size as usize;
    unsafe {
        let h = CreateFileW(wlong(path).as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, null(), OPEN_EXISTING, 0, null_mut());
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let map = CreateFileMappingW(h, null(), PAGE_READONLY, 0, 0, null());
        CloseHandle(h);
        if map.is_null() {
            return None;
        }
        let view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
        CloseHandle(map);
        (!view.Value.is_null() && size > 0).then(|| std::slice::from_raw_parts(view.Value as *const u8, size))
    }
}

/// Kembalikan memori bekas pemindaian ke Windows.
pub fn release_memory() {
    unsafe {
        HeapCompact(GetProcessHeap(), 0);
    }
}

/// Samakan warna judul jendela dengan aplikasinya. Windows 10 mengabaikannya.
pub fn caption_color(hwnd: isize, r: u8, g: u8, b: u8) {
    let color = u32::from_le_bytes([r, g, b, 0]);
    unsafe {
        DwmSetWindowAttribute(hwnd as HWND, DWMWA_CAPTION_COLOR as u32, &color as *const u32 as *const _, 4);
    }
}

/// Windows berbahasa Indonesia, atau wilayahnya diatur ke Indonesia.
pub fn speaks_indonesian() -> bool {
    use windows_sys::Win32::Globalization::{GetUserDefaultLCID, GetUserDefaultUILanguage};
    let indonesian = |id: u32| id & 0x3FF == 0x21;
    unsafe { indonesian(GetUserDefaultUILanguage() as u32) || indonesian(GetUserDefaultLCID()) }
}

/// Mode aplikasi yang dipilih di Pengaturan Windows. Windows tanpa pengaturan ini dianggap terang.
pub fn prefers_dark() -> bool {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    key.and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme")).is_ok_and(|v| v == 0)
}

// ---------------------------------------------------------------- pratinjau

/// Gambar kecil sebuah file dari Windows, sama dengan yang tampak di Explorer: (lebar, tinggi, RGBA dikalikan alfa).
/// None bila jenis filenya tidak punya gambar kecil. Thread pemanggil harus sudah menyiapkan `Com`.
pub fn thumbnail(path: &str, side: i32) -> Option<(usize, usize, Vec<u8>)> {
    use windows_sys::Win32::Graphics::Gdi::*;
    const FACTORY: GUID = GUID::from_u128(0xbcc18b79_ba16_442f_80c4_8a59c30c463b);
    const THUMBNAIL_ONLY: i32 = 8;
    type GetImage = unsafe extern "system" fn(*mut std::ffi::c_void, SIZE, i32, *mut HBITMAP) -> i32;
    type Release = unsafe extern "system" fn(*mut std::ffi::c_void) -> u32;
    let before = stat(path)?;
    let out = unsafe {
        let mut item: *mut std::ffi::c_void = null_mut();
        if SHCreateItemFromParsingName(wide(path).as_ptr(), null_mut(), &FACTORY, &mut item) < 0 || item.is_null() {
            return None;
        }
        // IShellItemImageFactory: QueryInterface, AddRef, Release, GetImage.
        let table = *(item as *const *const [usize; 4]);
        let mut map: HBITMAP = null_mut();
        let get: GetImage = std::mem::transmute((*table)[3]);
        let ok = get(item, SIZE { cx: side, cy: side }, THUMBNAIL_ONLY, &mut map) >= 0;
        std::mem::transmute::<usize, Release>((*table)[2])(item);
        if !ok || map.is_null() {
            return None;
        }
        let mut b: BITMAP = std::mem::zeroed();
        GetObjectW(map, std::mem::size_of::<BITMAP>() as i32, &mut b as *mut _ as *mut _);
        let (w, h) = (b.bmWidth, b.bmHeight.abs());
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (w, -h);
        (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
        let mut px = vec![0u8; if w > 0 && h > 0 && w <= 4096 && h <= 4096 { (w * h * 4) as usize } else { 0 }];
        let dc = CreateCompatibleDC(null_mut());
        let lines = if px.is_empty() { 0 } else { GetDIBits(dc, map, 0, h as u32, px.as_mut_ptr() as *mut _, &mut info, DIB_RGB_COLORS) };
        DeleteDC(dc);
        DeleteObject(map);
        (lines == h && lines > 0).then_some((w as usize, h as usize, px))
    };
    // Membaca file untuk pratinjau tidak boleh membuatnya tampak baru dipakai, karena saran bergantung padanya.
    set_times(path, None, Some(before.accessed));
    let (w, h, mut px) = out?;
    // Sebagian jenis file tidak mengisi alfa sama sekali.
    let opaque = px.chunks_exact(4).all(|p| p[3] == 0);
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        if opaque {
            p[3] = 255;
        }
    }
    Some((w, h, px))
}

/// Jendela pilih folder milik Windows, dibuka di folder `start`. Menunggu sampai ditutup; None bila dibatalkan.
/// Thread pemanggil harus sudah menyiapkan `Com`.
pub fn pick_folder(owner: isize, start: &str, title: &str) -> Option<String> {
    use std::ffi::c_void;
    use windows_sys::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    const DIALOG: GUID = GUID::from_u128(0xdc1c5a9c_e88a_4dde_a5a1_60f82a20aef7);
    const OPEN: GUID = GUID::from_u128(0xd57c7288_d4ad_4768_be02_9d969532d960);
    const ITEM: GUID = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    type Number = unsafe extern "system" fn(*mut c_void, u32) -> i32;
    type Object = unsafe extern "system" fn(*mut c_void, *const c_void) -> i32;
    type Fetch = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
    type Name = unsafe extern "system" fn(*mut c_void, i32, *mut *mut u16) -> i32;
    unsafe {
        /// Alamat fungsi ke-`n` milik sebuah objek COM.
        unsafe fn method(object: *mut c_void, n: usize) -> usize {
            *(*(object as *const *const usize)).add(n)
        }
        let release = |o: *mut c_void| std::mem::transmute::<usize, Release>(method(o, 2))(o);
        let mut d: *mut c_void = null_mut();
        if CoCreateInstance(&DIALOG, null_mut(), CLSCTX_INPROC_SERVER, &OPEN, &mut d) < 0 || d.is_null() {
            return None;
        }
        // Urutan fungsi IFileOpenDialog: 3 Show, 9 SetOptions, 12 SetFolder, 17 SetTitle, 20 GetResult.
        std::mem::transmute::<usize, Number>(method(d, 9))(d, (FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR) as u32);
        let title = wide(title);
        std::mem::transmute::<usize, Object>(method(d, 17))(d, title.as_ptr() as *const _);
        let mut item: *mut c_void = null_mut();
        if SHCreateItemFromParsingName(wide(start).as_ptr(), null_mut(), &ITEM, &mut item) >= 0 && !item.is_null() {
            std::mem::transmute::<usize, Object>(method(d, 12))(d, item);
            release(item);
        }
        let mut out = None;
        let mut picked: *mut c_void = null_mut();
        if std::mem::transmute::<usize, Object>(method(d, 3))(d, owner as *const _) >= 0
            && std::mem::transmute::<usize, Fetch>(method(d, 20))(d, &mut picked) >= 0
            && !picked.is_null()
        {
            let mut name: *mut u16 = null_mut();
            // IShellItem: 5 GetDisplayName.
            if std::mem::transmute::<usize, Name>(method(picked, 5))(picked, SIGDN_FILESYSPATH, &mut name) >= 0 && !name.is_null() {
                let n = (0..).take_while(|&i| *name.add(i) != 0).count();
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(name, n)));
                CoTaskMemFree(name as *const _);
            }
            release(picked);
        }
        release(d);
        out
    }
}

/// Apakah file baru boleh dibuat di folder ini. Dicoba dengan file kosong yang langsung hilang.
pub fn can_write(dir: &str) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    let probe = format!(r"{}\saldisk-{}.tmp", dir.trim_end_matches('\\'), std::process::id());
    std::fs::OpenOptions::new().write(true).create_new(true).custom_flags(FILE_FLAG_DELETE_ON_CLOSE).open(long(&probe)).is_ok()
}

/// Ubah waktu dibuat dan waktu terakhir diakses. None berarti dibiarkan.
pub fn set_times(path: &str, created: Option<i64>, accessed: Option<i64>) -> bool {
    let time = |t: i64| FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let (c, a) = (created.map(time), accessed.map(time));
    unsafe {
        let all = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let h = CreateFileW(wlong(path).as_ptr(), FILE_WRITE_ATTRIBUTES, all, null(), OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, null_mut());
        if h == INVALID_HANDLE_VALUE {
            return false;
        }
        let ok = SetFileTime(h, c.as_ref().map_or(null(), |t| t), a.as_ref().map_or(null(), |t| t), null()) != 0;
        CloseHandle(h);
        ok
    }
}

// ---------------------------------------------------------------- menyalin dan memindahkan

/// Salin satu file beserta tanggal dan atributnya. `each` menerima jumlah byte yang sudah tersalin; false membatalkan.
pub fn copy_file(from: &str, to: &str, mut each: impl FnMut(u64) -> bool) -> Result<(), u32> {
    unsafe extern "system" fn step(_: i64, done: i64, _: i64, _: i64, _: u32, _: u32, _: HANDLE, _: HANDLE, data: *const std::ffi::c_void) -> u32 {
        const CONTINUE: u32 = 0;
        const CANCEL: u32 = 1;
        let each = &mut *(data as *mut &mut dyn FnMut(u64) -> bool);
        if each(done.max(0) as u64) { CONTINUE } else { CANCEL }
    }
    let mut each: &mut dyn FnMut(u64) -> bool = &mut each;
    let before = stat(from).ok_or(ERROR_FILE_NOT_FOUND)?;
    // File besar dilewatkan langsung ke disk, supaya tidak memenuhi cache Windows.
    let flags = COPY_FILE_FAIL_IF_EXISTS | if before.size > 64 << 20 { COPY_FILE_NO_BUFFERING } else { 0 };
    let ok = unsafe { CopyFileExW(wlong(from).as_ptr(), wlong(to).as_ptr(), Some(step), &mut each as *mut _ as *const _, null_mut(), flags) };
    if ok == 0 {
        return Err(unsafe { GetLastError() });
    }
    set_times(from, None, Some(before.accessed));
    set_times(to, Some(before.created), Some(before.accessed));
    Ok(())
}

/// Tunggu sampai isi file benar-benar tertulis di disk, sebelum aslinya dihapus.
pub fn settle(path: &str) {
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(long(path)) {
        let _ = f.sync_all();
    }
}

/// Ganti nama di drive yang sama. Tidak pernah menimpa dan tidak pernah menyalin.
pub fn rename(from: &str, to: &str) -> Result<(), u32> {
    match unsafe { MoveFileExW(wlong(from).as_ptr(), wlong(to).as_ptr(), 0) } {
        0 => Err(unsafe { GetLastError() }),
        _ => Ok(()),
    }
}

/// Hapus folder beserta isinya. Tautan di dalamnya dilepas tanpa menyentuh tujuannya. False bila ada yang tersisa.
pub fn delete_tree(path: &str) -> bool {
    let (mut files, mut dirs) = (vec![], vec![]);
    let link = stat(path).is_some_and(|e| e.is_link());
    if !link {
        let _ = read_dir(path, |e| {
            if let Some(n) = &e.name {
                if e.is_dir() { &mut dirs } else { &mut files }.push((format!(r"{path}\{n}"), e.attr));
            }
            true
        });
    }
    for (f, attr) in files {
        unsafe {
            if attr & ATTR_READONLY != 0 {
                SetFileAttributesW(wlong(&f).as_ptr(), attr & !ATTR_READONLY);
            }
            DeleteFileW(wlong(&f).as_ptr());
        }
    }
    for (d, _) in dirs {
        delete_tree(&d);
    }
    unsafe {
        let p = wlong(path);
        let attr = GetFileAttributesW(p.as_ptr());
        if attr != INVALID_FILE_ATTRIBUTES && attr & ATTR_READONLY != 0 {
            SetFileAttributesW(p.as_ptr(), attr & !ATTR_READONLY);
        }
        RemoveDirectoryW(p.as_ptr());
    }
    !exists(path)
}

fn open_link(path: &str, access: u32) -> Option<HANDLE> {
    let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    let h = unsafe { CreateFileW(wlong(path).as_ptr(), access, FILE_SHARE_READ, null(), OPEN_EXISTING, flags, null_mut()) };
    (h != INVALID_HANDLE_VALUE).then_some(h)
}

const MOUNT_POINT: u32 = 0xA000_0003;

/// Buat tautan folder (junction) di `path` yang menunjuk ke `target`. Foldernya belum boleh ada.
pub fn make_junction(path: &str, target: &str) -> Result<(), u32> {
    use windows_sys::Win32::System::{Ioctl::FSCTL_SET_REPARSE_POINT, IO::DeviceIoControl};
    unsafe {
        if CreateDirectoryW(wlong(path).as_ptr(), null()) == 0 {
            return Err(GetLastError());
        }
        let real: Vec<u16> = format!(r"\??\{target}").encode_utf16().collect();
        let shown: Vec<u16> = target.encode_utf16().collect();
        let (a, b) = (real.len() as u16 * 2, shown.len() as u16 * 2);
        // Kepala REPARSE_DATA_BUFFER, lalu letak dan panjang kedua nama.
        let mut data: Vec<u16> = vec![MOUNT_POINT as u16, (MOUNT_POINT >> 16) as u16, a + b + 12, 0, 0, a, a + 2, b];
        data.extend(real.iter().chain(&[0]).chain(&shown).chain(&[0]));
        let mut n = 0;
        let error = match open_link(path, GENERIC_WRITE) {
            None => GetLastError(),
            Some(h) => {
                let ok = DeviceIoControl(h, FSCTL_SET_REPARSE_POINT, data.as_ptr() as *const _, data.len() as u32 * 2, null_mut(), 0, &mut n, null_mut());
                let error = if ok == 0 { GetLastError() } else { 0 };
                CloseHandle(h);
                error
            }
        };
        if error != 0 {
            RemoveDirectoryW(wlong(path).as_ptr());
            return Err(error);
        }
    }
    Ok(())
}

/// Tujuan sebuah junction. None bila `path` bukan junction.
pub fn junction_target(path: &str) -> Option<String> {
    use windows_sys::Win32::System::{Ioctl::FSCTL_GET_REPARSE_POINT, IO::DeviceIoControl};
    let h = open_link(path, 0)?;
    let mut b = vec![0u16; 8192];
    let mut n = 0;
    let ok = unsafe { DeviceIoControl(h, FSCTL_GET_REPARSE_POINT, null(), 0, b.as_mut_ptr() as *mut _, 16384, &mut n, null_mut()) };
    unsafe { CloseHandle(h) };
    if ok == 0 || b[0] as u32 | (b[1] as u32) << 16 != MOUNT_POINT {
        return None;
    }
    let (from, len) = (8 + b[4] as usize / 2, b[5] as usize / 2);
    let s = String::from_utf16_lossy(b.get(from..from + len)?);
    Some(s.trim_start_matches(r"\??\").to_string())
}

pub fn is_ntfs(root: &str) -> bool {
    let mut name = [0u16; 32];
    unsafe { GetVolumeInformationW(wide(root).as_ptr(), null_mut(), 0, null_mut(), null_mut(), null_mut(), name.as_mut_ptr(), 32) };
    from_wide(&name) == "NTFS"
}

/// Izin akses sebuah file atau folder dalam bentuk teks SDDL, dengan pemiliknya bila diminta.
pub fn read_access(path: &str, owner: bool) -> Option<String> {
    use windows_sys::Win32::Security::{Authorization::*, *};
    let what = if owner { OWNER_SECURITY_INFORMATION } else { DACL_SECURITY_INFORMATION };
    unsafe {
        let (mut sd, mut s) = (null_mut(), null_mut());
        if GetNamedSecurityInfoW(wlong(path).as_ptr(), SE_FILE_OBJECT, what, null_mut(), null_mut(), null_mut(), null_mut(), &mut sd) != 0 {
            return None;
        }
        let ok = ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, SDDL_REVISION_1, what, &mut s, null_mut()) != 0;
        let out = ok.then(|| from_ptr(s));
        LocalFree(s as _);
        LocalFree(sd as _);
        out
    }
}

/// Pasang izin akses dari teks SDDL. `alone`: tidak mewarisi izin dari folder induknya.
pub fn write_access(path: &str, sddl: &str, alone: bool) -> bool {
    use windows_sys::Win32::Security::{Authorization::*, *};
    unsafe {
        let mut sd = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(sddl).as_ptr(), SDDL_REVISION_1, &mut sd, null_mut()) == 0 {
            return false;
        }
        let (mut owner, mut dacl) = (null_mut(), null_mut());
        let (mut present, mut default) = (0, 0);
        GetSecurityDescriptorOwner(sd, &mut owner, &mut default);
        GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut default);
        let mut what = if owner.is_null() { 0 } else { OWNER_SECURITY_INFORMATION };
        if present != 0 && !dacl.is_null() {
            what |= DACL_SECURITY_INFORMATION | if alone { PROTECTED_DACL_SECURITY_INFORMATION } else { UNPROTECTED_DACL_SECURITY_INFORMATION };
        }
        let ok = what != 0 && SetNamedSecurityInfoW(wlong(path).as_ptr(), SE_FILE_OBJECT, what, owner, null_mut(), dacl, null_mut()) == 0;
        LocalFree(sd as _);
        ok
    }
}

/// True bila SalDisk berjalan sebagai paket, misalnya versi Microsoft Store.
pub fn packaged() -> bool {
    package(GetCurrentPackageFamilyName).is_some()
}

/// Versi file (mayor, minor, patch) yang tertulis di dalam sebuah .exe.
pub fn file_version(path: &str) -> Option<[u32; 3]> {
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO};
    let name = wide(path);
    unsafe {
        let n = GetFileVersionInfoSizeW(name.as_ptr(), null_mut());
        if n == 0 {
            return None;
        }
        let mut data = vec![0u8; n as usize];
        if GetFileVersionInfoW(name.as_ptr(), 0, n, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let (mut info, mut len) = (null_mut(), 0u32);
        if VerQueryValueW(data.as_ptr().cast(), wide("\\").as_ptr(), &mut info, &mut len) == 0 || (len as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let f = &*(info as *const VS_FIXEDFILEINFO);
        Some([f.dwFileVersionMS >> 16, f.dwFileVersionMS & 0xFFFF, f.dwFileVersionLS >> 16])
    }
}

/// Kenapa sebuah unduhan gagal.
#[derive(Debug, PartialEq)]
pub enum Net {
    /// Tidak tersambung ke server sama sekali.
    Offline,
    /// Server menjawab dengan kode selain 200.
    Status(u32),
    /// Sambungan putus di tengah, atau isinya melebihi batas.
    Broken,
    Cancelled,
}

/// Ambil satu alamat https lewat WinHTTP milik Windows, yang memakai proxy dan sertifikat sistem.
/// `step` menerima jumlah byte yang sudah diterima; bila ia mengembalikan false, unduhan dihentikan.
pub fn http_get(url: &str, headers: &str, limit: usize, mut step: impl FnMut(u64) -> bool) -> Result<Vec<u8>, Net> {
    use std::ffi::c_void;
    use windows_sys::Win32::Networking::WinHttp::*;
    struct H(*mut c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    let Some((host, path)) = url.strip_prefix("https://").and_then(|r| r.split_once('/')) else { return Err(Net::Offline) };
    let agent = wide(&format!("SalDisk/{}", env!("CARGO_PKG_VERSION")));
    unsafe {
        let session = H(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0));
        if session.0.is_null() {
            return Err(Net::Offline);
        }
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 30_000);
        let connect = H(WinHttpConnect(session.0, wide(host).as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0));
        if connect.0.is_null() {
            return Err(Net::Offline);
        }
        let request = H(WinHttpOpenRequest(connect.0, wide("GET").as_ptr(), wide(&format!("/{path}")).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE));
        if request.0.is_null() {
            return Err(Net::Offline);
        }
        let extra = wide(headers);
        let sent = WinHttpSendRequest(request.0, if headers.is_empty() { null() } else { extra.as_ptr() }, (extra.len() - 1) as u32, null(), 0, 0, 0);
        if sent == 0 || WinHttpReceiveResponse(request.0, null_mut()) == 0 {
            return Err(Net::Offline);
        }
        let (mut status, mut len) = (0u32, 4u32);
        let asked = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        if WinHttpQueryHeaders(request.0, asked, null(), (&mut status as *mut u32).cast(), &mut len, null_mut()) == 0 {
            return Err(Net::Broken);
        }
        if status != 200 {
            return Err(Net::Status(status));
        }
        let mut body = Vec::new();
        loop {
            let mut ready = 0u32;
            if WinHttpQueryDataAvailable(request.0, &mut ready) == 0 {
                return Err(Net::Broken);
            }
            if ready == 0 {
                return Ok(body);
            }
            let at = body.len();
            if at + ready as usize > limit {
                return Err(Net::Broken);
            }
            body.resize(at + ready as usize, 0);
            let mut got = 0u32;
            if WinHttpReadData(request.0, body[at..].as_mut_ptr().cast(), ready, &mut got) == 0 {
                return Err(Net::Broken);
            }
            body.truncate(at + got as usize);
            if !step(body.len() as u64) {
                return Err(Net::Cancelled);
            }
        }
    }
}
