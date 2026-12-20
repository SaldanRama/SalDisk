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
    fmt::decimal(format!("{v:.1}"))
}

pub fn disk(model: &str, letters: &str, s: Option<&sys::Smart>) -> Check {
    let title = if letters.is_empty() { model.to_string() } else { format!("{model} ({letters})") };
    let Some(s) = s else {
        let verdict = t!("Disk ini tidak membagikan catatan kesehatannya. Wajar untuk disk SATA, hard disk, dan USB.", "This disk does not share its health record. That is normal for SATA disks, hard disks and USB drives.").into();
        return Check { part: Part::Disk, state: State::Unknown, title, value: t!("Tidak tersedia", "Not available").into(), verdict, facts: vec![], fraction: None };
    };
    let left = 100u8.saturating_sub(s.worn);
    let low_spare = s.spare < s.spare_min;
    // Bit 1 adalah suhu, yang dinilai terpisah di bawah.
    let failing = s.warning & !0b10 != 0 || low_spare;
    let (state, verdict) = if failing {
        (State::Bad, t!("SSD melaporkan kerusakan. Cadangkan data penting sekarang dan siapkan penggantinya.", "The SSD reports a fault. Back up important data now and prepare a replacement."))
    } else if s.worn >= 90 {
        (State::Bad, t!("Umur tulis SSD hampir habis. Cadangkan data penting dan rencanakan penggantian.", "The SSD has almost used up its write life. Back up important data and plan a replacement."))
    } else if s.errors > 0 {
        (State::Watch, t!("Pernah ada data yang gagal dibaca. Pastikan Anda punya cadangan.", "Some data could not be read in the past. Make sure you have a backup."))
    } else if s.celsius >= 70 {
        (State::Watch, t!("SSD terlalu panas dan bisa melambat. Periksa aliran udara komputer.", "The SSD is too hot and may slow down. Check the airflow of your computer."))
    } else if s.worn >= 70 {
        (State::Watch, t!("SSD sudah banyak dipakai. Masih aman, tetapi pastikan Anda punya cadangan.", "The SSD has seen a lot of use. Still fine, but make sure you have a backup."))
    } else {
        (State::Good, t!("SSD dalam kondisi baik.", "The SSD is in good condition."))
    };
    let facts = vec![
        (t!("Suhu", "Temperature"), format!("{} °C", s.celsius)),
        (t!("Total ditulis", "Total written"), fmt::size(s.written)),
        (t!("Waktu menyala", "Time powered on"), fmt::many(s.hours, "jam", "hour", "hours")),
        (t!("Gagal baca", "Read errors"), if s.errors == 0 { t!("tidak ada", "none").into() } else { fmt::many(s.errors, "kali", "time", "times") }),
    ];
    Check { part: Part::Disk, state, title, value: f!("Sisa umur {left}%", "{left}% life left"), verdict: verdict.into(), facts, fraction: Some(left as f32 / 100.0) }
}

pub fn space(label: &str, total: u64, free: u64) -> Check {
    let used = 1.0 - free as f32 / total.max(1) as f32;
    let (state, verdict) = if used > 0.95 {
        (State::Bad, t!("Hampir penuh. Windows dan program bisa melambat atau gagal menyimpan. Bersihkan sekarang.", "Almost full. Windows and programs may slow down or fail to save. Clean up now."))
    } else if used > 0.88 {
        (State::Watch, t!("Mulai penuh. SSD bekerja lebih baik bila ada ruang kosong sekitar 10 sampai 15%.", "Filling up. SSDs work best with about 10 to 15% free space."))
    } else {
        (State::Good, t!("Ruang kosong cukup.", "Enough free space."))
    };
    let facts = vec![(t!("Ukuran drive", "Drive size"), fmt::size(total))];
    Check { part: Part::Space, state, title: label.into(), value: f!("{} kosong", "{} free", fmt::size(free)), verdict: verdict.into(), facts, fraction: Some(used) }
}

pub fn battery(b: &sys::Battery) -> Check {
    let mut facts = vec![(t!("Isi sekarang", "Charge now"), format!("{}%{}", b.percent, if b.plugged { t!(", tersambung listrik", ", plugged in") } else { "" }))];
    if b.cycles > 0 {
        facts.push((t!("Siklus isi ulang", "Charge cycles"), fmt::count(b.cycles as u64)));
    }
    if b.designed == 0 || b.full == 0 {
        let verdict = t!("Baterai tidak melaporkan kapasitasnya, jadi keausannya tidak bisa dinilai.", "The battery does not report its capacity, so its wear cannot be judged.").into();
        return Check { part: Part::Battery, state: State::Unknown, title: t!("Baterai", "Battery").into(), value: format!("{}%", b.percent), verdict, facts, fraction: None };
    }
    let health = (b.full as f32 / b.designed as f32).min(1.0);
    let (state, verdict) = if health < 0.5 {
        (State::Bad, t!("Daya simpannya tinggal kurang dari separuh. Pertimbangkan mengganti baterai.", "It holds less than half of its original charge. Consider replacing the battery."))
    } else if health < 0.7 {
        (State::Watch, t!("Baterai sudah aus, jadi lebih cepat habis daripada saat baru.", "The battery is worn, so it runs out faster than when it was new."))
    } else {
        (State::Good, t!("Baterai masih menyimpan daya dengan baik.", "The battery still holds its charge well."))
    };
    if b.designed > 1000 {
        facts.push((t!("Kapasitas", "Capacity"), f!("{} dari {} Wh", "{} of {} Wh", decimal(b.full as f64 / 1000.0), decimal(b.designed as f64 / 1000.0))));
    }
    let value = f!("{}% dari saat baru", "{}% of new", (health * 100.0).round());
    Check { part: Part::Battery, state, title: t!("Baterai", "Battery").into(), value, verdict: verdict.into(), facts, fraction: Some(health) }
}

pub fn memory(used: u64, total: u64) -> Check {
    let f = used as f32 / total.max(1) as f32;
    let (state, verdict) = if f > 0.92 {
        (State::Bad, t!("Hampir habis. Komputer melambat karena memakai disk sebagai pengganti RAM. Tutup program yang berat.", "Almost used up. The computer slows down because it uses the disk in place of RAM. Close heavy programs."))
    } else if f > 0.75 {
        (State::Watch, t!("Cukup padat. Lihat Monitor beban untuk tahu program mana yang paling banyak memakai RAM.", "Quite busy. Open Load monitor to see which program uses the most RAM."))
    } else {
        (State::Good, t!("RAM masih lega.", "Plenty of RAM available."))
    };
    let facts = vec![(t!("Terpakai", "In use"), f!("{} dari {}", "{} of {}", fmt::size(used), fmt::size(total)))];
    Check { part: Part::Memory, state, title: "RAM".into(), value: f!("{}% terpakai", "{}% used", (f * 100.0).round()), verdict: verdict.into(), facts, fraction: Some(f) }
}

pub fn heat(name: &str, celsius: u32) -> Check {
    let (state, verdict) = match celsius {
        90.. => (State::Bad, t!("Terlalu panas. Bersihkan kipas dan jangan menutup lubang udara.", "Too hot. Clean the fan and keep the air vents clear.")),
        80.. => (State::Watch, t!("Panas, tetapi wajar bila sedang bermain game atau merender.", "Hot, but normal while gaming or rendering.")),
        _ => (State::Good, t!("Suhu normal.", "Normal temperature.")),
    };
    Check { part: Part::Heat, state, title: name.into(), value: format!("{celsius} °C"), verdict: verdict.into(), facts: vec![], fraction: None }
}

pub fn uptime(days: f64) -> Check {
    let (state, verdict) = if days > 10.0 {
        (State::Watch, t!("Sudah lama tidak dinyalakan ulang. Pilih Restart sesekali; Shut down biasa tidak selalu menyegarkan Windows.", "It has not been restarted in a long time. Choose Restart now and then; a normal shut down does not always refresh Windows."))
    } else {
        (State::Good, t!("Belum lama dinyalakan ulang.", "Restarted recently."))
    };
    let value = if days < 1.0 { fmt::many((days * 24.0).round() as u64, "jam", "hour", "hours") } else { fmt::many(days as u64, "hari", "day", "days") };
    Check { part: Part::Uptime, state, title: t!("Sejak dinyalakan", "Since last start").into(), value, verdict: verdict.into(), facts: vec![], fraction: None }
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
