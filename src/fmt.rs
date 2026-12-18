//! Menulis ukuran, jumlah, dan waktu dalam bahasa Indonesia.

use crate::win;

pub fn size(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut u) = (bytes as f64, 0);
    while v >= 1000.0 && u < units.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    let digits = if u < 2 || v >= 99.95 { 0 } else { 1 };
    format!("{v:.digits$} {}", units[u]).replace('.', ",")
}

pub fn count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

pub fn ago(t: i64) -> String {
    let d = ((win::now() - t).max(0) as f64) / win::DAY as f64;
    if d < 1.0 {
        "hari ini".into()
    } else if d < 31.0 {
        format!("{} hari lalu", d as u32)
    } else if d < 365.0 {
        format!("{} bulan lalu", (d / 30.4) as u32)
    } else {
        format!("{} tahun lalu", (d / 365.0) as u32)
    }
}

pub fn date(t: i64) -> String {
    let months = [
        "Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September", "Oktober", "November", "Desember",
    ];
    let [y, m, d, ..] = win::local_time(t);
    format!("{d} {} {y}", months.get((m as usize).wrapping_sub(1)).unwrap_or(&"?"))
}

#[test]
fn penulisan_angka() {
    assert_eq!(size(0), "0 B");
    assert_eq!(size(1 << 30), "1,0 GB");
    assert_eq!(size(1023 << 20), "1,0 GB");
    assert_eq!(size(475 << 30), "475 GB");
    assert_eq!(count(2653280), "2.653.280");
    assert_eq!(count(100), "100");
}
