//! Pemeriksaan kesehatan: SSD, ruang drive, baterai, RAM, dan suhu. Hanya membaca.

use crate::{fmt, sys};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Good,
    Watch,
    Bad,
    /// Tidak ada data yang bisa dinilai.
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Disk,
    Space,
    Battery,
    Memory,
    Heat,
    Uptime,
}

pub struct Check {
    pub part: Part,
    pub state: State,
    pub title: String,
    pub value: String,
    pub verdict: String,
    pub facts: Vec<(&'static str, String)>,
    /// Isi batang: sama dengan angka di `value`, yaitu sisa umur, daya simpan, atau bagian terpakai.
    pub fraction: Option<f32>,
}

fn decimal(v: f64) -> String {
    format!("{v:.1}").replace('.', ",")
}

pub fn disk(model: &str, letters: &str, s: Option<&sys::Smart>) -> Check {
    let title = if letters.is_empty() { model.to_string() } else { format!("{model} ({letters})") };
    let Some(s) = s else {
        let verdict = "Disk ini tidak membagikan catatan kesehatannya. Wajar untuk disk SATA, hard disk, dan USB.".into();
        return Check { part: Part::Disk, state: State::Unknown, title, value: "Tidak tersedia".into(), verdict, facts: vec![], fraction: None };
    };
    let left = 100u8.saturating_sub(s.worn);
    let low_spare = s.spare < s.spare_min;
    // Bit 1 adalah suhu, yang dinilai terpisah di bawah.
    let failing = s.warning & !0b10 != 0 || low_spare;
    let (state, verdict) = if failing {
        (State::Bad, "SSD melaporkan kerusakan. Cadangkan data penting sekarang dan siapkan penggantinya.")
    } else if s.worn >= 90 {
        (State::Bad, "Umur tulis SSD hampir habis. Cadangkan data penting dan rencanakan penggantian.")
    } else if s.errors > 0 {
        (State::Watch, "Pernah ada data yang gagal dibaca. Pastikan Anda punya cadangan.")
    } else if s.celsius >= 70 {
        (State::Watch, "SSD terlalu panas dan bisa melambat. Periksa aliran udara komputer.")
    } else if s.worn >= 70 {
        (State::Watch, "SSD sudah banyak dipakai. Masih aman, tetapi pastikan Anda punya cadangan.")
    } else {
        (State::Good, "SSD dalam kondisi baik.")
    };
    let facts = vec![
        ("Suhu", format!("{} °C", s.celsius)),
        ("Total ditulis", fmt::size(s.written)),
        ("Waktu menyala", format!("{} jam", fmt::count(s.hours))),
        ("Gagal baca", if s.errors == 0 { "tidak ada".into() } else { format!("{} kali", fmt::count(s.errors)) }),
    ];
    Check { part: Part::Disk, state, title, value: format!("Sisa umur {left}%"), verdict: verdict.into(), facts, fraction: Some(left as f32 / 100.0) }
}

pub fn space(label: &str, total: u64, free: u64) -> Check {
    let used = 1.0 - free as f32 / total.max(1) as f32;
    let (state, verdict) = if used > 0.95 {
        (State::Bad, "Hampir penuh. Windows dan program bisa melambat atau gagal menyimpan. Bersihkan sekarang.")
    } else if used > 0.88 {
        (State::Watch, "Mulai penuh. SSD bekerja lebih baik bila ada ruang kosong sekitar 10 sampai 15%.")
    } else {
        (State::Good, "Ruang kosong cukup.")
    };
    let facts = vec![("Ukuran drive", fmt::size(total))];
    Check { part: Part::Space, state, title: label.into(), value: format!("{} kosong", fmt::size(free)), verdict: verdict.into(), facts, fraction: Some(used) }
}

pub fn battery(b: &sys::Battery) -> Check {
    let mut facts = vec![("Isi sekarang", format!("{}%{}", b.percent, if b.plugged { ", tersambung listrik" } else { "" }))];
    if b.cycles > 0 {
        facts.push(("Siklus isi ulang", fmt::count(b.cycles as u64)));
    }
    if b.designed == 0 || b.full == 0 {
        let verdict = "Baterai tidak melaporkan kapasitasnya, jadi keausannya tidak bisa dinilai.".into();
        return Check { part: Part::Battery, state: State::Unknown, title: "Baterai".into(), value: format!("{}%", b.percent), verdict, facts, fraction: None };
    }
    let health = (b.full as f32 / b.designed as f32).min(1.0);
    let (state, verdict) = if health < 0.5 {
        (State::Bad, "Daya simpannya tinggal kurang dari separuh. Pertimbangkan mengganti baterai.")
    } else if health < 0.7 {
        (State::Watch, "Baterai sudah aus, jadi lebih cepat habis daripada saat baru.")
    } else {
        (State::Good, "Baterai masih menyimpan daya dengan baik.")
    };
    if b.designed > 1000 {
        facts.push(("Kapasitas", format!("{} dari {} Wh", decimal(b.full as f64 / 1000.0), decimal(b.designed as f64 / 1000.0))));
    }
    let value = format!("{}% dari saat baru", (health * 100.0).round());
    Check { part: Part::Battery, state, title: "Baterai".into(), value, verdict: verdict.into(), facts, fraction: Some(health) }
}

pub fn memory(used: u64, total: u64) -> Check {
    let f = used as f32 / total.max(1) as f32;
    let (state, verdict) = if f > 0.92 {
        (State::Bad, "Hampir habis. Komputer melambat karena memakai disk sebagai pengganti RAM. Tutup program yang berat.")
    } else if f > 0.75 {
        (State::Watch, "Cukup padat. Lihat Monitor beban untuk tahu program mana yang paling banyak memakai RAM.")
    } else {
        (State::Good, "RAM masih lega.")
    };
    let facts = vec![("Terpakai", format!("{} dari {}", fmt::size(used), fmt::size(total)))];
    Check { part: Part::Memory, state, title: "RAM".into(), value: format!("{}% terpakai", (f * 100.0).round()), verdict: verdict.into(), facts, fraction: Some(f) }
}

pub fn heat(name: &str, celsius: u32) -> Check {
    let (state, verdict) = match celsius {
        90.. => (State::Bad, "Terlalu panas. Bersihkan kipas dan jangan menutup lubang udara."),
        80.. => (State::Watch, "Panas, tetapi wajar bila sedang bermain game atau merender."),
        _ => (State::Good, "Suhu normal."),
    };
    Check { part: Part::Heat, state, title: name.into(), value: format!("{celsius} °C"), verdict: verdict.into(), facts: vec![], fraction: None }
}

pub fn uptime(days: f64) -> Check {
    let (state, verdict) = if days > 10.0 {
        (State::Watch, "Sudah lama tidak dinyalakan ulang. Pilih Restart sesekali; Shut down biasa tidak selalu menyegarkan Windows.")
    } else {
        (State::Good, "Belum lama dinyalakan ulang.")
    };
    let value = if days < 1.0 { format!("{} jam", (days * 24.0).round()) } else { format!("{} hari", days as u32) };
    Check { part: Part::Uptime, state, title: "Sejak dinyalakan".into(), value, verdict: verdict.into(), facts: vec![], fraction: None }
}

/// Semua pemeriksaan, yang perlu perhatian lebih dulu. `drives`: (path, nama, ukuran, kosong).
pub fn run(drives: &[(String, String, u64, u64)]) -> Vec<Check> {
    let mut out = vec![];
    for d in sys::physical_disks() {
        let letters: Vec<&str> = drives.iter().filter(|x| sys::disk_of(&x.0) == Some(d.number)).map(|x| &x.0[..2]).collect();
        if !d.usb || !letters.is_empty() {
            out.push(disk(&d.model, &letters.join(", "), d.smart.as_ref()));
        }
    }
    out.extend(drives.iter().map(|d| space(&d.1, d.2, d.3)));
    let (used, total) = sys::memory();
    out.push(memory(used, total));
    out.extend(sys::battery().as_ref().map(battery));
    out.extend(sys::nvidia().map(|(n, t)| heat(&n, t)));
    out.push(uptime(sys::uptime_days()));
    out.sort_by_key(|c| match c.state {
        State::Bad => 0,
        State::Watch => 1,
        _ => 2,
    });
    out
}
