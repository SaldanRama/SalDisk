//! Menelusuri seluruh folder secara paralel. Hanya membaca; tidak pernah mengubah apa pun.

use crate::rules::{kind, Classifier, Ctx, Level, Place, Rule};
use crate::win;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const NONE: u32 = u32::MAX;
/// File yang lebih kecil dari ini tidak ditampilkan satu per satu.
pub const LARGE_FROM: u64 = 10 * 1024 * 1024;

const HAS_LIBRARY: u8 = 1;
const HAS_EXE: u8 = 2;
const HAS_UNINSTALLER: u8 = 4;
const CHILD_HAS_LIBRARY: u8 = 8;

pub struct Dir {
    pub name: Box<str>,
    pub parent: u32,
    first: u32,
    count: u32,
    pub size: u64,
    pub files: u32,
    pub place: Place,
    pub rule: Option<Rule>,
    flags: u8,
}

pub struct FileItem {
    pub dir: u32,
    pub name: Box<str>,
    /// Ukuran nyata di disk.
    pub size: u64,
    /// Ukuran isi file.
    pub length: u64,
    /// Terbaru antara dibuat dan diubah.
    pub born: i64,
    pub written: i64,
    /// Seperti `born`, termasuk waktu terakhir dibaca.
    pub touched: i64,
    pub attr: u32,
    pub rule: Option<Rule>,
    pub level: Level,
    pub place: Place,
    /// Indeks file lain yang isinya sama dan disarankan untuk disimpan.
    pub dup_of: Option<u32>,
}

/// Semua folder dalam satu larik. Anak sebuah folder selalu berurutan, jadi cukup dicatat awal dan jumlahnya.
#[derive(Default)]
pub struct Tree {
    pub dirs: Vec<Dir>,
    pub roots: Vec<u32>,
}

impl Tree {
    pub fn path(&self, mut id: u32) -> String {
        let mut parts = Vec::new();
        loop {
            let d = &self.dirs[id as usize];
            parts.push(&*d.name);
            if d.parent == NONE {
                break;
            }
            id = d.parent;
        }
        if parts.len() == 1 {
            return format!("{}\\", parts[0]);
        }
        parts.reverse();
        parts.join("\\")
    }

    pub fn file_path(&self, f: &FileItem) -> String {
        let d = self.path(f.dir);
        if d.ends_with('\\') {
            d + &f.name
        } else {
            d + "\\" + &f.name
        }
    }

    pub fn child_ids(&self, id: u32) -> std::ops::Range<u32> {
        let d = &self.dirs[id as usize];
        d.first..d.first + d.count
    }

    pub fn children(&self, id: u32) -> &[Dir] {
        let r = self.child_ids(id);
        &self.dirs[r.start as usize..r.end as usize]
    }

    /// Kenali folder program yang tidak terdaftar (laragon, xampp, game di D:) dari isinya.
    pub fn in_program_folder(&self, mut id: u32) -> bool {
        loop {
            let d = &self.dirs[id as usize];
            if d.parent == NONE {
                return false;
            }
            let exe_with_parts = HAS_EXE | CHILD_HAS_LIBRARY;
            if d.flags & (HAS_LIBRARY | HAS_UNINSTALLER) != 0 || d.flags & exe_with_parts == exe_with_parts {
                return true;
            }
            id = d.parent;
        }
    }

    fn sum_up(&mut self) {
        // Anak selalu punya indeks lebih besar dari induknya.
        for i in (0..self.dirs.len()).rev() {
            let (p, size, files) = (self.dirs[i].parent, self.dirs[i].size, self.dirs[i].files);
            if p != NONE {
                self.dirs[p as usize].size += size;
                self.dirs[p as usize].files += files;
            }
        }
    }
}

pub struct ScanResult {
    pub tree: Tree,
    pub safe: HashMap<Rule, Vec<FileItem>>,
    pub large: Vec<FileItem>,
    pub files: u64,
    pub denied: u64,
    pub elapsed: Duration,
    pub roots: Vec<String>,
}

/// Kemajuan yang boleh dibaca dari thread tampilan.
#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub cancel: AtomicBool,
    /// Jenis file besar yang sudah ditemukan, satu bit per jenis.
    pub kinds: AtomicU32,
    pub current: Mutex<String>,
}

struct Shared<'a> {
    c: &'a Classifier,
    p: &'a Progress,
    work: Mutex<Vec<(u32, Ctx, String)>>,
    pending: AtomicUsize,
    dirs: Mutex<Vec<Dir>>,
    denied: AtomicU64,
}

/// None bila dibatalkan.
pub fn run(c: &Classifier, folders: &[String], p: &Progress) -> Option<ScanResult> {
    scan(c, folders, p, true)
}

/// Tanpa mencari duplikat, jadi isi file tidak dibaca sama sekali. Untuk pembersihan terjadwal.
pub fn run_quick(c: &Classifier, folders: &[String], p: &Progress) -> Option<ScanResult> {
    scan(c, folders, p, false)
}

fn scan(c: &Classifier, folders: &[String], p: &Progress, duplicates: bool) -> Option<ScanResult> {
    let start = Instant::now();
    let s = Shared { c, p, work: Mutex::new(Vec::new()), pending: AtomicUsize::new(0), dirs: Mutex::new(Vec::new()), denied: AtomicU64::new(0) };
    let mut tree = Tree::default();
    for f in folders {
        let ctx = c.resolve(f);
        let mut dirs = s.dirs.lock().unwrap();
        let id = dirs.len() as u32;
        let name = f.trim_end_matches('\\');
        dirs.push(new_dir(name, NONE, &ctx));
        tree.roots.push(id);
        s.pending.fetch_add(1, SeqCst);
        let path = if name.len() == 2 { format!("{name}\\") } else { name.to_string() };
        s.work.lock().unwrap().push((id, ctx, path));
    }

    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 12);
    let found: Vec<Vec<FileItem>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads).map(|_| scope.spawn(|| worker(&s))).collect();
        handles.into_iter().map(|h| h.join().expect("thread pemindai berhenti")).collect()
    });
    if p.cancel.load(Relaxed) {
        return None;
    }

    tree.dirs = s.dirs.into_inner().unwrap();
    tree.dirs.shrink_to_fit();
    for i in 0..tree.dirs.len() {
        let (flags, parent) = (tree.dirs[i].flags, tree.dirs[i].parent);
        if flags & HAS_LIBRARY != 0 && parent != NONE {
            tree.dirs[parent as usize].flags |= CHILD_HAS_LIBRARY;
        }
    }
    tree.sum_up();

    let mut safe: HashMap<Rule, Vec<FileItem>> = HashMap::new();
    let mut large = Vec::new();
    for mut f in found.into_iter().flatten() {
        c.judge(&mut f, &tree);
        if let (Level::Safe, Some(rule)) = (f.level, f.rule) {
            safe.entry(rule).or_default().push(f);
        } else if f.size >= LARGE_FROM {
            large.push(f);
        }
    }
    for v in safe.values_mut() {
        v.shrink_to_fit();
    }
    large.shrink_to_fit();
    if duplicates {
        set_current(p, t!("Membandingkan file yang ukurannya sama", "Comparing files of the same size"));
        mark_duplicates(&mut large, &tree, c, p);
    }
    if p.cancel.load(Relaxed) {
        return None;
    }
    Some(ScanResult {
        tree,
        safe,
        large,
        files: p.files.load(Relaxed),
        denied: s.denied.load(Relaxed),
        elapsed: start.elapsed(),
        roots: folders.to_vec(),
    })
}

fn new_dir(name: &str, parent: u32, ctx: &Ctx) -> Dir {
    Dir { name: name.into(), parent, first: 0, count: 0, size: 0, files: 0, place: ctx.place, rule: ctx.rule, flags: 0 }
}

fn set_current(p: &Progress, text: &str) {
    // Hanya untuk tampilan: lewati saja bila sedang dipakai thread lain.
    if let Ok(mut c) = p.current.try_lock() {
        c.clear();
        c.push_str(text);
    }
}

fn worker(s: &Shared) -> Vec<FileItem> {
    let mut mine = Vec::new();
    while !s.p.cancel.load(Relaxed) {
        let next = s.work.lock().unwrap().pop();
        match next {
            Some((id, ctx, path)) => {
                visit(s, id, &ctx, &path, &mut mine);
                s.pending.fetch_sub(1, SeqCst);
            }
            None if s.pending.load(SeqCst) == 0 => break,
            None => std::thread::sleep(Duration::from_micros(500)),
        }
    }
    mine
}

fn visit(s: &Shared, id: u32, ctx: &Ctx, path: &str, mine: &mut Vec<FileItem>) {
    set_current(s.p, path);
    let prefix = if path.ends_with('\\') { path.to_string() } else { format!("{path}\\") };
    let (mut total, mut count, mut flags) = (0u64, 0u32, 0u8);
    let mut children: Vec<(String, Ctx)> = Vec::new();

    let read = win::read_dir(path, |e| {
        if e.is_dir() {
            // Junction dan symlink menunjuk ke tempat lain: jangan diikuti.
            // Folder cloud yang belum diunduh: membukanya memicu unduhan.
            if !e.is_link() && e.attr & win::ATTR_RECALL_OPEN == 0 {
                if let Some(name) = e.name {
                    let child = s.c.child(ctx, &name);
                    children.push((name, child));
                }
            }
            return !s.p.cancel.load(Relaxed);
        }
        count += 1;
        // File yang hanya ada di cloud tidak memakan ruang.
        if e.is_link() || e.attr & (win::ATTR_RECALL_DATA | win::ATTR_OFFLINE) != 0 {
            return true;
        }
        let mut size = e.size;
        let Some(name) = e.name else {
            total += size;
            return true;
        };
        if e.attr & (win::ATTR_COMPRESSED | win::ATTR_SPARSE) != 0 && size >= LARGE_FROM {
            size = win::size_on_disk(&format!("{prefix}{name}"), size);
        }
        total += size;
        flags |= program_flags(&name);
        let rule = s.c.rule_for(ctx, &name);
        if size >= LARGE_FROM || rule.is_some() {
            if size >= LARGE_FROM {
                s.p.kinds.fetch_or(kind(&name).bit(), Relaxed);
            }
            let born = e.created.max(e.written);
            mine.push(FileItem {
                dir: id,
                name: name.into(),
                size,
                length: e.size,
                born,
                written: e.written,
                touched: born.max(e.accessed),
                attr: e.attr,
                rule,
                level: Level::Protected,
                place: ctx.place,
                dup_of: None,
            });
        }
        !s.p.cancel.load(Relaxed)
    });
    if read.is_err() {
        s.denied.fetch_add(1, Relaxed);
    }

    let first;
    {
        let mut dirs = s.dirs.lock().unwrap();
        first = dirs.len() as u32;
        let d = &mut dirs[id as usize];
        d.size = total;
        d.files = count;
        d.flags = flags;
        d.first = first;
        d.count = children.len() as u32;
        dirs.extend(children.iter().map(|(name, c)| new_dir(name, id, c)));
    }
    s.p.files.fetch_add(count as u64, Relaxed);
    s.p.bytes.fetch_add(total, Relaxed);
    if !children.is_empty() {
        s.pending.fetch_add(children.len(), SeqCst);
        let tasks = children.into_iter().enumerate().map(|(i, (name, c))| (first + i as u32, c, format!("{prefix}{name}")));
        s.work.lock().unwrap().extend(tasks);
    }
}

fn program_flags(name: &str) -> u8 {
    let b = name.as_bytes();
    if b.len() < 4 {
        return 0;
    }
    let ext = &b[b.len() - 4..];
    if ext.eq_ignore_ascii_case(b".dll") || ext.eq_ignore_ascii_case(b".sys") {
        HAS_LIBRARY
    } else if ext.eq_ignore_ascii_case(b".exe") {
        let uninstaller = b.len() > 5 && b[..5].eq_ignore_ascii_case(b"unins");
        HAS_EXE | if uninstaller { HAS_UNINSTALLER } else { 0 }
    } else {
        0
    }
}

// ---------------------------------------------------------------- duplikat

const SAMPLES: u64 = 64;
const SAMPLE_SIZE: u64 = 64 * 1024;

/// Cari file pribadi besar yang isinya sama.
fn mark_duplicates(files: &mut [FileItem], tree: &Tree, c: &Classifier, p: &Progress) {
    let mut by_size: HashMap<u64, Vec<u32>> = HashMap::new();
    for (i, f) in files.iter().enumerate().filter(|(_, f)| f.level != Level::Protected) {
        by_size.entry(f.length).or_default().push(i as u32);
    }
    for group in by_size.into_values().filter(|g| g.len() > 1) {
        let mut same: HashMap<[u8; 32], Vec<u32>> = HashMap::new();
        for i in group {
            if p.cancel.load(Relaxed) {
                return;
            }
            let f = &files[i as usize];
            if let Some(print) = fingerprint(&tree.file_path(f), f.length) {
                same.entry(print).or_default().push(i);
            }
        }
        for copies in same.into_values().filter(|g| g.len() > 1) {
            // Simpan yang di luar folder unduhan, bernama paling pendek, dan paling tua.
            let keep = *copies
                .iter()
                .min_by_key(|&&i| {
                    let f = &files[i as usize];
                    (c.in_downloads(&tree.path(f.dir)), f.name.chars().count(), f.written)
                })
                .unwrap();
            files[keep as usize].level = Level::Review;
            for i in copies.into_iter().filter(|&i| i != keep) {
                files[i as usize].dup_of = Some(keep);
                files[i as usize].level = Level::Unused;
            }
        }
    }
}

/// True bila isi kedua file sama: seluruhnya untuk file kecil, 64 potongan merata untuk yang besar.
pub fn same_content(a: &str, b: &str, length: u64) -> bool {
    if length > SAMPLES * SAMPLE_SIZE {
        let one = fingerprint(a, length);
        return one.is_some() && one == fingerprint(b, length);
    }
    let all = |p: &str| {
        let mut v = vec![];
        win::open_quietly(p)?.read_to_end(&mut v).ok()?;
        Some(v)
    };
    let one = all(a);
    one.is_some() && one == all(b)
}

/// Sidik dari 64 potongan yang tersebar merata, termasuk awal dan akhir. Cepat walau filenya puluhan GB.
fn fingerprint(path: &str, length: u64) -> Option<[u8; 32]> {
    let mut file = win::open_quietly(path)?;
    let mut sha = Sha256::new();
    let mut buf = Vec::with_capacity(SAMPLE_SIZE as usize);
    let last = length.saturating_sub(SAMPLE_SIZE);
    for i in 0..SAMPLES {
        let at = if i == SAMPLES - 1 { last } else { last / (SAMPLES - 1) * i };
        file.seek(SeekFrom::Start(at)).ok()?;
        buf.clear();
        (&mut file).take(SAMPLE_SIZE).read_to_end(&mut buf).ok()?;
        sha.update(&buf);
    }
    Some(sha.finalize().into())
}
