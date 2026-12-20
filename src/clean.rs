//! Satu-satunya bagian yang menghapus file. Setiap file diperiksa ulang dari nol tepat sebelum dihapus,
//! sehingga hasil pindai yang sudah basi tidak bisa menyebabkan salah hapus.

use crate::rules::{norm, under, Classifier, Ctx, Level, Rule, BROWSERS};
use crate::scan::{self, FileItem, ScanResult};
use crate::win;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};

/// Salinan data file yang dibawa ke thread penghapus.
#[derive(Clone)]
pub struct Target {
    /// Penanda dari pemanggil, dikembalikan bila file berhasil dihapus.
    pub id: (Option<Rule>, u32),
    pub path: String,
    pub size: u64,
    pub length: u64,
    pub written: i64,
    pub level: Level,
    /// Path salinan yang harus masih ada, untuk duplikat.
    pub keep: Option<String>,
}

#[derive(Default)]
pub struct Report {
    pub gone: Vec<(Option<Rule>, u32)>,
    pub bytes: u64,
    /// Alasan dilewati dan jumlahnya.
    pub skipped: BTreeMap<Why, u64>,
}

impl Report {
    pub fn skip(&mut self, why: Why, n: u64) {
        *self.skipped.entry(why).or_default() += n;
    }
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
    /// Byte yang sudah dan yang harus disalin. Nol bila pekerjaannya tidak menyalin.
    pub bytes: AtomicU64,
    pub size: AtomicU64,
    /// Tahap akhir yang singkat dan tidak bisa dibatalkan lagi.
    pub sealed: AtomicBool,
    pub current: Mutex<String>,
}

impl Progress {
    pub fn show(&self, path: &str) {
        if let Ok(mut c) = self.current.try_lock() {
            c.clear();
            c.push_str(path);
        }
    }
}

/// Sebutan pemindahan di riwayat.
pub const MOVED: &str = "dipindah";

/// Folder tujuan bawaan di drive `to` untuk file dari drive asal `from`.
pub fn moved_home(to: &str, from: &str) -> String {
    let letter = &from[..1];
    format!("{to}{}", f!("Dipindah dari {letter}", "Moved from {letter}"))
}

/// Alasan sebuah file atau folder dilewati.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Why {
    InUse,
    NoAccess,
    Changed,
    NotAllowed,
    Link,
    BinFull,
    TooLong,
    LastCopy,
    Failed,
    /// Programnya masih terbuka.
    Open(String),
    BinItem,
    StillInstalled,
    NoRoom,
    CopyFailed,
    HasLinks,
    HasDriver,
    Cancelled,
}

impl std::fmt::Display for Why {
    fn fmt(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        let s = match self {
            Why::InUse => t!("sedang dipakai program lain", "in use by another program"),
            Why::NoAccess => t!("tidak diizinkan Windows (coba mode administrator)", "Windows denied access (try administrator mode)"),
            Why::Changed => t!("berubah sejak dipindai", "changed since the scan"),
            Why::NotAllowed => t!("berada di lokasi yang dilindungi", "in a protected location"),
            Why::Link => t!("berada di balik tautan folder", "behind a folder link"),
            Why::BinFull => t!("tidak muat di Recycle Bin", "does not fit in the Recycle Bin"),
            Why::TooLong => t!("path terlalu panjang untuk Recycle Bin", "path too long for the Recycle Bin"),
            Why::LastCopy => t!("ternyata salinan terakhir", "turned out to be the last copy"),
            Why::Failed => t!("ditolak Windows", "refused by Windows"),
            Why::Open(name) => return out.write_str(&f!("karena {} masih terbuka", "because {} is still open", name)),
            Why::BinItem => t!("item Recycle Bin gagal dihapus", "Recycle Bin item could not be deleted"),
            Why::StillInstalled => t!("programnya ternyata masih terpasang", "the program is still installed"),
            Why::NoRoom => t!("drive tujuan tidak cukup", "not enough room on the target drive"),
            Why::CopyFailed => t!("gagal disalin, aslinya tidak diubah", "could not be copied, the original is untouched"),
            Why::HasLinks => t!("berisi tautan folder atau file yang hanya ada di cloud", "contains folder links or files that exist only in the cloud"),
            Why::HasDriver => t!("berisi driver, jadi harus tetap di tempatnya", "contains a driver, so it has to stay where it is"),
            Why::Cancelled => t!("dibatalkan", "cancelled"),
        };
        out.write_str(s)
    }
}

/// Ruang yang disisakan di drive tujuan.
pub const SPARE: u64 = 200 << 20;

pub struct Cleaner<'a> {
    c: &'a Classifier,
    running: HashSet<String>,
    links: HashMap<String, bool>,
    dirs: HashMap<String, Ctx>,
    log: Option<File>,
    log_path: Option<String>,
}

impl<'a> Cleaner<'a> {
    pub fn new(c: &'a Classifier, log_path: Option<String>) -> Cleaner<'a> {
        Cleaner { c, running: win::running_programs(), links: HashMap::new(), dirs: HashMap::new(), log: None, log_path }
    }

    /// Nama program yang sedang berjalan dan memiliki cache ini.
    pub fn running_owner(&self, dir: &str) -> Option<String> {
        let path = norm(dir) + "\\";
        if let Some(b) = BROWSERS.iter().find(|b| path.contains(b.0)) {
            return self.running.contains(b.1).then(|| b.2.to_string());
        }
        for root in [&self.c.env.local, &self.c.env.roaming] {
            if !under(&path, &norm(root)) {
                continue;
            }
            for part in dir.get(root.trim_end_matches('\\').len() + 1..).unwrap_or("").split('\\').take(2) {
                let p = part.to_lowercase();
                if !p.is_empty() && (self.running.contains(&p) || self.running.contains(&p.replace(' ', ""))) {
                    return Some(part.to_string());
                }
            }
        }
        None
    }

    /// Err berisi alasan kenapa file tidak boleh dihapus.
    pub fn check(&mut self, t: &Target) -> Result<(), Why> {
        let no = Err;
        if t.level == Level::Protected {
            return no(Why::NotAllowed);
        }
        let Some((dir, name)) = t.path.rsplit_once('\\') else { return no(Why::NotAllowed) };
        if !self.dirs.contains_key(dir) {
            self.dirs.insert(dir.to_string(), self.c.resolve(dir));
        }
        let ctx = &self.dirs[dir];
        let rule = self.c.rule_for(ctx, name);
        let place = ctx.place;

        let Some(now) = win::stat(&t.path) else { return no(Why::Changed) };
        if now.is_dir() || now.is_link() || now.size != t.length || now.written != t.written {
            return no(Why::Changed);
        }
        if t.level == Level::Safe {
            let Some(rule) = rule.filter(|r| Some(*r) == t.id.0) else { return no(Why::NotAllowed) };
            if !self.c.old_enough(rule, now.created.max(now.written)) {
                return no(Why::Changed);
            }
            if matches!(rule, Rule::Browser | Rule::AppCache) {
                if let Some(owner) = self.running_owner(dir) {
                    return Err(Why::Open(owner));
                }
            }
        } else {
            if rule.is_some() || place.protected() || now.attr & win::ATTR_SYSTEM != 0 {
                return no(Why::NotAllowed);
            }
            if t.keep.as_ref().is_some_and(|k| !win::exists(k)) {
                return no(Why::LastCopy);
            }
        }
        if self.behind_link(dir) {
            return no(Why::Link);
        }
        Ok(())
    }

    /// True bila salah satu folder induk kini berupa junction atau symlink.
    pub fn behind_link(&mut self, dir: &str) -> bool {
        if dir.len() <= 3 {
            return false;
        }
        if let Some(&known) = self.links.get(dir) {
            return known;
        }
        let here = win::stat(dir).is_none_or(|e| e.is_link());
        let link = here || dir.rsplit_once('\\').is_some_and(|(up, _)| self.behind_link(up));
        self.links.insert(dir.to_string(), link);
        link
    }

    /// Hapus permanen. Hanya untuk file berstatus Aman.
    pub fn delete(&mut self, items: &[Target], p: &Progress) -> Report {
        let mut r = Report::default();
        let mut emptied: HashSet<String> = HashSet::new();
        for t in items {
            if p.cancel.load(Relaxed) {
                break;
            }
            let ok = if t.level == Level::Safe { self.check(t) } else { Err(Why::NotAllowed) };
            let ok = ok.and_then(|_| {
                win::delete_exclusive(&t.path).map_err(refused)
            });
            match ok {
                Err(why) => r.skip(why, 1),
                Ok(()) => {
                    self.record(&mut r, t, "hapus permanen");
                    if t.id.0.is_some_and(Rule::is_temp) {
                        emptied.extend(t.path.rsplit_once('\\').map(|x| x.0.to_string()));
                    }
                }
            }
            p.done.fetch_add(1, Relaxed);
        }
        for dir in emptied {
            self.remove_empty_upward(dir);
        }
        r
    }

    /// Hapus subfolder Temp yang sudah kosong. Folder Temp itu sendiri tidak pernah dihapus.
    fn remove_empty_upward(&self, mut dir: String) {
        while let Some((up, _)) = dir.rsplit_once('\\') {
            let parent_is_temp = self.c.resolve(up).rule.is_some_and(Rule::is_temp);
            if !parent_is_temp || !win::remove_empty_dir(&dir) {
                return;
            }
            dir = up.to_string();
        }
    }

    /// Pindahkan ke Recycle Bin.
    pub fn recycle(&mut self, items: &[Target], p: &Progress) -> Report {
        let _com = win::Com::new();
        let mut r = Report::default();
        let mut room: HashMap<String, u64> = HashMap::new();
        let mut batch: Vec<&Target> = Vec::new();
        for t in items {
            if p.cancel.load(Relaxed) {
                break;
            }
            let mut ok = self.check(t);
            if ok.is_ok() && t.path.encode_utf16().count() >= 259 {
                ok = Err(Why::TooLong);
            }
            if ok.is_ok() && win::in_use(&t.path) {
                ok = Err(Why::InUse);
            }
            if ok.is_ok() {
                // Bila tidak muat, Windows menghapus permanen atau membuang isi lama. Cegah keduanya.
                let root = t.path[..3].to_string();
                let free = room.entry(root.clone()).or_insert_with(|| win::recycle_bin_room(&root));
                if t.length > *free {
                    ok = Err(Why::BinFull);
                } else {
                    *free -= t.length;
                }
            }
            match ok {
                Err(why) => {
                    r.skip(why, 1);
                    p.done.fetch_add(1, Relaxed);
                }
                Ok(()) => batch.push(t),
            }
            if batch.len() >= 20 {
                self.flush(&mut batch, &mut r, p);
            }
        }
        self.flush(&mut batch, &mut r, p);
        r
    }

    fn flush(&mut self, batch: &mut Vec<&Target>, r: &mut Report, p: &Progress) {
        if batch.is_empty() {
            return;
        }
        win::send_to_recycle_bin(&batch.iter().map(|t| t.path.clone()).collect::<Vec<_>>());
        for t in batch.drain(..) {
            if win::exists(&t.path) {
                r.skip(Why::Failed, 1);
            } else {
                self.record(r, t, "Recycle Bin");
            }
            p.done.fetch_add(1, Relaxed);
        }
    }

    /// Pindahkan ke folder `dest` di drive lain. Hanya filenya, tanpa folder pembungkusnya. File aslinya baru
    /// dihapus setelah salinannya selesai ditulis dan isinya dicocokkan.
    pub fn relocate(&mut self, items: &[Target], dest: &str, p: &Progress) -> Report {
        let mut r = Report::default();
        let fresh = !win::exists(dest);
        p.size.store(items.iter().map(|t| t.length).sum(), Relaxed);
        let mut base = 0;
        for t in items {
            if p.cancel.load(Relaxed) {
                break;
            }
            p.show(&t.path);
            match self.relocate_one(t, dest, base, p) {
                // File yang sedang disalin saat dibatalkan tidak perlu dilaporkan sebagai masalah.
                Err(Why::Cancelled) => break,
                Err(why) => r.skip(why, 1),
                Ok(to) => self.record_as(&mut r, t, MOVED, &format!("{} → {to}", t.path)),
            }
            base += t.length;
            p.bytes.store(base, Relaxed);
            p.done.fetch_add(1, Relaxed);
        }
        if fresh && r.gone.is_empty() {
            win::remove_empty_dir(dest);
        }
        r
    }

    fn relocate_one(&mut self, t: &Target, dest: &str, base: u64, p: &Progress) -> Result<String, Why> {
        let (from, name) = t.path.rsplit_once('\\').ok_or(Why::NotAllowed)?;
        let dir = dest.trim_end_matches('\\');
        if t.level == Level::Safe || norm(from) == norm(dir) {
            return Err(Why::NotAllowed);
        }
        self.check(t)?;
        if win::in_use(&t.path) {
            return Err(Why::InUse);
        }
        if !win::exists(dest) {
            std::fs::create_dir_all(win::long(dest)).map_err(|_| Why::NoAccess)?;
        }
        if win::drive_space(dest).1 < t.length + SPARE {
            return Err(Why::NoRoom);
        }
        // Folder tujuan yang ternyata tautan bisa berakhir di drive asalnya sendiri.
        self.links.remove(dir);
        if self.behind_link(dir) {
            return Err(Why::Link);
        }
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
            _ => (name, String::new()),
        };
        let to = (1..).map(|n| if n == 1 { format!(r"{dir}\{name}") } else { format!(r"{dir}\{stem} ({n}){ext}") }).find(|x| !win::exists(x)).unwrap();
        let copied = win::copy_file(&t.path, &to, |n| {
            p.bytes.store(base + n, Relaxed);
            !p.cancel.load(Relaxed)
        });
        if let Err(e) = copied {
            let why = if refused(e) == Why::Failed { Why::CopyFailed } else { refused(e) };
            return Err(if p.cancel.load(Relaxed) { Why::Cancelled } else { why });
        }
        win::settle(&to);
        let same = win::stat(&to).is_some_and(|e| e.size == t.length) && scan::same_content(&t.path, &to, t.length);
        let still = self.check(t);
        let ok = if !same { Err(Why::CopyFailed) } else { still.and_then(|_| win::delete_exclusive(&t.path).map_err(refused)) };
        if ok.is_err() && win::exists(&t.path) {
            // Aslinya masih ada, jadi salinannya tidak perlu disisakan.
            let _ = win::delete_exclusive(&to);
        }
        ok.map(|_| to)
    }

    fn record(&mut self, r: &mut Report, t: &Target, how: &str) {
        self.record_as(r, t, how, &t.path);
    }

    fn record_as(&mut self, r: &mut Report, t: &Target, how: &str, path: &str) {
        r.gone.push(t.id);
        r.bytes += t.size;
        if self.log.is_none() {
            self.log = self.log_path.take().and_then(|p| open_log(&p));
        }
        if let Some(f) = &mut self.log {
            write_log(f, how, t.size, path);
        }
    }
}

/// Arti kode error Windows saat sebuah file ditolak.
pub fn refused(e: u32) -> Why {
    match e {
        ERROR_SHARING_VIOLATION => Why::InUse,
        ERROR_ACCESS_DENIED => Why::NoAccess,
        _ => Why::Failed,
    }
}

fn open_log(path: &str) -> Option<File> {
    if let Some((dir, _)) = path.rsplit_once('\\') {
        let _ = std::fs::create_dir_all(dir);
    }
    File::options().create(true).append(true).open(path).ok()
}

fn write_log(f: &mut File, how: &str, size: u64, path: &str) {
    let [y, mo, d, h, mi, s] = win::local_time(win::now());
    let _ = writeln!(f, "{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}\t{how}\t{size}\t{path}");
}

/// Catat satu penghapusan di riwayat.
pub fn note(log: &str, how: &str, size: u64, path: &str) {
    if let Some(mut f) = open_log(log) {
        write_log(&mut f, how, size, path);
    }
}

pub fn target(r: &ScanResult, f: &FileItem, index: u32) -> Target {
    Target {
        id: (f.rule, index),
        path: r.tree.file_path(f),
        size: f.size,
        length: f.length,
        written: f.written,
        level: f.level,
        keep: f.dup_of.map(|k| r.tree.file_path(&r.large[k as usize])),
    }
}
