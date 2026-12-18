//! Pemanggilan Windows API untuk fitur Performa: proses, layanan, info file, disk, dan baterai.

use crate::win::wide;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::core::BOOL;
use windows_sys::Wdk::System::SystemInformation::NtQuerySystemInformation;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::Services::*;
use windows_sys::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::UI::Shell::SHLoadIndirectString;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn text(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())])
}

fn ticks(t: FILETIME) -> i64 {
    ((t.dwHighDateTime as i64) << 32) | t.dwLowDateTime as i64
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn i64_at(b: &[u8], at: usize) -> i64 {
    i64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

// ---------------------------------------------------------------- proses

pub struct Process {
    pub pid: u32,
    pub session: u32,
    pub name: String,
    /// Waktu mulai. Bersama `pid` menjadi identitas yang tidak tertukar walau nomornya dipakai ulang.
    pub born: i64,
    /// Waktu CPU total, satuan 100 nanodetik.
    pub cpu: i64,
    /// RAM yang hanya dipakai proses ini, sama dengan angka di Task Manager.
    pub ram: u64,
    /// Total byte yang dibaca dan ditulis.
    pub io: u64,
}

/// Semua proses lewat satu panggilan, tanpa membuka proses satu per satu.
pub fn processes() -> Vec<Process> {
    const SYSTEM_PROCESS_INFORMATION: i32 = 5;
    let mut buf: Vec<u64> = vec![0; 128 * 1024];
    let len = loop {
        let mut need = 0;
        let size = (buf.len() * 8) as u32;
        let st = unsafe { NtQuerySystemInformation(SYSTEM_PROCESS_INFORMATION, buf.as_mut_ptr() as *mut c_void, size, &mut need) };
        if st == STATUS_INFO_LENGTH_MISMATCH && buf.len() < 8 << 20 {
            buf = vec![0; buf.len().max(need as usize / 8) + 16 * 1024];
        } else if st < 0 {
            return vec![];
        } else {
            break (need as usize).min(buf.len() * 8);
        }
    };
    let base = buf.as_ptr() as usize;
    let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const u8, len) };
    let mut out = Vec::with_capacity(400);
    let mut at = 0;
    // Susunan SYSTEM_PROCESS_INFORMATION pada Windows 64-bit; bagian tetapnya 256 byte.
    while at + 256 <= len {
        let b = &bytes[at..at + 256];
        let (chars, ptr) = (u16::from_le_bytes([b[56], b[57]]) as usize / 2, i64_at(b, 64) as usize);
        let start = ptr.wrapping_sub(base);
        let name = if ptr >= base && start + chars * 2 <= len {
            let raw: Vec<u16> = bytes[start..start + chars * 2].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&raw)
        } else {
            String::new()
        };
        out.push(Process {
            pid: i64_at(b, 80) as u32,
            session: u32_at(b, 100),
            name,
            born: i64_at(b, 32),
            cpu: i64_at(b, 40) + i64_at(b, 48),
            ram: i64_at(b, 8) as u64,
            io: i64_at(b, 232).wrapping_add(i64_at(b, 240)) as u64,
        });
        match u32_at(b, 0) {
            0 => break,
            next => at += next as usize,
        }
    }
    out
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn open_process(pid: u32, rights: u32) -> Option<Handle> {
    let h = unsafe { OpenProcess(rights, 0, pid) };
    (!h.is_null()).then_some(Handle(h))
}

pub fn process_path(pid: u32) -> Option<String> {
    let h = open_process(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut buf = vec![0u16; 2048];
    let mut n = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(h.0, 0, buf.as_mut_ptr(), &mut n) } != 0;
    ok.then(|| String::from_utf16_lossy(&buf[..n as usize]))
}

/// Hentikan paksa, hanya bila nomor proses itu masih milik proses yang sama.
pub fn kill(pid: u32, born: i64) -> bool {
    let Some(h) = open_process(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE) else { return false };
    unsafe {
        let mut t: [FILETIME; 4] = std::mem::zeroed();
        let [c, e, k, u] = &mut t;
        GetProcessTimes(h.0, c, e, k, u) != 0 && ticks(t[0]) == born && TerminateProcess(h.0, 1) != 0
    }
}

struct Windows {
    list: Vec<(u32, HWND)>,
}

unsafe extern "system" fn collect(h: HWND, l: LPARAM) -> BOOL {
    let w = &mut *(l as *mut Windows);
    if IsWindowVisible(h) != 0 && GetWindowTextLengthW(h) > 0 && GetWindow(h, GW_OWNER).is_null() {
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        w.list.push((pid, h));
    }
    1
}

fn windows() -> Vec<(u32, HWND)> {
    let mut w = Windows { list: vec![] };
    unsafe { EnumWindows(Some(collect), &mut w as *mut Windows as LPARAM) };
    w.list
}

/// Nomor proses yang punya jendela terlihat.
pub fn windowed() -> std::collections::HashSet<u32> {
    windows().into_iter().map(|w| w.0).collect()
}

/// Minta jendela milik proses-proses ini menutup, sama seperti menekan tombol X.
pub fn ask_close(pids: &[(u32, i64)]) {
    let alive: Vec<u32> = processes().iter().filter(|p| pids.contains(&(p.pid, p.born))).map(|p| p.pid).collect();
    for (_, h) in windows().into_iter().filter(|w| alive.contains(&w.0)) {
        unsafe { PostMessageW(h, WM_CLOSE, 0, 0) };
    }
}

/// (sibuk, total) waktu CPU seluruh komputer.
pub fn cpu_times() -> (i64, i64) {
    unsafe {
        let mut t: [FILETIME; 3] = std::mem::zeroed();
        let [idle, kernel, user] = &mut t;
        GetSystemTimes(idle, kernel, user);
        // Waktu kernel sudah mencakup waktu menganggur.
        let total = ticks(t[1]) + ticks(t[2]);
        (total - ticks(t[0]), total)
    }
}

/// (terpakai, total) RAM.
pub fn memory() -> (u64, u64) {
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut m);
        (m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys)
    }
}

pub fn uptime_days() -> f64 {
    unsafe { GetTickCount64() as f64 / 86_400_000.0 }
}

// ---------------------------------------------------------------- info file

/// (keterangan, perusahaan) dari file program.
pub fn file_info(path: &str) -> Option<(String, String)> {
    let p = wide(path);
    unsafe {
        let n = GetFileVersionInfoSizeW(p.as_ptr(), null_mut());
        if n == 0 {
            return None;
        }
        let mut data = vec![0u8; n as usize];
        if GetFileVersionInfoW(p.as_ptr(), 0, n, data.as_mut_ptr() as *mut c_void) == 0 {
            return None;
        }
        let query = |what: &str| -> Option<(*const u16, u32)> {
            let (mut ptr, mut len) = (null_mut::<c_void>(), 0u32);
            let ok = VerQueryValueW(data.as_ptr() as *const c_void, wide(what).as_ptr(), &mut ptr, &mut len) != 0;
            (ok && !ptr.is_null() && len > 0).then_some((ptr as *const u16, len))
        };
        let mut langs: Vec<String> = vec![];
        if let Some((t, len)) = query(r"\VarFileInfo\Translation") {
            for i in 0..(len as usize / 4) {
                langs.push(format!("{:04x}{:04x}", *t.add(i * 2), *t.add(i * 2 + 1)));
            }
        }
        langs.extend(["040904b0".into(), "040904e4".into()]);
        let get = |what: &str| {
            langs.iter().find_map(|l| {
                let (p, len) = query(&format!(r"\StringFileInfo\{l}\{what}"))?;
                let s = text(std::slice::from_raw_parts(p, len as usize)).trim().to_string();
                (!s.is_empty()).then_some(s)
            })
        };
        Some((get("FileDescription").or_else(|| get("ProductName")).unwrap_or_default(), get("CompanyName").unwrap_or_default()))
    }
}

/// Teks yang disimpan di dalam file lain, misalnya `@%SystemRoot%\x.dll,-101`.
pub fn indirect(s: &str) -> Option<String> {
    let mut buf = [0u16; 512];
    let ok = unsafe { SHLoadIndirectString(wide(s).as_ptr(), buf.as_mut_ptr(), 512, null()) } == 0;
    ok.then(|| text(&buf)).filter(|t| !t.is_empty())
}

/// Ganti %NAMA% dengan isi variabel lingkungannya.
pub fn expand(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('%') {
        let Some(b) = rest[a + 1..].find('%') else { break };
        let name = &rest[a + 1..a + 1 + b];
        match std::env::var(name) {
            Ok(v) if !name.is_empty() => {
                out += &rest[..a];
                out += &v;
                rest = &rest[a + b + 2..];
            }
            _ => {
                out += &rest[..a + 1];
                rest = &rest[a + 1..];
            }
        }
    }
    out + rest
}

// ---------------------------------------------------------------- layanan

struct Service(SC_HANDLE);
impl Drop for Service {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}

fn open_service(name: &str, rights: u32) -> Option<Service> {
    unsafe {
        let m = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if m.is_null() {
            return None;
        }
        let m = Service(m);
        let s = OpenServiceW(m.0, wide(name).as_ptr(), rights);
        (!s.is_null()).then_some(Service(s))
    }
}

/// Otomatis saat Windows menyala, atau manual (hanya saat dibutuhkan).
pub fn set_service_auto(name: &str, auto: bool) -> bool {
    let Some(s) = open_service(name, SERVICE_CHANGE_CONFIG) else { return false };
    let start = if auto { SERVICE_AUTO_START } else { SERVICE_DEMAND_START };
    unsafe { ChangeServiceConfigW(s.0, SERVICE_NO_CHANGE, start, SERVICE_NO_CHANGE, null(), null(), null_mut(), null(), null(), null(), null()) != 0 }
}

// ---------------------------------------------------------------- disk dan baterai

fn open_device(path: &str, rights: u32) -> Option<Handle> {
    let h = unsafe { CreateFileW(wide(path).as_ptr(), rights, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut()) };
    (h != INVALID_HANDLE_VALUE).then_some(Handle(h))
}

fn control(h: &Handle, code: u32, input: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut n = 0;
    let ok = unsafe {
        let i = input.as_ptr() as *const c_void;
        DeviceIoControl(h.0, code, i, input.len() as u32, out.as_mut_ptr() as *mut c_void, out.len() as u32, &mut n, null_mut()) != 0
    };
    ok.then_some(n as usize)
}

const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x2D1400;
const IOCTL_STORAGE_GET_DEVICE_NUMBER: u32 = 0x2D1080;

/// Catatan kesehatan yang disimpan SSD NVMe sendiri.
#[derive(Clone, Debug, PartialEq)]
pub struct Smart {
    /// Bit peringatan dari SSD; 0 berarti tidak ada masalah.
    pub warning: u8,
    pub celsius: i32,
    pub spare: u8,
    pub spare_min: u8,
    /// Bagian umur tulis yang sudah terpakai, bisa lebih dari 100.
    pub worn: u8,
    pub written: u64,
    pub hours: u64,
    pub errors: u64,
}

impl Smart {
    /// Baca halaman catatan NVMe nomor 2. None bila isinya kosong.
    pub fn parse(b: &[u8]) -> Option<Smart> {
        let kelvin = u16::from_le_bytes([*b.get(1)?, *b.get(2)?]) as i32;
        if b.len() < 176 || kelvin == 0 {
            return None;
        }
        let low = |at: usize| i64_at(b, at) as u64;
        Some(Smart {
            warning: b[0],
            celsius: kelvin - 273,
            spare: b[3],
            spare_min: b[4],
            worn: b[5],
            written: low(48).saturating_mul(512_000),
            hours: low(128),
            errors: low(160),
        })
    }
}

pub struct PhysicalDisk {
    pub number: u32,
    pub model: String,
    pub usb: bool,
    pub smart: Option<Smart>,
}

pub fn physical_disks() -> Vec<PhysicalDisk> {
    (0..16).filter_map(physical_disk).collect()
}

fn physical_disk(number: u32) -> Option<PhysicalDisk> {
    // Tanpa hak baca atau tulis: cukup untuk bertanya, dan tidak perlu administrator.
    let h = open_device(&format!(r"\\.\PhysicalDrive{number}"), 0)?;
    let mut out = vec![0u8; 1024];
    let n = control(&h, IOCTL_STORAGE_QUERY_PROPERTY, &[0; 12], &mut out)?;
    if n < 36 {
        return None;
    }
    let word = |at: u32| {
        let from = (at as usize).min(n);
        let s: Vec<u8> = out[from..n].iter().copied().take_while(|&c| c != 0).collect();
        if at == 0 { String::new() } else { String::from_utf8_lossy(&s).trim().to_string() }
    };
    let model = format!("{} {}", word(u32_at(&out, 12)), word(u32_at(&out, 16))).trim().to_string();
    let bus = u32_at(&out, 28);

    const BUS_USB: u32 = 7;
    const BUS_NVME: u32 = 17;
    let smart = (bus == BUS_NVME).then(|| {
        // StorageDeviceProtocolSpecificProperty, NVMe, halaman catatan 2 (SMART), 512 byte.
        let mut q = vec![0u8; 8 + 40 + 512];
        for (i, v) in [50u32, 0, 3, 2, 2, 0, 40, 512].into_iter().enumerate() {
            q[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        let input = q.clone();
        let n = control(&h, IOCTL_STORAGE_QUERY_PROPERTY, &input, &mut q)?;
        let from = 8 + u32_at(&q, 8 + 16) as usize;
        Smart::parse(q[..n].get(from..)?)
    });
    Some(PhysicalDisk { number, model, usb: bus == BUS_USB, smart: smart.flatten() })
}

/// Nomor disk fisik tempat sebuah drive berada.
pub fn disk_of(root: &str) -> Option<u32> {
    let h = open_device(&format!(r"\\.\{}", root.get(..2)?), 0)?;
    let mut out = [0u8; 12];
    control(&h, IOCTL_STORAGE_GET_DEVICE_NUMBER, &[], &mut out)?;
    Some(u32_at(&out, 4))
}

pub struct Battery {
    pub percent: u8,
    pub plugged: bool,
    /// Kapasitas saat baru dan kapasitas penuh sekarang, mWh.
    pub designed: u32,
    pub full: u32,
    pub cycles: u32,
}

pub fn battery() -> Option<Battery> {
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    const NO_BATTERY: u8 = 128;
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 || s.BatteryFlag & NO_BATTERY != 0 {
        return None;
    }
    let (designed, full, cycles) = battery_capacity().unwrap_or_default();
    Some(Battery { percent: s.BatteryLifePercent.min(100), plugged: s.ACLineStatus == 1, designed, full, cycles })
}

fn battery_capacity() -> Option<(u32, u32, u32)> {
    const BATTERY: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x72631e54_78a4_11d0_bcf7_00aa00b7b32a);
    let path = unsafe {
        let set = SetupDiGetClassDevsW(&BATTERY, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        if set == -1isize as HDEVINFO {
            return None;
        }
        let mut d: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
        d.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        let mut buf = [0u32; 512];
        buf[0] = 8; // ukuran SP_DEVICE_INTERFACE_DETAIL_DATA_W pada 64-bit
        let ok = SetupDiEnumDeviceInterfaces(set, null(), &BATTERY, 0, &mut d) != 0
            && SetupDiGetDeviceInterfaceDetailW(set, &d, buf.as_mut_ptr() as *mut _, 2048, null_mut(), null_mut()) != 0;
        SetupDiDestroyDeviceInfoList(set);
        ok.then(|| text(std::slice::from_raw_parts((buf.as_ptr() as *const u16).add(2), 1022)))?
    };
    let h = open_device(&path, GENERIC_READ | GENERIC_WRITE)?;
    let mut tag = [0u8; 4];
    control(&h, 0x294040, &[0; 4], &mut tag)?;
    let mut ask = [0u8; 12];
    ask[..4].copy_from_slice(&tag);
    let mut b = [0u8; 36];
    control(&h, 0x294044, &ask, &mut b)?;
    // Sebagian baterai melaporkan persen, bukan mWh; perbandingannya tetap benar.
    Some((u32_at(&b, 12), u32_at(&b, 16), u32_at(&b, 32)))
}

/// (nama, suhu) kartu grafis NVIDIA lewat pustaka bawaan drivernya.
pub fn nvidia() -> Option<(String, u32)> {
    unsafe {
        let lib = LoadLibraryExW(wide("nvml.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if lib.is_null() {
            return None;
        }
        let read = || -> Option<(String, u32)> {
            type F0 = unsafe extern "C" fn() -> i32;
            type FGet = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
            type FName = unsafe extern "C" fn(*mut c_void, *mut u8, u32) -> i32;
            type FTemp = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
            let f = |n: &[u8]| GetProcAddress(lib, n.as_ptr());
            let init: F0 = std::mem::transmute(f(b"nvmlInit_v2\0")?);
            let stop: F0 = std::mem::transmute(f(b"nvmlShutdown\0")?);
            let get: FGet = std::mem::transmute(f(b"nvmlDeviceGetHandleByIndex_v2\0")?);
            let name: FName = std::mem::transmute(f(b"nvmlDeviceGetName\0")?);
            let temp: FTemp = std::mem::transmute(f(b"nvmlDeviceGetTemperature\0")?);
            if init() != 0 {
                return None;
            }
            let (mut dev, mut buf, mut t) = (null_mut(), [0u8; 96], 0);
            let ok = get(0, &mut dev) == 0 && name(dev, buf.as_mut_ptr(), 96) == 0 && temp(dev, 0, &mut t) == 0;
            stop();
            let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
            ok.then(|| (String::from_utf8_lossy(&buf[..n]).into_owned(), t))
        };
        let out = read();
        FreeLibrary(lib);
        out
    }
}
