//! Satu-satunya bagian yang menghapus file. Setiap file diperiksa ulang dari nol tepat sebelum dihapus,
//! sehingga hasil pindai yang sudah basi tidak bisa menyebabkan salah hapus.

use crate::rules::{norm, under, Classifier, Ctx, Level, Rule, BROWSERS};
use crate::scan::{FileItem, ScanResult};
use crate::win;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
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
    pub skipped: BTreeMap<String, u64>,
}

impl Report {
    pub fn skip(&mut self, why: &str, n: u64) {
        *self.skipped.entry(why.to_string()).or_default() += n;
    }
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
}

pub const IN_USE: &str = "sedang dipakai program lain";
pub const NO_ACCESS: &str = "tidak diizinkan Windows (coba mode administrator)";
pub const CHANGED: &str = "berubah sejak dipindai";
pub const NOT_ALLOWED: &str = "berada di lokasi yang dilindungi";
pub const LINK: &str = "berada di balik tautan folder";
pub const BIN_FULL: &str = "tidak muat di Recycle Bin";
pub const TOO_LONG: &str = "path terlalu panjang untuk Recycle Bin";
pub const LAST_COPY: &str = "ternyata salinan terakhir";
pub const FAILED: &str = "ditolak Windows";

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
    fn check(&mut self, t: &Target) -> Result<(), String> {
        let no = |s: &str| Err(s.to_string());
        if t.level == Level::Protected {
            return no(NOT_ALLOWED);
        }
        let Some((dir, name)) = t.path.rsplit_once('\\') else { return no(NOT_ALLOWED) };
        if !self.dirs.contains_key(dir) {
            self.dirs.insert(dir.to_string(), self.c.resolve(dir));
        }
        let ctx = &self.dirs[dir];
        let rule = self.c.rule_for(ctx, name);
        let place = ctx.place;

        let Some(now) = win::stat(&t.path) else { return no(CHANGED) };
        if now.is_dir() || now.is_link() || now.size != t.length || now.written != t.written {
            return no(CHANGED);
        }
        if t.level == Level::Safe {
            let Some(rule) = rule.filter(|r| Some(*r) == t.id.0) else { return no(NOT_ALLOWED) };
            if !self.c.old_enough(rule, now.created.max(now.written)) {
                return no(CHANGED);
            }
            if matches!(rule, Rule::Browser | Rule::AppCache) {
                if let Some(owner) = self.running_owner(dir) {
                    return Err(format!("karena {owner} masih terbuka"));
                }
            }
        } else {
            if rule.is_some() || place.protected() || now.attr & win::ATTR_SYSTEM != 0 {
                return no(NOT_ALLOWED);
            }
            if t.keep.as_ref().is_some_and(|k| !win::exists(k)) {
                return no(LAST_COPY);
            }
        }
        if self.behind_link(dir) {
            return no(LINK);
        }
        Ok(())
    }

    /// True bila salah satu folder induk kini berupa junction atau symlink.
    fn behind_link(&mut self, dir: &str) -> bool {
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
            let ok = if t.level == Level::Safe { self.check(t) } else { Err(NOT_ALLOWED.to_string()) };
            let ok = ok.and_then(|_| {
                win::delete_exclusive(&t.path).map_err(|e| {
                    match e {
                        ERROR_SHARING_VIOLATION => IN_USE,
                        ERROR_ACCESS_DENIED => NO_ACCESS,
                        _ => FAILED,
                    }
                    .to_string()
                })
            });
            match ok {
                Err(why) => r.skip(&why, 1),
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
                ok = Err(TOO_LONG.into());
            }
            if ok.is_ok() && win::in_use(&t.path) {
                ok = Err(IN_USE.into());
            }
            if ok.is_ok() {
                // Bila tidak muat, Windows menghapus permanen atau membuang isi lama. Cegah keduanya.
                let root = t.path[..3].to_string();
                let free = room.entry(root.clone()).or_insert_with(|| win::recycle_bin_room(&root));
                if t.length > *free {
                    ok = Err(BIN_FULL.into());
                } else {
                    *free -= t.length;
                }
            }
            match ok {
                Err(why) => {
                    r.skip(&why, 1);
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
                r.skip(FAILED, 1);
            } else {
                self.record(r, t, "Recycle Bin");
            }
            p.done.fetch_add(1, Relaxed);
        }
    }

    fn record(&mut self, r: &mut Report, t: &Target, how: &str) {
        r.gone.push(t.id);
        r.bytes += t.size;
        if self.log.is_none() {
            self.log = self.log_path.take().and_then(|p| open_log(&p));
        }
        if let Some(f) = &mut self.log {
            write_log(f, how, t.size, &t.path);
        }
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
