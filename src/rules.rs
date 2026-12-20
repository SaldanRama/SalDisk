//! Menentukan status setiap folder dan file. Prinsipnya daftar izin: hanya lokasi yang dikenal sebagai cache
//! yang dianggap aman, dan semua yang tidak dikenal di area sistem atau aplikasi dilindungi.

use crate::scan::{FileItem, Tree, NONE};
use crate::win;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Level {
    /// Cache dan file sementara yang dikenal.
    Safe,
    /// File pribadi yang kemungkinan tidak terpakai lagi.
    Unused,
    /// File pribadi: hanya pemiliknya yang tahu.
    Review,
    /// Windows, program, data aplikasi: tidak bisa dihapus dari sini.
    Protected,
}

// ---------------------------------------------------------------- kelompok yang aman dihapus

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Rule {
    Temp,
    Browser,
    AppCache,
    Dev,
    Shader,
    Updater,
    Crash,
    WebCache,
    WindowsUpdate,
    WindowsTemp,
}

/// Teks dalam bahasa Indonesia dan Inggris.
pub type Both = (&'static str, &'static str);

pub fn pick(b: Both) -> &'static str {
    t!(b.0, b.1)
}

struct RuleText {
    title: Both,
    what: Both,
    effect: Both,
    min_age_days: i64,
    before_logon: bool,
    needs_admin: bool,
}

pub struct RuleInfo {
    pub title: &'static str,
    pub what: &'static str,
    pub effect: &'static str,
    /// File yang lebih muda dari ini tidak disentuh.
    pub min_age_days: i64,
    /// File yang dibuat sejak pengguna masuk ke Windows tidak disentuh.
    pub before_logon: bool,
    pub needs_admin: bool,
}

const fn info(title: Both, what: Both, effect: Both, min_age_days: i64) -> RuleText {
    RuleText { title, what, effect, min_age_days, before_logon: false, needs_admin: false }
}

static RULES: [RuleText; 10] = [
    RuleText {
        before_logon: true,
        ..info(
            ("File sementara (Temp)", "Temporary files (Temp)"),
            ("Sisa kerja program dan installer di folder Temp.", "Leftovers from programs and installers in the Temp folder."),
            ("Tidak ada efek. File yang masih baru atau sedang dipakai dilewati.", "No effect. Recent files and files in use are left alone."),
            2,
        )
    },
    info(
        ("Cache browser", "Browser cache"),
        ("Salinan gambar dan halaman web. Password, riwayat, dan bookmark tidak termasuk.", "Copies of images and web pages. Passwords, history and bookmarks are not included."),
        ("Situs terbuka sedikit lebih lambat pada kunjungan pertama.", "Sites open slightly slower on the first visit."),
        0,
    ),
    info(
        ("Cache aplikasi", "App cache"),
        ("Cache tampilan milik aplikasi seperti Discord atau VS Code. Data dan login tidak termasuk.", "Display caches of apps such as Discord or VS Code. Data and sign-ins are not included."),
        ("Aplikasi membuatnya lagi saat dibuka.", "Apps rebuild it when they open."),
        0,
    ),
    info(
        ("Cache alat pemrograman", "Developer tool cache"),
        ("Paket yang pernah diunduh npm, pip, Yarn, Composer, dan Go. Proyek Anda tidak termasuk.", "Packages downloaded by npm, pip, Yarn, Composer and Go. Your projects are not included."),
        ("Paket diunduh ulang saat dibutuhkan lagi.", "Packages are downloaded again when needed."),
        1,
    ),
    info(
        ("Cache grafis (shader)", "Graphics cache (shaders)"),
        ("Hasil olahan kartu grafis untuk game dan aplikasi 3D.", "Data your graphics card prepared for games and 3D apps."),
        ("Game bisa tersendat sebentar saat pertama dibuka lagi.", "Games may stutter briefly the first time you open them again."),
        0,
    ),
    info(
        ("Sisa installer pembaruan", "Update installer leftovers"),
        ("Installer yang ditinggalkan aplikasi setelah memperbarui diri.", "Installers left behind by apps after updating themselves."),
        ("Pembaruan berikutnya mengunduh paket penuh.", "The next update downloads the full package."),
        7,
    ),
    info(
        ("Laporan error dan crash", "Error and crash reports"),
        ("Rekaman memori yang dibuat saat program atau Windows berhenti mendadak.", "Memory records made when a program or Windows stopped suddenly."),
        ("Tidak ada efek, kecuali Anda sedang menelusuri penyebab crash.", "No effect, unless you are looking into the cause of a crash."),
        2,
    ),
    info(("Cache internet Windows", "Windows internet cache"), ("File web sementara yang disimpan komponen Windows.", "Temporary web files stored by Windows components."), ("Tidak ada efek.", "No effect."), 2),
    RuleText {
        needs_admin: true,
        ..info(
            ("Unduhan Windows Update", "Windows Update downloads"),
            ("Paket pembaruan Windows yang sudah diunduh.", "Windows update packages that were already downloaded."),
            ("Pembaruan yang belum terpasang akan diunduh ulang. Perlu mode administrator.", "Updates not installed yet are downloaded again. Needs administrator mode."),
            10,
        )
    },
    RuleText {
        before_logon: true,
        needs_admin: true,
        ..info(
            ("File sementara Windows", "Windows temporary files"),
            ("Folder Temp milik Windows dan layanan latar belakang.", "The Temp folder of Windows and background services."),
            ("Tidak ada efek. Perlu mode administrator.", "No effect. Needs administrator mode."),
            7,
        )
    },
];

impl Rule {
    /// Urutannya sama dengan RULES.
    pub const ALL: [Rule; 10] = [
        Rule::Temp,
        Rule::Browser,
        Rule::AppCache,
        Rule::Dev,
        Rule::Shader,
        Rule::Updater,
        Rule::Crash,
        Rule::WebCache,
        Rule::WindowsUpdate,
        Rule::WindowsTemp,
    ];

    pub fn info(self) -> RuleInfo {
        let r = &RULES[self as usize];
        let (title, what, effect) = (pick(r.title), pick(r.what), pick(r.effect));
        RuleInfo { title, what, effect, min_age_days: r.min_age_days, before_logon: r.before_logon, needs_admin: r.needs_admin }
    }

    /// Folder Temp: subfolder yang sudah kosong ikut dibersihkan.
    pub fn is_temp(self) -> bool {
        matches!(self, Rule::Temp | Rule::WindowsTemp)
    }
}

// ---------------------------------------------------------------- keterangan lokasi

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    System,
    Installer,
    OldWindows,
    Hibernate,
    PageFile,
    Program,
    PortableProgram,
    AppData,
    OwnCache,
    OtherUser,
    Recycle,
    Git,
    NodeModules,
    DevPackages,
    AiModels,
    Emulator,
    Fresh,
    SystemFile,
    Personal,
    Other,
}

type Action = Option<(&'static str, &'static str)>;
fn apps() -> Action {
    Some((t!("Buka daftar aplikasi", "Open the app list"), "ms-settings:appsfeatures"))
}
fn storage() -> Action {
    Some((t!("Buka pembersihan Windows", "Open Windows cleanup"), "ms-settings:storagesense"))
}

impl Place {
    pub fn protected(self) -> bool {
        !matches!(self, Place::Personal | Place::Other)
    }

    pub fn title(self) -> &'static str {
        self.info().0
    }

    /// Judul, petunjuk cara yang benar, dan tombol (label, alamat) bila ada.
    pub fn info(self) -> (&'static str, &'static str, Action) {
        match self {
            Place::System => (
                t!("Bagian dari Windows", "Part of Windows"),
                t!("Menghapusnya bisa membuat Windows gagal berjalan. Gunakan pembersihan resmi Windows bila ingin mengecilkannya.", "Deleting it can stop Windows from working. Use the official Windows cleanup if you want to shrink it."),
                storage(),
            ),
            Place::Installer => (
                t!("Arsip installer Windows", "Windows installer archive"),
                t!("Dipakai Windows untuk memperbarui, memperbaiki, dan mencopot program. Tanpa file ini program bisa tidak dapat dicopot.", "Windows uses it to update, repair and uninstall programs. Without it a program may become impossible to uninstall."),
                None,
            ),
            Place::OldWindows => (
                t!("Windows versi lama", "Previous Windows version"),
                t!("Boleh dihapus, tetapi harus lewat Windows: buka File sementara, lalu centang instalasi Windows sebelumnya. Setelah itu Anda tidak bisa kembali ke versi lama.", "Fine to delete, but only through Windows: open Temporary files, then tick the previous Windows installation. After that you cannot go back to the old version."),
                storage(),
            ),
            Place::Hibernate => (
                t!("File hibernasi", "Hibernation file"),
                t!("Menyimpan isi memori saat hibernasi dan Fast Startup. Untuk menghilangkannya, jalankan powercfg /h off sebagai administrator. Hibernasi dan Fast Startup ikut mati.", "Holds the contents of memory during hibernation and Fast Startup. To remove it, run powercfg /h off as administrator. Hibernation and Fast Startup turn off with it."),
                None,
            ),
            Place::PageFile => (t!("Memori virtual Windows", "Windows virtual memory"), t!("Dipakai sebagai cadangan RAM. Ukurannya diatur otomatis oleh Windows.", "Used as backup for RAM. Windows manages its size automatically."), None),
            Place::Program => (
                t!("Program terpasang", "Installed program"),
                t!("Menghapus satu file bisa merusak programnya. Bila programnya tidak dipakai, copot lewat Pengaturan.", "Deleting a single file can break the program. If you do not use it, uninstall it through Settings."),
                apps(),
            ),
            Place::PortableProgram => (
                t!("Isi folder program", "Program folder contents"),
                t!("Folder ini berisi komponen program. Bila programnya tidak dipakai, copot lewat Pengaturan, atau hapus seluruh foldernya sendiri bila program itu portabel.", "This folder contains program components. If you do not use the program, uninstall it through Settings, or delete the whole folder yourself if it is portable."),
                apps(),
            ),
            Place::AppData => (
                t!("Data aplikasi", "App data"),
                t!("Bisa berisi pengaturan, login, atau hasil kerja Anda. Kosongkan dari dalam aplikasinya, atau copot aplikasinya bila tidak dipakai.", "May contain settings, sign-ins or your work. Clear it from inside the app, or uninstall the app if you do not use it."),
                apps(),
            ),
            Place::OwnCache => (
                t!("Cache milik aplikasi", "App-owned cache"),
                t!("Biasanya bisa dikosongkan dari menu pengaturan aplikasinya. Tidak disarankan dihapus dari sini karena isinya belum bisa dipastikan hanya cache.", "Usually you can clear it in the app's own settings. Not recommended to delete here, because it may hold more than cache."),
                None,
            ),
            Place::OtherUser => (t!("Milik pengguna lain", "Belongs to another user"), t!("Masuk dengan akun pemiliknya untuk memeriksa file ini.", "Sign in with the owner's account to check this file."), None),
            Place::Recycle => (
                t!("Isi Recycle Bin", "Recycle Bin contents"),
                t!("Sudah Anda hapus sebelumnya. Kosongkan Recycle Bin di halaman Aman dihapus untuk mendapat ruangnya.", "You already deleted this. Empty the Recycle Bin on the Safe to delete page to get the space back."),
                None,
            ),
            Place::Git => (t!("Riwayat proyek Git", "Git project history"), t!("Menghapus satu file di sini merusak riwayat proyek.", "Deleting a single file here breaks the project history."), None),
            Place::NodeModules => (
                t!("Paket proyek Node.js", "Node.js project packages"),
                t!("Jangan hapus satu per satu. Bila proyeknya tidak aktif, hapus seluruh folder node_modules, lalu pulihkan dengan npm install saat dibutuhkan.", "Do not delete files one by one. If the project is inactive, delete the whole node_modules folder and restore it with npm install when needed."),
                None,
            ),
            Place::DevPackages => (
                t!("Paket alat pemrograman", "Developer tool packages"),
                t!("Proyek Anda merujuk langsung ke sini. Boleh dikosongkan lewat alatnya sendiri, tetapi semua proyek perlu mengunduh ulang.", "Your projects refer to this directly. You can clear it with the tool itself, but every project must download again."),
                None,
            ),
            Place::AiModels => (
                t!("Model AI yang diunduh", "Downloaded AI models"),
                t!("Hapus dari alat yang mengunduhnya, misalnya ollama rm atau huggingface-cli delete-cache.", "Delete them with the tool that downloaded them, such as ollama rm or huggingface-cli delete-cache."),
                None,
            ),
            Place::Emulator => (
                t!("Perangkat virtual Android", "Android virtual device"),
                t!("Hapus lewat Device Manager di Android Studio supaya tidak meninggalkan sisa.", "Delete it through Device Manager in Android Studio so nothing is left behind."),
                None,
            ),
            Place::Fresh => (
                t!("File sementara yang masih baru", "Recent temporary file"),
                t!("Mungkin masih dipakai program yang sedang berjalan. Pindai lagi beberapa hari lagi atau setelah komputer dinyalakan ulang.", "May still be used by a running program. Scan again in a few days or after restarting the computer."),
                None,
            ),
            Place::SystemFile => (t!("File sistem", "System file"), t!("Windows atau sebuah program menandai file ini sebagai file sistem.", "Windows or a program marked this file as a system file."), None),
            Place::Personal => (t!("Folder pribadi", "Personal folder"), "", None),
            Place::Other => (t!("Folder Anda", "Your folders"), "", None),
        }
    }
}

// ---------------------------------------------------------------- lokasi folder penting

/// Dibuat terpisah supaya aturan bisa diuji pada folder tiruan.
#[derive(Clone, Default)]
pub struct Env {
    pub system_drive: String,
    pub windows: String,
    pub program_data: String,
    pub users: String,
    pub profile: String,
    pub local: String,
    pub roaming: String,
    pub local_low: String,
    pub onedrive: Option<String>,
    pub downloads: String,
    pub program_dirs: Vec<String>,
    pub personal: Vec<String>,
    pub installed: Vec<String>,
    pub logon: i64,
}

impl Env {
    /// None bila Windows tidak bisa memberi tahu lokasi folder utamanya; tanpa itu aturan tidak bisa dipercaya.
    pub fn real() -> Option<Env> {
        use windows_sys::Win32::UI::Shell::*;
        let kf = win::known_folder;
        let windows = kf(&FOLDERID_Windows)?;
        let profile = kf(&FOLDERID_Profile)?;
        let downloads = kf(&FOLDERID_Downloads).unwrap_or_else(|| format!(r"{profile}\Downloads"));
        let mut personal = vec![downloads.clone()];
        for id in [&FOLDERID_Documents, &FOLDERID_Desktop, &FOLDERID_Pictures, &FOLDERID_Videos, &FOLDERID_Music] {
            personal.extend(kf(id));
        }
        let program_vars = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"];
        Some(Env {
            system_drive: windows.get(..3)?.to_string(),
            program_data: kf(&FOLDERID_ProgramData)?,
            users: profile.rsplit_once('\\')?.0.to_string(),
            local: kf(&FOLDERID_LocalAppData)?,
            roaming: kf(&FOLDERID_RoamingAppData)?,
            local_low: kf(&FOLDERID_LocalAppDataLow)?,
            onedrive: std::env::var("OneDrive").ok().filter(|s| !s.is_empty()),
            program_dirs: program_vars.iter().filter_map(|v| std::env::var(v).ok()).collect(),
            installed: installed_programs(),
            logon: win::logon_time(),
            windows,
            profile,
            downloads,
            personal,
        })
    }
}

fn installed_programs() -> Vec<String> {
    use winreg::{enums::*, RegKey};
    let mut found = Vec::new();
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let flags = KEY_READ | view;
            let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", flags) else {
                continue;
            };
            for name in root.enum_keys().flatten() {
                let Ok(key) = root.open_subkey_with_flags(&name, flags) else { continue };
                let Ok(loc) = key.get_value::<String, _>("InstallLocation") else { continue };
                let loc = loc.trim_matches(['\0', ' ', '"']).replace('/', "\\");
                let loc = loc.trim_end_matches('\\');
                if loc.len() > 3 && loc.as_bytes()[1] == b':' {
                    found.push(loc.to_string());
                }
            }
        }
    }
    found
}

// ---------------------------------------------------------------- pengelompokan

/// Status sebuah folder saat ditelusuri dari akar drive.
#[derive(Clone, Debug)]
pub struct Ctx {
    pub place: Place,
    pub rule: Option<Rule>,
    /// Path huruf kecil tanpa garis miring penutup.
    pub lower: String,
}

pub struct Classifier {
    pub env: Env,
    now: i64,
    places: HashMap<String, Place>,
    rules: HashMap<String, Rule>,
    local: String,
    roaming: String,
    profile: String,
    windows: String,
    downloads: String,
    onedrive: Option<String>,
    system_root: String,
}

const CACHE_NAMES: [&str; 8] = [
    "code cache",
    "gpucache",
    "grshadercache",
    "shadercache",
    "dawncache",
    "dawngraphitecache",
    "dawnwebgpucache",
    "graphitedawncache",
];

/// (potongan path, nama proses, nama untuk ditampilkan)
pub const BROWSERS: [(&str, &str, &str); 6] = [
    (r"\google\chrome\", "chrome", "Google Chrome"),
    (r"\microsoft\edge\", "msedge", "Microsoft Edge"),
    (r"\bravesoftware\", "brave", "Brave"),
    (r"\opera software\", "opera", "Opera"),
    (r"\vivaldi\", "vivaldi", "Vivaldi"),
    (r"\mozilla\firefox\", "firefox", "Firefox"),
];

pub fn norm(p: &str) -> String {
    p.trim_end_matches('\\').to_lowercase()
}

/// True bila `path` berada di dalam `root` (bukan root itu sendiri). Keduanya huruf kecil.
pub fn under(path: &str, root: &str) -> bool {
    path.strip_prefix(root).is_some_and(|rest| rest.starts_with('\\'))
}

fn last(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

/// Folder dengan arti khusus bila letaknya langsung di akar drive.
fn root_folder(name: &str) -> Option<Place> {
    Some(match name {
        "$recycle.bin" => Place::Recycle,
        "system volume information" | "recovery" | "boot" | "efi" | "perflogs" | "$winreagent" | "$sysreset" | "config.msi" | "windows"
        | "documents and settings" | "inetpub" | "wpsystem" | "wudownloadcache" | "deliveryoptimization" => Place::System,
        "msocache" => Place::Installer,
        "windows.old" | "$windows.~bt" | "$windows.~ws" | "$getcurrent" | "esd" => Place::OldWindows,
        "program files" | "program files (x86)" | "windowsapps" | "xboxgames" | "riot games" | "epic games" | "steamlibrary" => Place::Program,
        "programdata" => Place::AppData,
        // Tempat program yang dipindahkan SalDisk dari drive lain.
        n if n.starts_with("saldisk programs") => Place::Program,
        _ => return None,
    })
}

impl Classifier {
    pub fn new(env: Env) -> Classifier {
        let mut c = Classifier {
            now: win::now(),
            places: HashMap::new(),
            rules: HashMap::new(),
            local: norm(&env.local),
            roaming: norm(&env.roaming),
            profile: norm(&env.profile),
            windows: norm(&env.windows),
            downloads: norm(&env.downloads),
            onedrive: env.onedrive.as_deref().map(norm),
            system_root: norm(&env.system_drive),
            env: env.clone(),
        };
        let (l, w, p, pd) = (&env.local, &env.windows, &env.profile, &env.program_data);

        // Urutan penting: yang ditulis belakangan menang bila lokasinya sama.
        for dir in &env.installed {
            // Beberapa installer mencatat Desktop, Documents, atau System32. Jangan ubah seluruh folder itu jadi "program".
            let n = norm(dir);
            if n != c.profile && !under(&n, &norm(w)) && !env.personal.iter().any(|x| norm(x) == n) {
                c.put(dir, Place::Program);
            }
        }
        c.put(w, Place::System);
        c.put(&format!(r"{w}\Installer"), Place::Installer);
        for dir in &env.program_dirs {
            c.put(dir, Place::Program);
        }
        c.put(pd, Place::AppData);
        c.put(&format!(r"{pd}\Package Cache"), Place::Installer);
        c.put(&env.users, Place::OtherUser);
        c.put(&format!(r"{}\Public", env.users), Place::Other);
        c.put(p, Place::Other);
        c.put(&format!(r"{p}\AppData"), Place::AppData);
        c.put(l, Place::AppData);
        c.put(&env.roaming, Place::AppData);
        c.put(&format!(r"{l}\Programs"), Place::Program);
        c.put(&format!(r"{l}\Pub"), Place::DevPackages);
        for dir in [".gradle", ".m2", ".nuget", ".cargo", ".rustup"] {
            c.put(&format!(r"{p}\{dir}"), Place::DevPackages);
        }
        for dir in [".ollama", ".lmstudio", r".cache\huggingface"] {
            c.put(&format!(r"{p}\{dir}"), Place::AiModels);
        }
        c.put(&format!(r"{p}\.android\avd"), Place::Emulator);
        for dir in &env.personal {
            c.put(dir, Place::Personal);
        }

        c.allow(Rule::Temp, l, &["Temp"]);
        c.allow(Rule::WindowsTemp, w, &["Temp"]);
        c.allow(Rule::Crash, l, &["CrashDumps", r"Microsoft\Windows\WER\ReportArchive", r"Microsoft\Windows\WER\ReportQueue"]);
        c.allow(Rule::Crash, pd, &[r"Microsoft\Windows\WER\ReportArchive", r"Microsoft\Windows\WER\ReportQueue"]);
        c.allow(Rule::Crash, w, &["Minidump", "LiveKernelReports"]);
        c.allow(Rule::WindowsUpdate, w, &[r"SoftwareDistribution\Download"]);
        c.allow(Rule::WebCache, l, &[r"Microsoft\Windows\INetCache"]);
        // Lampiran email yang mungkin sedang diedit.
        c.put(&format!(r"{l}\Microsoft\Windows\INetCache\Content.Outlook"), Place::AppData);
        let shader = [
            "D3DSCache",
            r"NVIDIA\DXCache",
            r"NVIDIA\GLCache",
            r"NVIDIA\OptixCache",
            r"AMD\DxCache",
            r"AMD\DxcCache",
            r"AMD\GLCache",
            r"Intel\ShaderCache",
        ];
        c.allow(Rule::Shader, l, &shader);
        c.allow(Rule::Shader, &env.local_low, &[r"NVIDIA\PerDriverVersion\DXCache", r"Intel\ShaderCache"]);
        let dev = [
            r"npm-cache\_cacache",
            r"npm-cache\_logs",
            r"pip\cache",
            r"Yarn\Cache",
            r"Composer\files",
            r"Composer\repo",
            r"Composer\vcs",
            "go-build",
            r"electron\Cache",
            r"node-gyp\Cache",
        ];
        c.allow(Rule::Dev, l, &dev);
        c.allow(Rule::Updater, l, &["SquirrelTemp"]);
        c
    }

    fn put(&mut self, path: &str, place: Place) {
        let p = norm(path);
        // Jangan pernah memberi status pada seluruh drive.
        if p.len() > 2 {
            self.places.insert(p, place);
        }
    }

    fn allow(&mut self, rule: Rule, base: &str, dirs: &[&str]) {
        for d in dirs {
            self.rules.insert(norm(&format!(r"{base}\{d}")), rule);
        }
    }

    pub fn root(&self, drive: &str) -> Ctx {
        Ctx { place: Place::Other, rule: None, lower: norm(drive) }
    }

    /// Status folder berdasarkan path dan status induknya.
    pub fn child(&self, parent: &Ctx, name: &str) -> Ctx {
        let name = name.to_lowercase();
        let path = format!("{}\\{}", parent.lower, name);
        let (mut place, mut rule) = (parent.place, parent.rule);

        let exact = self.places.get(&path).copied();
        if let Some(p) = exact {
            place = p;
            rule = None;
        }
        if let Some(&r) = self.rules.get(&path) {
            return Ctx { place, rule: Some(r), lower: path };
        }
        if exact.is_some() || rule.is_some() {
            return Ctx { place, rule, lower: path };
        }

        let at_drive_root = parent.lower.len() == 2;
        if let Some(p) = root_folder(&name).filter(|_| at_drive_root) {
            place = p;
        } else if name == "steamapps" {
            place = Place::Program;
        } else if !parent.place.protected() {
            if name == ".git" {
                place = Place::Git;
            } else if name == "node_modules" {
                place = Place::NodeModules;
            } else if name.starts_with('.') && parent.lower == self.profile {
                place = Place::AppData;
            }
        } else if matches!(parent.place, Place::AppData | Place::OwnCache) && (under(&path, &self.local) || under(&path, &self.roaming)) {
            let cache = CACHE_NAMES.contains(&name.as_str())
                || (name == "cache_data" && last(&parent.lower) == "cache")
                || (name == "cache2" && path.contains(r"\mozilla\firefox\profiles\"));
            if cache {
                let browser = BROWSERS.iter().any(|b| path.contains(b.0));
                rule = Some(if browser { Rule::Browser } else { Rule::AppCache });
            } else if name == "pending" && self.is_updater_dir(&parent.lower) {
                rule = Some(Rule::Updater);
            } else if name == "cache" || name == "caches" {
                place = Place::OwnCache;
            }
        }
        Ctx { place, rule, lower: path }
    }

    fn is_updater_dir(&self, lower: &str) -> bool {
        lower.ends_with("-updater") && lower.rsplit_once('\\').is_some_and(|(p, _)| p == self.local)
    }

    /// Aturan untuk sebuah file: dari foldernya, atau dari nama filenya sendiri.
    pub fn rule_for(&self, dir: &Ctx, name: &str) -> Option<Rule> {
        if dir.rule.is_some() {
            return dir.rule;
        }
        if name.eq_ignore_ascii_case("installer.exe") && self.is_updater_dir(&dir.lower) {
            return Some(Rule::Updater);
        }
        if name.eq_ignore_ascii_case("MEMORY.DMP") && dir.lower == self.windows {
            return Some(Rule::Crash);
        }
        None
    }

    pub fn old_enough(&self, rule: Rule, born: i64) -> bool {
        let info = rule.info();
        if info.min_age_days <= 0 && !info.before_logon {
            return true;
        }
        let mut limit = self.now - info.min_age_days * win::DAY;
        if info.before_logon {
            limit = limit.min(self.env.logon);
        }
        born <= limit
    }

    /// Hitung ulang status dari path saja. Dipakai tepat sebelum menghapus, terpisah dari hasil pindai.
    pub fn resolve(&self, dir: &str) -> Ctx {
        let mut parts = dir.trim_end_matches('\\').split('\\');
        let mut ctx = self.root(parts.next().unwrap_or(""));
        for p in parts {
            ctx = self.child(&ctx, p);
        }
        ctx
    }

    pub fn in_onedrive(&self, dir: &str) -> bool {
        let d = norm(dir);
        self.onedrive.as_ref().is_some_and(|o| d == *o || under(&d, o))
    }

    /// Folder Downloads Windows, atau folder lain yang namanya jelas tempat unduhan (misalnya D:\Download).
    pub fn in_downloads(&self, dir: &str) -> bool {
        let d = norm(dir);
        d == self.downloads || under(&d, &self.downloads) || d.split('\\').any(|s| s.contains("download") || s == "unduhan")
    }

    /// Tentukan status akhir sebuah file hasil pindai.
    pub fn judge(&self, f: &mut FileItem, tree: &Tree) {
        let dir = &tree.dirs[f.dir as usize];
        f.place = dir.place;
        if let Some(rule) = f.rule {
            f.level = Level::Safe;
            if !self.old_enough(rule, f.born) {
                f.level = Level::Protected;
                f.place = Place::Fresh;
            }
            return;
        }
        f.level = Level::Protected;
        let name = f.name.to_lowercase();
        let system = f.attr & win::ATTR_SYSTEM != 0;
        if dir.parent == NONE && norm(&dir.name) == self.system_root {
            let special = match name.as_str() {
                "hiberfil.sys" => Some(Place::Hibernate),
                "pagefile.sys" | "swapfile.sys" => Some(Place::PageFile),
                _ if system => Some(Place::System),
                _ => None,
            };
            if let Some(p) = special {
                f.place = p;
                return;
            }
        }
        if dir.place.protected() {
            return;
        }
        if system {
            f.place = if name == "pagefile.sys" { Place::PageFile } else { Place::SystemFile };
        } else if dir.place == Place::Other && tree.in_program_folder(f.dir) {
            f.place = Place::PortableProgram;
        } else {
            f.level = if looks_unused(f, tree, self, self.now) { Level::Unused } else { Level::Review };
        }
    }
}

// ---------------------------------------------------------------- saran untuk file pribadi

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Video,
    Audio,
    Image,
    Archive,
    Installer,
    DiskImage,
    VirtualDisk,
    Backup,
    Database,
    Project,
    Document,
    Email,
    AiModel,
    Broken,
    Log,
    Other,
}

impl Kind {
    pub const ALL: [Kind; 16] = {
        use Kind::*;
        [Video, Audio, Image, Archive, Installer, DiskImage, VirtualDisk, Backup, Database, Project, Document, Email, AiModel, Broken, Log, Other]
    };

    pub fn bit(self) -> u32 {
        1 << self as u32
    }
}

pub fn kind(name: &str) -> Kind {
    let Some((stem, ext)) = name.rsplit_once('.') else { return Kind::Other };
    if stem.is_empty() {
        return Kind::Other;
    }
    match ext.to_lowercase().as_str() {
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "flv" | "m4v" | "ts" | "mts" | "m2ts" | "mpg" | "mpeg" | "3gp" | "mxf" => Kind::Video,
        "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "wma" | "aiff" => Kind::Audio,
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "tif" | "tiff" | "webp" | "heic" | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" | "exr"
        | "hdr" => Kind::Image,
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "zst" | "cab" => Kind::Archive,
        "exe" | "msi" | "msix" | "msixbundle" | "appx" | "appxbundle" | "apk" | "xapk" | "aab" | "dmg" | "pkg" | "deb" | "rpm" => {
            Kind::Installer
        }
        "iso" | "img" | "wim" | "esd" | "ipsw" | "ova" => Kind::DiskImage,
        "vhd" | "vhdx" | "vmdk" | "vdi" | "qcow2" | "avhdx" => Kind::VirtualDisk,
        "bak" | "backup" | "old" | "tib" | "gho" | "mrimg" => Kind::Backup,
        "sql" | "mdf" | "ldf" | "ibd" | "sqlite" | "db" | "accdb" | "mdb" | "dump" => Kind::Database,
        "psd" | "psb" | "ai" | "aep" | "prproj" | "blend" | "max" | "c4d" | "ma" | "mb" | "fbx" | "skp" | "dwg" | "drp" | "als" | "afdesign"
        | "afphoto" | "af" | "cdr" | "kra" | "uproject" | "unitypackage" => Kind::Project,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "epub" | "csv" => Kind::Document,
        "pst" | "ost" | "mbox" => Kind::Email,
        "gguf" | "safetensors" | "ckpt" | "pt" | "pth" | "onnx" | "bin" => Kind::AiModel,
        "crdownload" | "part" | "partial" | "opdownload" | "!ut" => Kind::Broken,
        "log" | "etl" | "dmp" | "mdmp" | "hprof" => Kind::Log,
        _ => Kind::Other,
    }
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Video => "Video",
            Kind::Audio => "Audio",
            Kind::Image => t!("Gambar", "Image"),
            Kind::Archive => t!("Arsip", "Archive"),
            Kind::Installer => "Installer",
            Kind::DiskImage => t!("Image disk", "Disk image"),
            Kind::VirtualDisk => t!("Disk virtual", "Virtual disk"),
            Kind::Backup => t!("Cadangan", "Backup"),
            Kind::Database => "Database",
            Kind::Project => t!("Proyek", "Project"),
            Kind::Document => t!("Dokumen", "Document"),
            Kind::Email => "Email",
            Kind::AiModel => t!("Data biner", "Binary data"),
            Kind::Broken => t!("Unduhan terputus", "Broken download"),
            Kind::Log => "Log",
            Kind::Other => t!("Lainnya", "Other"),
        }
    }
}

/// Arsip yang folder hasil ekstraknya ada di sebelahnya.
pub fn has_extracted_twin(f: &FileItem, tree: &Tree) -> bool {
    if kind(&f.name) != Kind::Archive {
        return false;
    }
    let stem = f.name.rsplit_once('.').map_or("", |x| x.0).to_lowercase();
    tree.children(f.dir).iter().any(|c| c.size > f.length / 2 && c.name.to_lowercase() == stem)
}

fn looks_unused(f: &FileItem, tree: &Tree, c: &Classifier, now: i64) -> bool {
    let idle_for = |days: i64| now - f.touched > days * win::DAY;
    match kind(&f.name) {
        Kind::Broken => idle_for(7),
        Kind::Log => idle_for(30),
        Kind::Archive if idle_for(7) && has_extracted_twin(f, tree) => true,
        Kind::Archive => idle_for(90) && c.in_downloads(&tree.path(f.dir)),
        Kind::Installer | Kind::DiskImage => idle_for(30) && c.in_downloads(&tree.path(f.dir)),
        _ => false,
    }
}

/// Alasan singkat untuk kolom tabel.
pub fn reason(f: &FileItem, tree: &Tree) -> &'static str {
    if f.level == Level::Protected {
        return f.place.title();
    }
    if f.dup_of.is_some() {
        return t!("Duplikat", "Duplicate");
    }
    let k = kind(&f.name);
    if f.level == Level::Unused {
        match k {
            Kind::Archive if has_extracted_twin(f, tree) => return t!("Ada hasil ekstrak", "Already extracted"),
            Kind::Archive => return t!("Arsip lama", "Old archive"),
            Kind::Installer => return t!("Installer lama", "Old installer"),
            Kind::DiskImage => return t!("Image disk lama", "Old disk image"),
            Kind::Log => return t!("Log lama", "Old log"),
            _ => {}
        }
    }
    k.label()
}

pub fn explain(f: &FileItem, tree: &Tree, files: &[FileItem], c: &Classifier) -> String {
    if f.level == Level::Protected {
        return f.place.info().1.to_string();
    }
    let dir = tree.path(f.dir);
    let mut text = match f.dup_of {
        Some(keep) => {
            f!("Isinya tampak sama dengan {}. Salinan itu yang disarankan untuk disimpan.", "Its contents look the same as {}. That copy is the one suggested to keep.", tree.file_path(&files[keep as usize]))
        }
        None => match kind(&f.name) {
            Kind::Broken => t!("Unduhan yang tidak selesai. File seperti ini tidak bisa dibuka.", "A download that never finished. Files like this cannot be opened."),
            Kind::Installer => t!("File pemasang. Setelah programnya terpasang, biasanya tidak diperlukan lagi.", "A setup file. Usually not needed once the program is installed."),
            Kind::DiskImage => {
                t!("Image disk atau installer sistem. Biasanya bisa diunduh lagi, tetapi periksa dulu bila ini cadangan buatan Anda.", "A disk image or system installer. Usually you can download it again, but check first whether it is a backup you made.")
            }
            Kind::Archive if has_extracted_twin(f, tree) => {
                t!("Kemungkinan sudah diekstrak: folder bernama sama ada di sebelahnya. Pastikan isinya lengkap sebelum menghapus arsip ini.", "Probably extracted already: a folder with the same name is next to it. Make sure the contents are complete before deleting this archive.")
            }
            Kind::Archive => t!("Arsip. Bila isinya sudah diekstrak, arsipnya biasanya tidak diperlukan lagi.", "An archive. Once extracted, the archive itself is usually not needed."),
            Kind::Log => t!("Catatan atau rekaman error sebuah program. Jarang dibutuhkan lagi.", "A log or error record of a program. Rarely needed again."),
            Kind::VirtualDisk => t!("Berisi seluruh isi sebuah komputer virtual. Menghapusnya menghapus semua data di dalamnya.", "Holds an entire virtual computer. Deleting it deletes all data inside."),
            Kind::Backup => t!("File cadangan. Pastikan Anda punya salinan lain sebelum menghapusnya.", "A backup file. Make sure you have another copy before deleting it."),
            Kind::Database => t!("Bisa berisi data yang masih dipakai sebuah program. Periksa dulu.", "May hold data a program still uses. Check first."),
            Kind::Project => t!("File kerja. Pastikan proyeknya memang sudah selesai dan tersimpan di tempat lain.", "A work file. Make sure the project is finished and stored somewhere else."),
            Kind::Email => t!("Berisi email Anda. Jangan dihapus bila masih memakai Outlook atau aplikasi email.", "Contains your email. Do not delete it while you still use Outlook or another mail app."),
            Kind::AiModel => t!("Kemungkinan model AI atau data biner besar. Bisa diunduh lagi bila Anda tahu sumbernya.", "Probably an AI model or other large binary data. You can download it again if you know the source."),
            _ => t!("File pribadi. Hanya Anda yang tahu apakah file ini masih diperlukan.", "A personal file. Only you know whether you still need it."),
        }
        .to_string(),
    };
    if tree.in_program_folder(f.dir) {
        text += t!(" Foldernya berisi komponen program, jadi file ini mungkin bagian darinya.", " Its folder contains program components, so this file may be part of it.");
    }
    if c.in_onedrive(&dir) {
        text += t!(" File ini ada di OneDrive: menghapusnya juga menghapusnya dari cloud dan perangkat lain.", " This file is in OneDrive: deleting it also deletes it from the cloud and your other devices.");
    }
    text
}
