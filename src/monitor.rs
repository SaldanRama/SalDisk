//! Beban komputer saat ini, dikelompokkan per aplikasi. Tiga puluh proses browser tampil sebagai satu baris.

use crate::sys;
use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone)]
pub struct AppLoad {
    pub key: String,
    pub title: String,
    pub path: String,
    /// (nomor, waktu mulai) tiap proses.
    pub pids: Vec<(u32, i64)>,
    pub ram: u64,
    /// Persen dari seluruh CPU.
    pub cpu: f32,
    /// Byte per detik yang dibaca dan ditulis.
    pub io: u64,
    pub windowed: bool,
    /// Bagian dari Windows, layanan, atau aplikasi ini sendiri: tidak bisa ditutup dari sini.
    pub system: bool,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub apps: Vec<AppLoad>,
    pub processes: usize,
    pub cpu: f32,
    pub ram: u64,
    pub ram_total: u64,
    pub io: u64,
}

#[derive(Default)]
pub struct Sampler {
    /// Per proses: waktu CPU dan total baca/tulis pada pengukuran sebelumnya.
    before: HashMap<(u32, i64), (i64, u64)>,
    paths: HashMap<(u32, i64), Option<String>>,
    titles: HashMap<String, String>,
    total: (i64, i64),
    at: Option<Instant>,
}

impl Sampler {
    /// Pengukuran pertama belum punya pembanding, jadi CPU dan baca/tulisnya nol.
    pub fn sample(&mut self) -> Snapshot {
        let list = sys::processes();
        let now = Instant::now();
        let secs = self.at.replace(now).map_or(0.0, |t| (now - t).as_secs_f64());
        let total = sys::cpu_times();
        let all = (total.1 - self.total.1).max(1) as f64;
        let first = secs == 0.0;
        let cpu = if first { 0.0 } else { 100.0 * (total.0 - self.total.0) as f64 / all };
        self.total = total;

        let windows = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase() + "\\";
        let windowed = sys::windowed();
        let mine = std::process::id();
        let mut groups: HashMap<String, AppLoad> = HashMap::new();
        let mut before = HashMap::with_capacity(list.len());
        let processes = list.len();
        // Nomor 0 adalah penanda CPU menganggur, bukan program.
        for p in list.into_iter().filter(|p| p.pid != 0) {
            let id = (p.pid, p.born);
            let path = self.paths.entry(id).or_insert_with(|| sys::process_path(p.pid)).clone();
            let old = self.before.get(&id).copied().unwrap_or((p.cpu, p.io));
            before.insert(id, (p.cpu, p.io));

            // Dua program bisa memakai nama file yang sama, misalnya Update.exe, jadi lokasinya ikut dibedakan.
            let low = path.as_deref().unwrap_or_default().to_lowercase();
            let of_windows = low.is_empty() || low.starts_with(&windows);
            let key = if of_windows { p.name.to_lowercase() } else { low };
            let g = groups.entry(key.clone()).or_insert_with(|| AppLoad {
                title: p.name.clone(),
                key,
                path: String::new(),
                pids: vec![],
                ram: 0,
                cpu: 0.0,
                io: 0,
                windowed: false,
                system: false,
            });
            g.pids.push(id);
            g.ram += p.ram;
            if !first {
                g.cpu += (100.0 * (p.cpu - old.0).max(0) as f64 / all) as f32;
                g.io += (p.io.saturating_sub(old.1) as f64 / secs) as u64;
            }
            g.windowed |= windowed.contains(&p.pid);
            g.system |= p.session == 0 || p.pid == mine || of_windows;
            if let (true, Some(path)) = (g.path.is_empty(), path) {
                g.path = path;
            }
        }
        self.paths.retain(|id, _| before.contains_key(id));
        self.before = before;

        let mut apps: Vec<AppLoad> = groups.into_values().collect();
        for a in &mut apps {
            a.title = self.titles.entry(a.key.clone()).or_insert_with(|| title(&a.title, &a.path)).clone();
        }
        let io = apps.iter().map(|a| a.io).sum();
        let (ram, ram_total) = sys::memory();
        Snapshot { apps, processes, cpu: cpu as f32, ram, ram_total, io }
    }
}

fn title(name: &str, path: &str) -> String {
    let stem = name.strip_suffix(".exe").unwrap_or(name);
    match stem.to_lowercase().as_str() {
        "svchost" => return t!("Layanan Windows", "Windows services").into(),
        "system" => return t!("Inti Windows", "Windows kernel").into(),
        "memory compression" => return t!("Kompresi memori Windows", "Windows memory compression").into(),
        "dwm" => return t!("Tampilan Windows", "Windows desktop display").into(),
        "msmpeng" => return "Antivirus Microsoft Defender".into(),
        _ => {}
    }
    let shown = sys::file_info(path).map(|i| i.0).unwrap_or_default();
    if shown.is_empty() || shown.len() > 60 {
        stem.to_string()
    } else {
        shown
    }
}
