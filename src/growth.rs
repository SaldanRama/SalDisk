//! Apa yang bertambah sejak pindaian sebelumnya. Setiap pindaian menyimpan ukuran foldernya (bukan isi filenya)
//! di folder SalDisk, lalu pindaian berikutnya dibandingkan dengannya.

use crate::rules::Place;
use crate::scan::{ScanResult, Tree, NONE};
use crate::win;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};

/// Folder yang lebih kecil dari ini tidak disimpan.
const KEEP_FROM: u64 = 20 << 20;
/// Perubahan yang lebih kecil dari ini tidak dilaporkan.
pub const STEP: i64 = 50 << 20;
/// Jumlah pindaian yang disimpan.
const KEEP: usize = 14;

/// Kepala catatan sebuah pindaian.
#[derive(Clone, PartialEq, Debug)]
pub struct Mark {
    pub at: i64,
    pub admin: bool,
    /// (akar drive, ruang terpakai menurut Windows, ukuran yang terbaca saat memindai).
    pub drives: Vec<(String, u64, u64)>,
}

impl Mark {
    /// Ruang terpakai pada drive yang sama dengan `like`. None bila ada yang dulu tidak ikut dipindai.
    pub fn used(&self, like: &Mark) -> Option<u64> {
        like.drives.iter().map(|d| self.drive(&d.0).map(|x| x.1)).sum()
    }

    fn drive(&self, root: &str) -> Option<&(String, u64, u64)> {
        self.drives.iter().find(|d| d.0.eq_ignore_ascii_case(root))
    }
}

pub struct Change {
    pub path: String,
    /// Folder di pohon pindaian sekarang. None bila foldernya sudah tidak ada.
    pub dir: Option<u32>,
    /// None bila dulu belum ada atau lebih kecil dari 20 MB.
    pub before: Option<u64>,
    pub now: u64,
    pub delta: i64,
    /// Sebagian perubahannya dilaporkan terpisah lewat subfoldernya.
    pub rest: bool,
    /// (path, ukuran) file besar yang baru sejak pindaian itu, terbesar dulu.
    pub files: Vec<(String, u64)>,
}

#[derive(Default)]
pub struct Growth {
    /// Terurut dari perubahan terbesar; yang bertambah lebih dulu.
    pub changes: Vec<Change>,
    pub grew: i64,
    pub shrank: i64,
    /// Perubahan ruang terpakai menurut Windows.
    pub net: i64,
    /// Bagian dari `net` yang tidak terlihat oleh pindaian, misalnya titik pemulihan.
    pub unseen: i64,
    /// Salah satunya dipindai sebagai administrator dan yang lain tidak.
    pub uneven: bool,
}

/// Catatan yang tersimpan dan perbandingan yang sedang ditampilkan.
#[derive(Default)]
pub struct State {
    dir: String,
    /// Terurut dari yang tertua. Setelah memindai, yang terakhir adalah pindaian yang sekarang.
    pub marks: Vec<Mark>,
    /// Pindaian yang dijadikan pembanding.
    pub base: Option<usize>,
    pub growth: Option<Growth>,
    pub selected: usize,
    bytes: u64,
}

fn folder(dir: &str) -> String {
    format!(r"{dir}\pindaian")
}

fn file(dir: &str, at: i64) -> String {
    format!(r"{}\{at}.txt", folder(dir))
}

impl State {
    pub fn load(dir: &str) -> State {
        let mut s = State { dir: dir.to_string(), ..Default::default() };
        let mut times = vec![];
        let _ = win::read_dir(&folder(dir), |e| {
            if let Some(t) = e.name.as_deref().and_then(|n| n.strip_suffix(".txt")).and_then(|n| n.parse::<i64>().ok()) {
                times.push(t);
                s.bytes += e.size;
            }
            true
        });
        times.sort_unstable();
        s.marks = times.into_iter().filter_map(|t| read(dir, t, false).map(|x| x.0)).collect();
        s
    }

    /// (jumlah catatan, ukurannya di disk).
    pub fn stored(&self) -> (usize, u64) {
        (self.marks.len(), self.bytes)
    }

    /// Simpan pindaian yang baru selesai, lalu bandingkan dengan yang terdahulu. `used`: (akar, ruang terpakai).
    pub fn record(&mut self, r: &ScanResult, used: &[(String, u64)], admin: bool) {
        let drives = r.tree.roots.iter().zip(&r.roots).map(|(&id, root)| {
            let seen = r.tree.dirs[id as usize].size;
            (root.clone(), used.iter().find(|u| u.0 == *root).map_or(seen, |u| u.1), seen)
        });
        let newest = self.marks.last().map_or(0, |m| m.at);
        let mark = Mark { at: win::now().max(newest + 1), admin, drives: drives.collect() };
        // Bila disk penuh atau folder tidak bisa ditulis, perbandingan dengan catatan lama tetap jalan.
        let _ = write(&self.dir, &mark, &r.tree);
        self.marks.push(mark);
        while self.marks.len() > KEEP {
            let i = crowded(&self.marks.iter().map(|m| m.at).collect::<Vec<_>>());
            let _ = std::fs::remove_file(file(&self.dir, self.marks.remove(i).at));
        }
        self.bytes = self.marks.iter().filter_map(|m| win::stat(&file(&self.dir, m.at))).map(|e| e.size).sum();
        self.base = None;
        self.compare(Some(r));
    }

    /// Pindaian yang bisa dijadikan pembanding untuk pindaian terbaru.
    pub fn comparable(&self) -> Vec<usize> {
        let Some((now, old)) = self.marks.split_last() else { return vec![] };
        (0..old.len()).filter(|&i| old[i].used(now).is_some()).collect()
    }

    pub fn choose(&mut self, i: usize, r: Option<&ScanResult>) {
        self.base = Some(i);
        self.compare(r);
    }

    /// Hitung ulang perbandingan. Tanpa pilihan, dipakai pindaian terakhir yang umurnya sekitar sehari atau lebih.
    pub fn compare(&mut self, r: Option<&ScanResult>) {
        self.growth = None;
        self.selected = 0;
        let options = self.comparable();
        let (Some(r), Some(now)) = (r, self.marks.last()) else { return };
        let aged = options.iter().rev().find(|&&i| now.at - self.marks[i].at > win::DAY / 24 * 20);
        let pick = self.base.filter(|b| options.contains(b)).or(aged.copied()).or(options.last().copied());
        self.base = pick;
        let Some((old, sizes)) = pick.and_then(|i| read(&self.dir, self.marks[i].at, true)) else { return };
        self.growth = Some(compare(&old, &sizes, now, r));
    }
}

pub fn clear(dir: &str) {
    for m in State::load(dir).marks {
        let _ = std::fs::remove_file(file(dir, m.at));
    }
    win::remove_empty_dir(&folder(dir));
}

/// Catatan yang paling berdekatan waktunya dengan tetangganya. Yang tertua dan dua yang terbaru selalu disimpan.
fn crowded(times: &[i64]) -> usize {
    (1..times.len() - 2).min_by_key(|&i| times[i + 1] - times[i - 1]).unwrap_or(0)
}

fn write(dir: &str, m: &Mark, tree: &Tree) -> std::io::Result<()> {
    std::fs::create_dir_all(folder(dir))?;
    let path = file(dir, m.at);
    let save = || -> std::io::Result<()> {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
        writeln!(f, "SalDisk\t1\nadmin\t{}", if m.admin { "ya" } else { "tidak" })?;
        for (root, used, seen) in &m.drives {
            writeln!(f, "drive\t{root}\t{used}\t{seen}")?;
        }
        writeln!(f, "folder")?;
        for (i, d) in tree.dirs.iter().enumerate().filter(|(_, d)| d.size >= KEEP_FROM && d.parent != NONE) {
            let path = tree.path(i as u32);
            if !path.contains(['\n', '\t']) {
                writeln!(f, "{}\t{path}", d.size)?;
            }
        }
        f.flush()
    };
    // Catatan yang terpotong akan tampak seperti folder yang hilang.
    save().inspect_err(|_| drop(std::fs::remove_file(&path)))
}

/// Kepala catatan, dan ukuran foldernya (path huruf kecil) bila diminta.
fn read(dir: &str, at: i64, sizes: bool) -> Option<(Mark, HashMap<String, (String, u64)>)> {
    let mut lines = BufReader::new(std::fs::File::open(file(dir, at)).ok()?).lines().map_while(Result::ok);
    if lines.next()? != "SalDisk\t1" {
        return None;
    }
    let mut m = Mark { at, admin: false, drives: vec![] };
    for l in lines.by_ref() {
        let p: Vec<&str> = l.split('\t').collect();
        match p[..] {
            ["admin", v] => m.admin = v == "ya",
            ["drive", root, used, seen] => m.drives.push((root.to_string(), used.parse().ok()?, seen.parse().ok()?)),
            ["folder"] => break,
            _ => {}
        }
    }
    let mut out = HashMap::new();
    if sizes {
        for l in lines {
            if let Some((size, path)) = l.split_once('\t').and_then(|(s, p)| Some((s.parse().ok()?, p))) {
                out.insert(path.to_lowercase(), (path.to_string(), size));
            }
        }
    }
    Some((m, out))
}

struct Walk<'a> {
    tree: &'a Tree,
    /// Subfolder lama menurut induknya: (path, ukuran).
    inside: HashMap<String, Vec<&'a (String, u64)>>,
    out: Vec<Change>,
}

pub fn compare(old: &Mark, sizes: &HashMap<String, (String, u64)>, now: &Mark, r: &ScanResult) -> Growth {
    let mut w = Walk { tree: &r.tree, inside: HashMap::new(), out: vec![] };
    for (lower, item) in sizes {
        if let Some((up, _)) = lower.rsplit_once('\\') {
            w.inside.entry(up.to_string()).or_default().push(item);
        }
    }
    let mut g = Growth { uneven: old.admin != now.admin, ..Default::default() };
    for (&id, (root, used, seen)) in r.tree.roots.iter().zip(&now.drives) {
        let Some(before) = old.drive(root) else { continue };
        w.visit(root.trim_end_matches('\\').to_string(), Some(id), Some(before.2), *seen);
        let net = *used as i64 - before.1 as i64;
        g.net += net;
        g.unseen += net - (*seen as i64 - before.2 as i64);
    }
    g.changes = w.out;
    g.changes.sort_by_key(|c| (c.delta < 0, -c.delta.abs()));
    g.grew = g.changes.iter().map(|c| c.delta.max(0)).sum();
    g.shrank = g.changes.iter().map(|c| c.delta.min(0)).sum();

    // File besar yang baru, ditaruh pada perubahan terdekat di atasnya.
    let at: HashMap<u32, usize> = g.changes.iter().enumerate().filter(|c| c.1.delta > 0).filter_map(|(i, c)| Some((c.dir?, i))).collect();
    let mut fresh: Vec<_> = r.large.iter().filter(|f| f.born > old.at).collect();
    fresh.sort_by_key(|f| std::cmp::Reverse(f.size));
    for f in fresh {
        let mut dir = f.dir;
        while dir != NONE {
            if let Some(&i) = at.get(&dir) {
                if g.changes[i].files.len() < 8 {
                    g.changes[i].files.push((r.tree.file_path(f), f.size));
                }
                break;
            }
            dir = r.tree.dirs[dir as usize].parent;
        }
    }
    g
}

impl Walk<'_> {
    /// Turun ke folder yang paling menjelaskan perubahannya. Mengembalikan perubahan yang sudah dilaporkan.
    fn visit(&mut self, path: String, id: Option<u32>, before: Option<u64>, now: u64) -> i64 {
        let delta = now as i64 - before.unwrap_or(0) as i64;
        let lower = path.to_lowercase();
        let mut told = 0;
        if self.deeper(&path, id) {
            let mut kids: Vec<(String, Option<u32>, Option<u64>, u64)> = vec![];
            let mut old: HashMap<String, (String, u64)> =
                self.inside.get(&lower).into_iter().flatten().map(|x| (x.0.to_lowercase(), (x.0.clone(), x.1))).collect();
            for i in id.into_iter().flat_map(|id| self.tree.child_ids(id)) {
                let d = &self.tree.dirs[i as usize];
                let path = format!(r"{path}\{}", d.name);
                let before = old.remove(&path.to_lowercase()).map(|x| x.1);
                kids.push((path, Some(i), before, d.size));
            }
            kids.extend(old.into_values().map(|(path, size)| (path, None, Some(size), 0)));
            for (path, id, before, now) in kids {
                // Tanpa catatan lama, ukuran dulu hanya diketahui di bawah 20 MB.
                if (now as i64 - before.unwrap_or(0) as i64).abs() >= STEP {
                    told += self.visit(path, id, before, now);
                }
            }
        }
        let rest = delta - told;
        if rest.abs() < STEP {
            return told;
        }
        let path = if path.len() == 2 { path + "\\" } else { path };
        self.out.push(Change { path, dir: id, before, now, delta: rest, rest: told != 0, files: vec![] });
        told + rest
    }

    /// Folder yang dikenal sebagai satu kesatuan tidak diuraikan lagi.
    fn deeper(&self, path: &str, id: Option<u32>) -> bool {
        let depth = path.split('\\').count();
        let Some(d) = id.map(|i| &self.tree.dirs[i as usize]) else { return false };
        let limit = match d.place {
            _ if d.rule.is_some() => 0,
            Place::System | Place::Installer | Place::OldWindows | Place::Recycle => 2,
            Place::Git | Place::NodeModules | Place::DevPackages | Place::AiModels | Place::Emulator => 0,
            Place::Program | Place::PortableProgram => 3,
            _ => 7,
        };
        d.parent == NONE || depth <= limit
    }
}

#[test]
fn catatan_yang_rapat_dibuang_lebih_dulu() {
    assert_eq!(crowded(&[0, 100, 200, 210, 220, 300, 400]), 3);
    assert_eq!(crowded(&[0, 1, 500, 900, 1000]), 1);
}
