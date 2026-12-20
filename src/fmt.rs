//! Menulis ukuran, jumlah, dan waktu menurut bahasa yang dipilih.

use crate::lang::en;
use crate::win;

/// Angka desimal: koma dalam bahasa Indonesia, titik dalam bahasa Inggris.
pub fn decimal(s: String) -> String {
    if en() { s } else { s.replace('.', ",") }
}

pub fn size(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut u) = (bytes as f64, 0);
    while v >= 1000.0 && u < units.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    let digits = if u < 2 || v >= 99.95 { 0 } else { 1 };
    decimal(format!("{v:.digits$} {}", units[u]))
}

/// Selisih ukuran dengan tandanya.
pub fn change(bytes: i64) -> String {
    let sign = if bytes > 0 { "+" } else if bytes < 0 { "−" } else { "" };
    format!("{sign}{}", size(bytes.unsigned_abs()))
}

pub fn count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(if en() { ',' } else { '.' });
        }
        out.push(c);
    }
    out
}

/// Jumlah dengan satuannya. Bahasa Inggris membedakan satu dan banyak.
pub fn many(n: u64, id: &str, one: &str, more: &str) -> String {
    format!("{} {}", count(n), if !en() { id } else if n == 1 { one } else { more })
}

pub fn files(n: u64) -> String {
    many(n, "file", "file", "files")
}

pub fn processes(n: u64) -> String {
    many(n, "proses", "process", "processes")
}

pub fn ago(t: i64) -> String {
    let d = ((win::now() - t).max(0) as f64) / win::DAY as f64;
    let tell = |n: f64, id: &str, one: &str, more: &str| many(n as u64, id, one, more);
    if d < 1.0 {
        t!("hari ini", "today").into()
    } else if d < 31.0 {
        tell(d, "hari lalu", "day ago", "days ago")
    } else if d < 365.0 {
        tell(d / 30.4, "bulan lalu", "month ago", "months ago")
    } else {
        tell(d / 365.0, "tahun lalu", "year ago", "years ago")
    }
}

fn month(m: u16) -> &'static str {
    let id = [
        "Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September", "Oktober", "November", "Desember",
    ];
    let en = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
    ];
    t!(id, en).get((m as usize).wrapping_sub(1)).copied().unwrap_or("?")
}

pub fn date(t: i64) -> String {
    let [y, m, d, ..] = win::local_time(t);
    format!("{d} {} {y}", month(m))
}

/// Tanggal pendek dengan jamnya, untuk membedakan beberapa pindaian pada hari yang sama.
pub fn moment(t: i64) -> String {
    let [_, m, d, h, min, _] = win::local_time(t);
    let short: String = month(m).chars().take(3).collect();
    if en() { format!("{short} {d}, {h}:{min:02}") } else { format!("{d} {short} {h:02}.{min:02}") }
}

#[test]
fn penulisan_angka() {
    assert_eq!(size(0), "0 B");
    assert_eq!(size(1 << 30), "1,0 GB");
    assert_eq!(size(1023 << 20), "1,0 GB");
    assert_eq!(size(475 << 30), "475 GB");
    assert_eq!(count(2653280), "2.653.280");
    assert_eq!(count(100), "100");
    assert_eq!(change(-(3 << 30)), "−3,0 GB");
    crate::lang::set(crate::lang::Lang::En);
    assert_eq!((size(1 << 30), count(2653280)), ("1.0 GB".into(), "2,653,280".into()));
    assert_eq!((files(1), files(1200)), ("1 file".into(), "1,200 files".into()));
    crate::lang::set(crate::lang::Lang::Id);
}
