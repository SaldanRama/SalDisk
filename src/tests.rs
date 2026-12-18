//! Uji aturan dan penghapusan pada folder tiruan. Jalankan dengan `cargo test`.
//! `cargo test --release disk_asli -- --ignored --nocapture` memindai disk asli tanpa menghapus apa pun.

use crate::clean::{self, Cleaner, Target};
use crate::rules::{Classifier, Env, Level, Place, Rule};
use crate::scan::{self, FileItem, ScanResult};
use crate::ui::{App, Drive, Page};
use crate::win;
use eframe::egui;
use std::fs::{self, File, FileTimes, OpenOptions};
use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime};

struct Fake {
    root: String,
    env: Env,
}

impl Fake {
    fn new() -> Fake {
        static N: AtomicU32 = AtomicU32::new(0);
        let tmp = std::env::temp_dir();
        let root = format!(r"{}\saldisk-uji-{}-{}", tmp.to_str().unwrap().trim_end_matches('\\'), std::process::id(), N.fetch_add(1, Ordering::SeqCst));
        fs::create_dir_all(&root).unwrap();
        // Bentuk panjang, supaya sama dengan yang dikembalikan Windows.
        let root = fs::canonicalize(&root).unwrap().to_str().unwrap().trim_start_matches(r"\\?\").to_string();
        let p = format!(r"{root}\Users\budi");
        let env = Env {
            system_drive: "Q:\\".into(),
            windows: format!(r"{root}\Windows"),
            program_data: format!(r"{root}\ProgramData"),
            users: format!(r"{root}\Users"),
            local: format!(r"{p}\AppData\Local"),
            roaming: format!(r"{p}\AppData\Roaming"),
            local_low: format!(r"{p}\AppData\LocalLow"),
            onedrive: Some(format!(r"{p}\OneDrive")),
            downloads: format!(r"{p}\Downloads"),
            program_dirs: vec![format!(r"{root}\Program Files")],
            personal: vec![format!(r"{p}\Downloads"), format!(r"{p}\Documents"), format!(r"{p}\Desktop")],
            // Yang kedua meniru installer nakal yang mendaftarkan Desktop sebagai lokasinya.
            installed: vec![format!(r"{root}\AppTerdaftar"), format!(r"{p}\Desktop"), format!(r"{root}\Windows\System32")],
            logon: win::now(),
            profile: p,
        };
        Fake { root, env }
    }

    fn path(&self, rel: &str) -> String {
        format!(r"{}\{rel}", self.root)
    }

    fn make(&self, rel: &str, age_days: u64, data: &[u8]) -> String {
        let p = self.path(rel);
        fs::create_dir_all(win::long(p.rsplit_once('\\').unwrap().0)).unwrap();
        fs::write(win::long(&p), data).unwrap();
        self.age(&p, age_days);
        p
    }

    fn age(&self, path: &str, days: u64) {
        let t = SystemTime::now() - Duration::from_secs(days * 86400);
        let f = OpenOptions::new().write(true).open(win::long(path)).unwrap();
        f.set_times(FileTimes::new().set_created(t).set_modified(t).set_accessed(t)).unwrap();
    }

    fn scan(&self, c: &Classifier) -> ScanResult {
        scan::run(c, &[self.root.clone()], &scan::Progress::default()).unwrap()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(win::long(&self.root));
    }
}

fn find<'a>(s: &'a ScanResult, path: &str) -> Option<&'a FileItem> {
    s.safe.values().flatten().chain(&s.large).find(|f| s.tree.file_path(f).eq_ignore_ascii_case(path))
}

fn target(s: &ScanResult, path: &str) -> Target {
    let f = find(s, path).unwrap_or_else(|| panic!("tidak ditemukan: {path}"));
    Target {
        id: (f.rule, 0),
        path: path.to_string(),
        size: f.size,
        length: f.length,
        written: f.written,
        level: f.level,
        keep: f.dup_of.map(|k| s.tree.file_path(&s.large[k as usize])),
    }
}

const BIG: usize = 11 << 20;

#[test]
fn aturan_lokasi() {
    use Level::*;
    let f = Fake::new();
    let l = r"Users\budi\AppData\Local";
    let r = r"Users\budi\AppData\Roaming";
    let cases: Vec<(String, u64, Level, Option<Rule>)> = vec![
        (format!(r"{l}\Temp\a\b.tmp"), 10, Safe, Some(Rule::Temp)),
        (format!(r"{l}\Temp\baru.tmp"), 0, Protected, Some(Rule::Temp)),
        (format!(r"{l}\Temporary\x.tmp"), 99, Protected, None),
        (format!(r"{l}\Google\Chrome\User Data\Default\Cache\Cache_Data\f_1"), 0, Safe, Some(Rule::Browser)),
        (format!(r"{l}\Google\Chrome\User Data\Default\Login Data"), 99, Protected, None),
        (format!(r"{l}\Google\Chrome\User Data\Default\History"), 99, Protected, None),
        (format!(r"{l}\Google\Chrome\User Data\Default\IndexedDB\x\1.ldb"), 99, Protected, None),
        (format!(r"{r}\discord\Code Cache\js\1"), 0, Safe, Some(Rule::AppCache)),
        (format!(r"{r}\discord\Local Storage\leveldb\1.ldb"), 99, Protected, None),
        (format!(r"{r}\Mozilla\Firefox\Profiles\x.default\logins.json"), 99, Protected, None),
        (format!(r"{l}\Mozilla\Firefox\Profiles\x.default\cache2\entries\A"), 0, Safe, Some(Rule::Browser)),
        (format!(r"{r}\AplikasiLain\Cache\hasil.dat"), 99, Protected, None),
        (format!(r"{l}\CapCut\User Data\Cache\x.dat"), 99, Protected, None),
        (format!(r"{l}\npm-cache\_cacache\content\x"), 5, Safe, Some(Rule::Dev)),
        (format!(r"{l}\notion-updater\pending\n.exe"), 20, Safe, Some(Rule::Updater)),
        (format!(r"{l}\lain-updater\pending\n.exe"), 1, Protected, Some(Rule::Updater)),
        (format!(r"{l}\notion-updater\installer.exe"), 20, Safe, Some(Rule::Updater)),
        (format!(r"{l}\notion-updater\app.exe"), 99, Protected, None),
        (format!(r"{l}\Microsoft\Windows\INetCache\IE\x.gif"), 20, Safe, Some(Rule::WebCache)),
        (format!(r"{l}\Microsoft\Windows\INetCache\Content.Outlook\AB\kontrak.docx"), 99, Protected, None),
        (r"Windows\System32\kernel32.bin".into(), 999, Protected, None),
        (r"Windows\Installer\a.msi".into(), 999, Protected, None),
        (r"Windows\Temp\x.tmp".into(), 30, Safe, Some(Rule::WindowsTemp)),
        (r"Windows\SoftwareDistribution\Download\x.cab".into(), 30, Safe, Some(Rule::WindowsUpdate)),
        (r"Windows\SoftwareDistribution\DataStore\x.edb".into(), 30, Protected, None),
        (r"Windows\MEMORY.DMP".into(), 30, Safe, Some(Rule::Crash)),
        (r"Program Files\App\Code Cache\x".into(), 999, Protected, None),
        (r"Program Files\App\Temp\x.tmp".into(), 999, Protected, None),
        (r"ProgramData\Package Cache\x.msi".into(), 999, Protected, None),
        (r"AppTerdaftar\data.bin".into(), 999, Protected, None),
        (r"Users\siti\Downloads\x.zip".into(), 999, Protected, None),
        (r"Users\budi\.ssh\id_rsa".into(), 999, Protected, None),
        (r"Users\budi\.cargo\registry\x".into(), 999, Protected, None),
        (r"Users\budi\.ollama\models\m".into(), 999, Protected, None),
        (r"Users\budi\Downloads\setup.exe".into(), 60, Unused, None),
        (r"Users\budi\Downloads\setup-baru.exe".into(), 3, Review, None),
        (r"Users\budi\Downloads\film.mp4".into(), 900, Review, None),
        (r"Users\budi\Downloads\x.zip.crdownload".into(), 30, Unused, None),
        (r"Download\pasang.msi".into(), 60, Unused, None),
        (r"Users\budi\Documents\skripsi.docx".into(), 900, Review, None),
        (r"Users\budi\Desktop\foto.jpg".into(), 900, Review, None),
        (r"Users\budi\Documents\Temp\catatan.txt".into(), 900, Review, None),
        (r"Kerja\proyek\.git\objects\pack\p.pack".into(), 900, Protected, None),
        (r"Kerja\proyek\node_modules\x\big.node".into(), 900, Protected, None),
        (r"Kerja\proyek\render.mp4".into(), 900, Review, None),
        (r"Game\mesin.dll".into(), 900, Protected, None),
        (r"Game\data\besar.pak".into(), 900, Protected, None),
        (r"Laragon\unins000.exe".into(), 900, Protected, None),
        (r"Laragon\data\mysql.ibd".into(), 900, Protected, None),
    ];
    for (i, (rel, age, _, rule)) in cases.iter().enumerate() {
        // File di luar aturan cache baru didaftar bila besar. Isi dibuat berbeda supaya tidak dianggap duplikat.
        let mut data = vec![0u8; if rule.is_some() { 20 } else { BIG + i }];
        data[0] = i as u8;
        f.make(rel, *age, &data);
    }
    f.make(r"Kerja\sistem.bin", 900, &vec![9; BIG + 1000]);
    assert!(std::process::Command::new("attrib").args(["+s", &f.path(r"Kerja\sistem.bin")]).status().unwrap().success());

    let c = Classifier::new(f.env.clone());
    let s = f.scan(&c);
    let mut wrong = vec![];
    for (rel, age, level, rule) in &cases {
        match find(&s, &f.path(rel)) {
            Some(x) if x.level == *level && x.rule == *rule => {}
            // File kecil yang masih terlalu baru tidak ditampilkan sama sekali.
            None if *level == Level::Protected && rule.is_some() => {}
            x => wrong.push(format!("{rel} ({age} hari): harapan {level:?} {rule:?}, hasil {:?}", x.map(|x| (x.level, x.rule)))),
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    assert_eq!(find(&s, &f.path(r"Kerja\sistem.bin")).unwrap().place, Place::SystemFile);
    let total: u64 = s.tree.dirs[0].size;
    let each: u64 = walk(Path::new(&f.root));
    assert_eq!(total, each, "total folder sama dengan jumlah ukuran file");
    let _ = std::process::Command::new("attrib").args(["-s", &f.path(r"Kerja\sistem.bin")]).status();
}

fn walk(p: &Path) -> u64 {
    fs::read_dir(p).unwrap().flatten().map(|e| if e.path().is_dir() { walk(&e.path()) } else { e.metadata().unwrap().len() }).sum()
}

#[test]
fn folder_akar_drive_asli() {
    let c = Classifier::new(Env::real().unwrap());
    for p in [
        r"C:\$Recycle.Bin\S-1", r"C:\Windows\System32", r"C:\Windows.old\Users", r"D:\SteamLibrary\x", r"C:\Program Files\x", r"C:\ProgramData\x",
        r"C:\System Volume Information", r"D:\Windows\System32", r"D:\apa\steamapps\common\g",
    ] {
        let x = c.resolve(p);
        assert!(x.place.protected() && x.rule.is_none(), "{p}");
    }
    assert!(!c.resolve(r"D:\Video").place.protected());
}

#[test]
fn penghapusan_permanen() {
    let f = Fake::new();
    let t = r"Users\budi\AppData\Local\Temp";
    let ok = f.make(&format!(r"{t}\lama\dalam\1.tmp"), 10, &[1; 1000]);
    let ro = f.make(&format!(r"{t}\lama\dalam\ro.tmp"), 10, b"x");
    let busy = f.make(&format!(r"{t}\dipakai.tmp"), 10, b"x");
    let shared = f.make(&format!(r"{t}\dibuka.tmp"), 10, b"x");
    let changed = f.make(&format!(r"{t}\berubah.tmp"), 10, b"x");
    let deep = f.make(&format!(r"{t}\{}\x.tmp", vec!["p".repeat(60); 6].join("\\")), 10, b"x");
    let personal = f.make(r"Users\budi\Documents\penting.docx", 900, &vec![1; BIG]);
    let mut perm = fs::metadata(&ro).unwrap().permissions();
    perm.set_readonly(true);
    fs::set_permissions(&ro, perm).unwrap();

    let c = Classifier::new(f.env.clone());
    let s = f.scan(&c);
    let items: Vec<Target> = [&ok, &ro, &busy, &shared, &changed, &deep, &personal].iter().map(|p| target(&s, p)).collect();
    fs::write(&changed, "isi baru").unwrap();
    let log = f.path(r"log\riwayat.txt");
    let r;
    {
        let _a = OpenOptions::new().read(true).write(true).share_mode(0).open(&busy).unwrap();
        let _b = OpenOptions::new().read(true).share_mode(7).open(&shared).unwrap();
        r = Cleaner::new(&c, Some(log.clone())).delete(&items, &clean::Progress::default());
    }
    assert!(!win::exists(&ok) && !win::exists(&ro) && !win::exists(&deep), "{:?}", r.skipped);
    assert!(!win::exists(&f.path(&format!(r"{t}\lama"))), "folder kosong ikut dibersihkan");
    assert!(win::exists(&f.path(t)), "folder Temp sendiri tetap ada");
    assert!(win::exists(&busy) && win::exists(&shared), "file yang sedang dibuka tidak dihapus");
    assert!(win::exists(&changed), "file yang berubah tidak dihapus");
    assert!(win::exists(&personal), "file pribadi tidak bisa dihapus permanen");
    assert_eq!((r.gone.len(), r.skipped.values().sum::<u64>()), (3, 4));
    assert_eq!(r.skipped.get(clean::IN_USE), Some(&2));
    assert_eq!(fs::read_to_string(log).unwrap().lines().count(), 3);
}

#[test]
fn status_palsu_ditolak() {
    let f = Fake::new();
    let w = f.make(r"Windows\System32\a.bin", 900, &vec![1; BIG]);
    let c = Classifier::new(f.env.clone());
    let s = f.scan(&c);
    let mut t = target(&s, &w);
    let p = clean::Progress::default();
    assert!(Cleaner::new(&c, None).delete(&[t.clone()], &p).gone.is_empty());
    (t.level, t.id.0) = (Level::Safe, Some(Rule::Temp));
    assert!(Cleaner::new(&c, None).delete(&[t.clone()], &p).gone.is_empty());
    (t.level, t.id.0) = (Level::Review, None);
    assert!(Cleaner::new(&c, None).recycle(&[t], &p).gone.is_empty());
    assert!(win::exists(&w));
}

#[test]
fn junction_tidak_diikuti() {
    let f = Fake::new();
    let victim = f.make(r"Users\budi\Documents\korban\x.tmp", 10, b"isi");
    let bait = f.make(r"Users\budi\AppData\Local\Temp\tukar\x.tmp", 10, b"isi");
    let c = Classifier::new(f.env.clone());
    let mut trap = target(&f.scan(&c), &bait);

    // Folder Temp ditukar dengan junction ke Documents setelah pemindaian, dengan ukuran dan tanggal yang sama.
    let (dir, target_dir) = (bait.rsplit_once('\\').unwrap().0, victim.rsplit_once('\\').unwrap().0);
    fs::remove_dir_all(dir).unwrap();
    assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J", dir, target_dir]).output().unwrap().status.success());
    trap.written = win::stat(&victim).unwrap().written;
    let r = Cleaner::new(&c, None).delete(&[trap], &clean::Progress::default());
    assert!(r.gone.is_empty());
    assert_eq!(r.skipped.get(clean::LINK), Some(&1), "{:?}", r.skipped);
    assert!(win::exists(&victim));
    assert!(find(&f.scan(&c), &bait).is_none(), "pemindai tidak mengikuti junction");
    fs::remove_dir(dir).unwrap(); // hanya junction-nya
}

#[test]
fn duplikat_dan_arsip() {
    let f = Fake::new();
    let mut data: Vec<u8> = (0..BIG).map(|i| (i * 31 % 251) as u8).collect();
    let keep = f.make(r"Users\budi\Documents\klip.mp4", 900, &data);
    let copy = f.make(r"Users\budi\Documents\klip (1).mp4", 900, &data);
    *data.last_mut().unwrap() ^= 1;
    let other = f.make(r"Users\budi\Documents\beda.mp4", 900, &data);
    let zip = f.make(r"Users\budi\Documents\besar\paket.zip", 900, &vec![1; BIG + 5]);
    let inner = f.make(r"Users\budi\Documents\besar\paket\isi.bin", 900, &vec![2; BIG + 9]);
    let before = win::stat(&keep).unwrap().accessed;

    let c = Classifier::new(f.env.clone());
    let s = f.scan(&c);
    let level = |p: &str| find(&s, p).unwrap().level;
    assert_eq!(win::stat(&keep).unwrap().accessed, before, "pemindaian tidak mengubah tanggal akses");
    assert_eq!((level(&keep), level(&copy), level(&other)), (Level::Review, Level::Unused, Level::Review));
    assert_eq!((level(&zip), level(&inner)), (Level::Unused, Level::Review));
    let t = target(&s, &copy);
    assert_eq!(t.keep.as_deref(), Some(&*keep));

    // Bila yang disarankan untuk disimpan sudah hilang, salinannya tidak boleh ikut terhapus.
    fs::remove_file(&keep).unwrap();
    let r = Cleaner::new(&c, None).recycle(&[t], &clean::Progress::default());
    assert_eq!(r.skipped.get(clean::LAST_COPY), Some(&1));
    assert!(win::exists(&copy));
}

#[test]
fn recycle_bin() {
    let f = Fake::new();
    let p = f.make(r"Users\budi\Downloads\uji-saldisk.zip", 900, &vec![3; BIG]);
    let c = Classifier::new(f.env.clone());
    let t = target(&f.scan(&c), &p);
    let r = Cleaner::new(&c, None).recycle(&[t], &clean::Progress::default());
    assert_eq!(r.gone.len(), 1, "{:?}", r.skipped);
    assert!(!win::exists(&p));

    purge(&p);
}

/// Buang file uji dari Recycle Bin: hanya entri yang catatan asalnya persis file uji ini.
fn purge(path: &str) {
    let needle: Vec<u8> = path.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut removed = 0;
    for user in fs::read_dir(format!(r"{}$Recycle.Bin", &path[..3])).unwrap().flatten() {
        let Ok(items) = fs::read_dir(user.path()) else { continue };
        for info in items.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("$I")) {
            if fs::read(info.path()).is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle)) {
                let data = info.file_name().to_string_lossy().replacen("$I", "$R", 1);
                let data = user.path().join(data);
                if data.is_dir() { fs::remove_dir_all(data) } else { fs::remove_file(data) }.unwrap();
                fs::remove_file(info.path()).unwrap();
                removed += 1;
            }
        }
    }
    assert_eq!(removed, 1, "file uji ditemukan di Recycle Bin");
}

/// Menjalankan tampilan tanpa jendela dan mengeklik tombolnya dengan mouse tiruan.
struct Robot {
    app: App,
    ctx: egui::Context,
    nodes: Vec<(egui::accesskit::NodeId, egui::accesskit::Node)>,
    /// Kapan aplikasi minta digambar lagi.
    next: Duration,
}

impl Robot {
    fn frame(&mut self, events: Vec<egui::Event>) {
        let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1120.0, 700.0)));
        let app = &mut self.app;
        let out = self.ctx.run(egui::RawInput { screen_rect, events, focused: true, ..Default::default() }, |ctx| app.frame(ctx));
        self.next = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        self.nodes = out.platform_output.accesskit_update.map(|u| u.nodes).unwrap_or_default();
    }

    fn node(&self, name: &str) -> Option<&(egui::accesskit::NodeId, egui::accesskit::Node)> {
        let find = |test: &dyn Fn(&str) -> bool| self.nodes.iter().find(|(_, n)| n.label().is_some_and(test) && !n.is_disabled());
        find(&|l| l == name).or_else(|| find(&|l| l.starts_with(name)))
    }

    fn click(&mut self, name: &str) {
        let b = self.node(name).unwrap_or_else(|| panic!("tombol tidak ada: {name}")).1.bounds().unwrap();
        let pos = egui::pos2((b.x0 + b.x1) as f32 / 2.0, (b.y0 + b.y1) as f32 / 2.0);
        assert!(pos.x < 1120.0 && pos.y < 700.0, "{name} di luar jendela");
        let press = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        self.frame(vec![press(true)]);
        self.frame(vec![press(false)]);
        self.frame(vec![]);
    }

    fn key(&mut self, key: egui::Key) {
        self.frame(vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
        self.frame(vec![]);
    }

    fn wait(&mut self) {
        while self.app.busy() {
            std::thread::sleep(Duration::from_millis(20));
            self.frame(vec![]);
        }
        self.frame(vec![]);
    }
}

/// Animasi berhenti sendiri di setiap halaman, dan tidak ada sama sekali bila efek animasi Windows dimatikan.
#[test]
fn animasi_berhenti_sendiri() {
    for animate in [true, false] {
        let f = Fake::new();
        f.make(r"Users\budi\AppData\Local\Temp\besar.tmp", 10, &vec![1; 2 << 20]);
        f.make(r"Users\budi\Documents\klip.mp4", 900, &vec![7; BIG]);
        let drive = Drive { root: f.root.clone(), label: "Uji".into(), total: 1 << 40, free: 1 << 39, on: true };
        let mut app = App::new(f.env.clone(), f.path("riwayat.txt"), vec![drive], fake_hives::<4>(&f));
        app.animate = animate;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.setup(&ctx);
        let mut r = Robot { app, ctx, nodes: vec![], next: Duration::ZERO };
        let calm = |r: &mut Robot, what: &str| {
            let (t, mut n) = (Instant::now(), 0);
            while r.next < Duration::from_millis(500) || !r.app.perf.settled() {
                assert!(t.elapsed() < Duration::from_secs(20), "{what} menggambar terus-menerus");
                std::thread::sleep(Duration::from_millis(10));
                r.frame(vec![]);
                n += 1;
            }
            n
        };
        r.frame(vec![]);
        calm(&mut r, "awal");
        r.click("Pindai");
        r.wait();
        calm(&mut r, "hasil pindai");
        for page in ["Aman dihapus", "Periksa dulu", "Peta folder", "Riwayat hapus", "Startup", "Kesehatan", "Jadwal bersih", "Ringkasan"] {
            r.click(page);
            let n = calm(&mut r, page);
            // Memindahkan mouse dan menggambar hasil bacaan tetap butuh beberapa gambar.
            assert!(if animate { n > 5 } else { n < 5 || ["Startup", "Kesehatan"].contains(&page) }, "{page}: {n} gambar");
        }
        // Masuk dan keluar folder di peta sambil kotaknya masih bergerak.
        r.click("Peta folder");
        r.click(&f.root);
        r.click("Users");
        r.click("budi");
        assert!(r.app.folder.is_some());
        r.click("Semua drive");
        assert!(r.app.folder.is_none());
        calm(&mut r, "peta");
        r.click("Aman dihapus");
        r.click("Bersihkan");
        assert!(r.app.dialog.is_some());
        calm(&mut r, "dialog");
        r.click("Batal");
        calm(&mut r, "dialog ditutup");
    }
    drop_key(4);
}

#[test]
fn tampilan_dari_awal_sampai_hapus() {
    let f = Fake::new();
    let tmp = f.make(r"Users\budi\AppData\Local\Temp\besar.tmp", 10, &vec![1; 2 << 20]);
    let data: Vec<u8> = (0..BIG).map(|i| (i % 253) as u8).collect();
    let keep = f.make(r"Users\budi\Documents\klip.mp4", 900, &data);
    let one = f.make(r"Users\budi\Documents\klip (1).mp4", 900, &data);
    let two = f.make(r"Users\budi\Documents\klip (2).mp4", 900, &data);
    let system = f.make(r"Windows\System32\a.bin", 900, &vec![4; BIG]);
    let log = f.path(r"riwayat.txt");

    let drive = Drive { root: f.root.clone(), label: "Uji".into(), total: 1 << 40, free: 1 << 39, on: true };
    let app = App::new(f.env.clone(), log.clone(), vec![drive], fake_hives::<1>(&f));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    assert!(app.setup(&ctx));
    let mut r = Robot { app, ctx, nodes: vec![], next: Duration::ZERO };
    r.frame(vec![]);
    r.frame(vec![]);
    assert!(r.node("Aman dihapus").is_none(), "halaman hasil terkunci sebelum pindai");
    r.click("Pindai");
    r.wait();
    assert_eq!(r.app.page, Page::Overview);

    // Aman dihapus: batal, Esc, lalu Enter yang tidak sengaja tidak boleh menghapus apa pun.
    r.click("Aman dihapus");
    assert!(r.app.groups.iter().all(|g| g.on == g.rule.is_some()), "Recycle Bin tidak tercentang sendiri");
    r.click("Bersihkan");
    assert!(r.app.dialog.is_some());
    r.click("Batal");
    r.click("Bersihkan");
    r.key(egui::Key::Escape);
    assert!(r.app.dialog.is_none() && !r.app.busy());
    r.click("Bersihkan");
    r.key(egui::Key::Enter);
    assert!(r.app.dialog.is_none() && !r.app.busy() && win::exists(&tmp));
    r.click("Bersihkan");
    r.click("Hapus permanen");
    r.wait();
    assert!(!win::exists(&tmp) && win::exists(&keep) && win::exists(&system));
    r.click("Selesai");
    assert_eq!(r.app.totals.safe, 0);

    // Satu salinan duplikat ke Recycle Bin.
    r.click("Mungkin tak terpakai");
    assert_eq!(r.app.table.rows.len(), 2);
    let copies: Vec<_> = r.app.checked.iter().collect();
    assert!(copies.is_empty(), "tidak ada file pribadi yang tercentang sendiri");
    r.click("Pilih klip (1)");
    r.click("Pindahkan ke Recycle Bin");
    r.click("Pindahkan");
    r.wait();
    assert!(!win::exists(&one) && win::exists(&two) && win::exists(&keep));
    purge(&one);
    r.click("Selesai");

    // Bila file yang disimpan dibuang, salinan terakhir tidak lagi disebut duplikat.
    r.click("Periksa dulu");
    r.click("Pilih klip.mp4");
    r.click("Pindahkan ke Recycle Bin");
    r.click("Pindahkan");
    r.wait();
    purge(&keep);
    r.click("Selesai");
    let s = r.app.result.as_ref().unwrap();
    let sys = find(s, &system).unwrap();
    assert!(s.tree.dirs[sys.dir as usize].place == Place::System, "System32 tetap bagian dari Windows walau tercatat oleh installer");
    let last = find(s, &two).unwrap();
    assert!(last.level == Level::Review && last.dup_of.is_none());
    fs::remove_file(&log).unwrap_or_else(|_| panic!("riwayat tidak ditulis"));
    assert_eq!(s.tree.dirs[0].size, walk(Path::new(&f.root)), "ukuran folder mengikuti penghapusan");

    // File sistem tidak punya centang maupun tombol hapus.
    r.click("Dilindungi");
    assert_eq!(r.app.table.rows.len(), 1);
    assert!(r.node("Pilih").is_none() && r.node("Pindahkan").is_none());
    for page in ["Peta folder", "Riwayat hapus", "Ringkasan"] {
        r.click(page);
    }
    r.click("Peta folder");
    r.click(&f.root);
    r.click("Users");
    assert!(r.app.folder.is_some());
    r.click("Naik satu folder");
    r.click("Semua drive");
    assert!(r.app.folder.is_none());
    drop_key(1);
}

#[test]
#[ignore]
fn disk_asli() {
    let c = Classifier::new(Env::real().unwrap());
    let roots: Vec<String> = win::drive_roots().into_iter().filter(|r| win::drive_type(r) == win::DRIVE_FIXED).collect();
    let s = scan::run(&c, &roots, &scan::Progress::default()).unwrap();
    let gb = |b: u64| format!("{:.2} GB", b as f64 / (1u64 << 30) as f64);
    let total: u64 = s.tree.roots.iter().map(|&r| s.tree.dirs[r as usize].size).sum();
    println!("{} file, {}, {:.0} detik, ditolak {}", s.files, gb(total), s.elapsed.as_secs_f32(), s.denied);
    for r in Rule::ALL {
        let v = s.safe.get(&r).map_or(&[][..], |v| v);
        println!("  AMAN {:<28}{:>8}  {}", r.info().title, v.len(), gb(v.iter().map(|f| f.size).sum()));
    }
    for l in [Level::Review, Level::Protected, Level::Unused] {
        let v: Vec<_> = s.large.iter().filter(|f| f.level == l).collect();
        println!("  {l:?}: {} file, {}", v.len(), gb(v.iter().map(|f| f.size).sum()));
    }
    if let Ok(out) = std::env::var("SALDISK_DAFTAR") {
        let mut v: Vec<String> = s.large.iter().map(|f| format!("{:?}\t{}\t{}", f.level, f.size, s.tree.file_path(f))).collect();
        v.sort();
        File::create(&out).unwrap();
        fs::write(out, v.join("\n")).unwrap();
    }
}

#[test]
fn alamat_versi_store() {
    let (p, f, l) = (r"C:\Program Files\WindowsApps\X.SalDisk_3.2.1.0_x64__abc", "X.SalDisk_abc", r"C:\Users\budi\AppData\Local");
    let tetap = win::stable_name(&format!(r"{p}\SalDisk.exe"), p, f, l);
    assert_eq!(tetap.as_deref(), Some(r"C:\Users\budi\AppData\Local\Microsoft\WindowsApps\X.SalDisk_abc\SalDisk.exe"));
    assert_eq!(win::stable_name(r"D:\Alat\SalDisk.exe", p, f, l), None, "dibuka oleh aplikasi Store lain");
    assert_eq!(win::stable_name(&format!(r"{p}lain\SalDisk.exe"), p, f, l), None);
    let exe = std::env::current_exe().unwrap();
    assert_eq!(win::me(), exe.to_string_lossy(), "versi biasa memakai lokasinya sendiri");
}

#[test]
fn riwayat_dari_nama_lama() {
    let f = Fake::new();
    let old = f.make(r"SapuDisk\riwayat-hapus.txt", 1, b"lama");
    let new = f.path(r"SalDisk\riwayat-hapus.txt");
    crate::ui::adopt_history(&old, &new);
    assert_eq!(fs::read(&new).unwrap(), b"lama");
    fs::write(&new, "baru").unwrap();
    crate::ui::adopt_history(&old, &new);
    assert_eq!(fs::read(&new).unwrap(), b"baru", "riwayat baru tidak ditimpa");
    assert!(win::exists(&old));
}

/// `cargo test --release biaya_gambar -- --ignored --nocapture`: waktu CPU untuk menyusun satu gambar tiap halaman pada disk asli.
#[test]
#[ignore]
fn biaya_gambar() {
    let mut app = App::real().unwrap();
    let ctx = egui::Context::default();
    app.setup(&ctx);
    app.start_scan(&ctx);
    while app.busy() {
        std::thread::sleep(Duration::from_millis(100));
        app.poll(&ctx);
    }
    let drive = app.result.as_ref().unwrap().tree.roots[0];
    for page in [Page::Overview, Page::Safe, Page::Files(Level::Review), Page::Files(Level::Protected), Page::Map, Page::History] {
        app.go(page);
        app.open_folder(Some(drive));
        let mut draw = |n: u32| {
            let t = std::time::Instant::now();
            for i in 0..n {
                let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1536.0, 840.0)));
                let events = vec![egui::Event::PointerMoved(egui::pos2(500.0 + (i % 300) as f32, 400.0))];
                let out = ctx.run(egui::RawInput { screen_rect, events, time: Some(i as f64 / 60.0), ..Default::default() }, |ctx| app.frame(ctx));
                ctx.tessellate(out.shapes, 1.25);
            }
            t.elapsed() / n
        };
        draw(30);
        println!("{page:?}: {:?} per gambar", draw(200));
    }
}

/// Hanya membaca. Dipakai untuk memeriksa hasil fitur Performa di komputer ini.
#[test]
#[ignore]
fn performa_asli() {
    use crate::{fmt, health, monitor, programs, startup};
    let env = Env::real().unwrap();
    let h = startup::Hives::real(&format!(r"{}\SalDisk", env.local));
    let clock = std::time::Instant::now();
    let first = (startup::programs(&h), clock.elapsed());
    let second = (startup::services(&h), clock.elapsed());
    for (name, (list, took)) in [("PROGRAM", first), ("LAYANAN", second)] {
        println!("== {name} {} ({took:?})", list.len());
        for i in list {
            println!("{} {:?} {:?} | {} | {} | {} | {}", if i.on { "ON " } else { "off" }, i.advice, i.source, i.id, i.title, i.company, i.program);
        }
    }
    let mut s = monitor::Sampler::default();
    s.sample();
    std::thread::sleep(Duration::from_secs(1));
    let t = std::time::Instant::now();
    let mut m = s.sample();
    println!("== BEBAN {:?} cpu {:.1}% ram {}/{} proses {} io {}", t.elapsed(), m.cpu, fmt::size(m.ram), fmt::size(m.ram_total), m.processes, fmt::size(m.io));
    m.apps.sort_by_key(|a| std::cmp::Reverse(a.ram));
    for a in m.apps.iter().take(22) {
        println!("{} | {} proses | {} | {:.1}% | {}/dtk | jendela {} | kunci {}", a.title, a.pids.len(), fmt::size(a.ram), a.cpu, fmt::size(a.io), a.windowed, a.system);
    }
    let t = std::time::Instant::now();
    let list = programs::list(&h);
    println!("== TERPASANG {} ({:?})", list.len(), t.elapsed());
    for p in &list {
        let real = programs::measured(p, &list, &env);
        let sisa = programs::leftovers(p, &list.iter().filter(|o| *o != p).cloned().collect::<Vec<_>>(), &env);
        println!("{} | {} | {} -> {:?} | {:?} | {:?} | {:?}", p.title, p.company, fmt::size(p.size), real.map(fmt::size), p.opened.map(fmt::ago), programs::uninstaller(p), sisa);
    }
    println!("ukuran {:?}", t.elapsed());
    let drives: Vec<_> = win::drive_roots().into_iter().map(|r| (r.clone(), r.clone(), win::drive_space(&r).0, win::drive_space(&r).1)).filter(|d| d.2 > 0).collect();
    for c in health::run(&drives) {
        println!("{:?} {:?} {} | {} | {} | {:?}", c.part, c.state, c.title, c.value, c.verdict, c.facts);
    }
}

const TEST_KEY: &str = r"Software\SalDisk-uji";

/// Registry tiruan di bawah kunci uji, supaya pengaturan asli tidak tersentuh. Tiap uji memakai nomornya sendiri.
fn test_key(n: u32) -> String {
    format!("{TEST_KEY}-{}-{n}", std::process::id())
}

fn open_key<const N: u32, const MACHINE: bool>() -> winreg::RegKey {
    let root = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    root.create_subkey(format!(r"{}\{}", test_key(N), if MACHINE { "machine" } else { "user" })).unwrap().0
}

fn fake_hives<const N: u32>(f: &Fake) -> crate::startup::Hives {
    crate::startup::Hives { user: open_key::<N, false>, machine: open_key::<N, true>, notes: f.path("layanan.txt"), folders: [None, None] }
}

fn drop_key(n: u32) {
    let _ = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).delete_subkey_all(test_key(n));
}

#[test]
fn startup_bisa_dikembalikan_dan_sisa_program() {
    use crate::{programs, startup};
    let f = Fake::new();
    let h = fake_hives::<2>(&f);
    let run = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let (key, _) = (h.user)().create_subkey(run).unwrap();
    key.set_value("Steam", &r"C:\Windows\explorer.exe -silent").unwrap();
    key.set_value("SecurityHealth", &r"C:\Windows\explorer.exe").unwrap();
    let state = |id: &str| startup::programs(&h).into_iter().find(|i| i.id == id).unwrap();
    assert!(startup::set(&h, &state("Steam"), false) && !state("Steam").on);
    assert!(startup::set(&h, &state("Steam"), true) && state("Steam").on);
    assert!(!startup::set(&h, &state("SecurityHealth"), false) && state("SecurityHealth").on, "keamanan terkunci");
    assert!(key.get_value::<String, _>("Steam").is_ok(), "entri aslinya tidak dihapus");

    // Folder sisa: hanya yang bernama sama persis; data pengguna ditandai.
    let (u, _) = (h.user)().create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Contoh").unwrap();
    u.set_value("DisplayName", &"Contoh Aplikasi 1.2").unwrap();
    u.set_value("UninstallString", &r"C:\tidak\ada.exe").unwrap();
    f.make(r"Program Files\Contoh Aplikasi\a.dll", 1, b"x");
    f.make(r"Program Files\Contoh Aplikasi Lain\a.dll", 1, b"x");
    f.make(r"Users\budi\AppData\Roaming\Contoh Aplikasi\simpanan.dat", 1, b"x");
    f.make(r"Users\budi\Documents\Contoh Aplikasi\karya.doc", 1, b"x");
    let p = programs::list(&h).remove(0);
    let left = programs::leftovers(&p, &[], &f.env);
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(!left[0].data && left[1].data);
    assert!(programs::recycle(&left[0], &p, &h, &f.env, &f.path("log.txt")).is_err(), "masih terpasang");
    drop_key(2);
}

#[test]
fn bersih_terjadwal_hanya_yang_dipilih() {
    use crate::schedule::{self, Plan};
    let f = Fake::new();
    let tmp = f.make(r"Users\budi\AppData\Local\Temp\lama.tmp", 10, b"x");
    let cache = f.make(r"Users\budi\AppData\Roaming\uji\Code Cache\1", 10, b"x");
    let data = f.make(r"Users\budi\AppData\Roaming\uji\simpanan.dat", 900, b"x");
    let (dir, log) = (f.path("atur"), f.path("log.txt"));
    assert!(schedule::clean(f.env.clone(), &dir, &log).is_none() && win::exists(&tmp), "mati secara bawaan");
    let plan = Plan { on: true, rules: vec![Rule::Temp], ..Plan::default() };
    assert!(plan.save(&dir) && Plan::load(&dir) == plan);
    assert_eq!(schedule::clean(f.env.clone(), &dir, &log).unwrap().1, 1);
    assert!(!win::exists(&tmp) && win::exists(&cache) && win::exists(&data));
}

#[test]
fn halaman_performa() {
    let f = Fake::new();
    let h = fake_hives::<3>(&f);
    let version = r"Software\Microsoft\Windows\CurrentVersion";
    let (run, _) = (h.user)().create_subkey(format!(r"{version}\Run")).unwrap();
    for id in ["Steam", "Rainmeter", "SecurityHealth"] {
        run.set_value(id, &f.make(&format!(r"Program Files\Uji\{id}.exe"), 1, b"x")).unwrap();
    }
    // rundll32 tanpa argumen langsung selesai tanpa melakukan apa pun.
    let key = format!(r"{version}\Uninstall\Contoh");
    let (u, _) = (h.user)().create_subkey(&key).unwrap();
    u.set_value("DisplayName", &"Contoh Aplikasi 1.2").unwrap();
    u.set_value("UninstallString", &r"C:\Windows\System32\rundll32.exe").unwrap();
    let left = f.make(r"Program Files\Contoh Aplikasi\a.dll", 1, b"x");
    let save = f.make(r"Users\budi\AppData\Roaming\Contoh Aplikasi\simpanan.dat", 1, b"x");
    let log = f.path(r"atur\riwayat.txt");

    let app = App::new(f.env.clone(), log.clone(), vec![], h.clone());
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    assert!(app.setup(&ctx));
    let mut r = Robot { app, ctx, nodes: vec![], next: Duration::ZERO };
    let settle = |r: &mut Robot| {
        for _ in 0..500 {
            r.frame(vec![]);
            if r.app.perf.settled() && !r.app.busy() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        r.frame(vec![]);
    };
    let on = |id: &str| crate::startup::programs(&h).iter().any(|i| i.id == id && i.on);

    r.frame(vec![]);
    r.frame(vec![]);
    r.click("Startup");
    settle(&mut r);
    r.click("Saklar Steam");
    r.frame(vec![]);
    assert!(!on("Steam"), "yang aman langsung mati");
    r.click("Saklar Steam");
    assert!(on("Steam"));
    assert_eq!(r.nodes.iter().filter(|n| n.1.label().is_some_and(|l| l.starts_with("Saklar"))).count(), 2, "keamanan tidak punya saklar");

    r.click("Monitor beban");
    for _ in 0..300 {
        r.frame(vec![]);
        if r.app.perf.load.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    r.frame(vec![]);
    assert!(r.app.perf.load.as_ref().unwrap().apps.iter().any(|a| a.system) && r.node("CPU").is_some());

    r.click("Copot program");
    settle(&mut r);
    assert_eq!(r.app.perf.programs.len(), 1);
    r.click("Copot program"); // menu dan tombol bernama sama; yang pertama adalah menunya
    let b = r.nodes.iter().filter(|n| n.1.label() == Some("Copot program")).last().unwrap().1.bounds().unwrap();
    let pos = egui::pos2((b.x0 + b.x1) as f32 / 2.0, (b.y0 + b.y1) as f32 / 2.0);
    let press = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    r.frame(vec![egui::Event::PointerMoved(pos)]);
    r.frame(vec![press(true)]);
    r.frame(vec![press(false)]);
    r.frame(vec![]);
    assert!(r.app.dialog.as_ref().is_some_and(|d| d.title == "Copot Contoh Aplikasi 1.2?"));
    r.app.confirm(&r.ctx.clone());
    r.frame(vec![]);
    std::thread::sleep(Duration::from_millis(100));
    r.frame(vec![]);
    assert!(r.app.dialog.is_none(), "menunggu selama entrinya masih ada");
    (h.user)().delete_subkey_all(&key).unwrap();
    settle(&mut r);
    std::thread::sleep(Duration::from_millis(50));
    settle(&mut r);
    let choices = r.app.dialog.as_ref().unwrap().choices.clone();
    assert_eq!(choices.iter().map(|c| c.1).collect::<Vec<_>>(), [true, false], "data pengguna tidak tercentang: {choices:?}");
    r.frame(vec![]);
    r.click("Pindahkan");
    settle(&mut r);
    assert!(!win::exists(&left) && win::exists(&save), "hanya folder program yang dipindahkan");
    assert!(fs::read_to_string(&log).unwrap().contains("Contoh Aplikasi"));
    purge(left.rsplit_once('\\').unwrap().0);
    r.click("Selesai");

    r.click("Kesehatan");
    settle(&mut r);
    assert!(r.app.perf.health.value.as_ref().is_some_and(|h| h.len() >= 2));

    r.click("Jadwal bersih");
    assert!(r.node("Simpan jadwal").is_none(), "tidak ada yang perlu disimpan");
    r.click("Bersihkan otomatis");
    r.click("Cache browser");
    r.click("Simpan jadwal");
    let plan = crate::schedule::Plan::load(&f.path("atur"));
    assert!(plan.on && !plan.rules.contains(&Rule::Browser) && plan.rules.contains(&Rule::Temp));
    drop_key(3);
}

/// Membuat satu tugas uji di Task Scheduler lalu menghapusnya lagi.
#[test]
#[ignore]
fn jadwal_windows() {
    use crate::schedule::{register, registered, unregister};
    let f = Fake::new();
    let name = format!("SalDisk uji {}", std::process::id());
    assert!(!registered(&name));
    let made = register(&name, r"C:\Tidak Ada\A & B\SalDisk.exe", 7, &f.path("atur"));
    let seen = registered(&name);
    assert!(unregister(&name) && !registered(&name));
    assert!(made && seen);
}

/// Menutup dan menghentikan program uji yang dibuka uji ini sendiri. Lokasinya dari variabel SALDISK_KORBAN.
#[test]
#[ignore]
fn tutup_program() {
    use crate::{monitor::Sampler, sys};
    let exe = std::env::var("SALDISK_KORBAN").unwrap();
    for force in [false, true] {
        let mut child = std::process::Command::new(&exe).spawn().unwrap();
        std::thread::sleep(Duration::from_secs(3));
        let s = Sampler::default().sample();
        let a = s.apps.iter().find(|a| a.pids.iter().any(|p| p.0 == child.id())).unwrap();
        assert!(a.windowed && !a.system && a.pids.len() == 1, "{} {:?}", a.title, a.pids);
        let (pid, born) = a.pids[0];
        assert!(!sys::kill(pid, born + 1), "nomor proses yang dipakai ulang tidak ikut dihentikan");
        if force {
            assert!(sys::kill(pid, born));
        } else {
            sys::ask_close(&a.pids);
        }
        std::thread::sleep(Duration::from_secs(2));
        assert!(child.try_wait().unwrap().is_some(), "belum menutup, paksa = {force}");
    }
}
