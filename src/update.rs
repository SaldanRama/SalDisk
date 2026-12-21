//! Pembaruan dari halaman rilis GitHub. Ini satu-satunya bagian SalDisk yang memakai internet: hanya menghubungi
//! GitHub, hanya untuk memeriksa dan mengunduh pembaruan, dan tidak mengirim data apa pun selain permintaan itu sendiri.
//!
//! File baru dipakai hanya bila ukurannya, SHA-256-nya (dari SHA256SUMS.txt rilis yang sama), dan versi yang tertulis
//! di dalamnya cocok. .exe yang sedang berjalan tidak bisa ditimpa, tetapi bisa diganti namanya: yang lama menjadi
//! `.lama`, yang baru mengambil namanya, lalu SalDisk dibuka ulang dan menghapus yang lama.

use crate::win::{self, Net};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

pub const PAGE: &str = "https://github.com/SaldanRama/SalDisk/releases";
const API: &str = "https://api.github.com/repos/SaldanRama/SalDisk/releases?per_page=20";
/// Unduhan hanya diterima dari rilis repositori ini.
const DOWNLOADS: &str = "https://github.com/SaldanRama/SalDisk/releases/download/";
const EXE: &str = "SalDisk.exe";
const SUMS: &str = "SHA256SUMS.txt";
/// Argumen untuk SalDisk yang baru dibuka setelah diperbarui.
pub const DONE: &str = "--diperbarui";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: [u32; 3],
    pub page: String,
    pub exe: String,
    pub size: u64,
    pub sums: String,
    /// Butir "Yang berubah" dari catatan rilis.
    pub changes: Vec<String>,
}

impl Release {
    pub fn name(&self) -> String {
        name(self.version)
    }
}

pub fn name(v: [u32; 3]) -> String {
    format!("{}.{}.{}", v[0], v[1], v[2])
}

pub fn current() -> [u32; 3] {
    version(env!("CARGO_PKG_VERSION")).unwrap_or_default()
}

/// "v3.4.0" atau "3.4.0". Versi berakhiran seperti "-beta" tidak dianggap.
pub fn version(s: &str) -> Option<[u32; 3]> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let mut parts = s.split('.').map(|p| (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())).then(|| p.parse().ok()).flatten());
    let v = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(v)
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
}

/// Cari rilis yang lebih baru daripada `have` di GitHub.
pub fn check(have: [u32; 3]) -> Result<Option<Release>, String> {
    let body = win::http_get(API, "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28", 8 << 20, |_| true).map_err(problem)?;
    newest(&String::from_utf8_lossy(&body), have).ok_or_else(|| t!("Jawaban GitHub tidak bisa dibaca.", "GitHub's answer could not be read.").to_string())
}

/// Rilis terbaru di atas `have` yang punya SalDisk.exe dan SHA256SUMS.txt. None di luar: jawabannya rusak.
pub fn newest(json: &str, have: [u32; 3]) -> Option<Option<Release>> {
    let Json::Arr(all) = parse(json)? else { return None };
    let mut best: Option<Release> = None;
    for r in &all {
        if r.get("draft") == Some(&Json::Bool(true)) {
            continue;
        }
        let Some(v) = r.get("tag_name").and_then(Json::text).and_then(version) else { continue };
        if v <= have || best.as_ref().is_some_and(|b| b.version >= v) {
            continue;
        }
        let asset = |want: &str| {
            let Some(Json::Arr(list)) = r.get("assets") else { return None };
            let a = list.iter().find(|a| a.get("name").and_then(Json::text) == Some(want))?;
            let url = a.get("browser_download_url").and_then(Json::text)?;
            let ready = a.get("state").and_then(Json::text).is_none_or(|s| s == "uploaded");
            let size = match a.get("size") {
                Some(Json::Num(n)) => *n as u64,
                _ => 0,
            };
            (url.starts_with(DOWNLOADS) && ready && size > 0).then(|| (url.to_string(), size))
        };
        let (Some((exe, size)), Some((sums, _))) = (asset(EXE), asset(SUMS)) else { continue };
        let page = r.get("html_url").and_then(Json::text).filter(|u| u.starts_with(PAGE)).unwrap_or(PAGE).to_string();
        let changes = changes(r.get("body").and_then(Json::text).unwrap_or(""));
        best = Some(Release { version: v, page, exe, size, sums, changes });
    }
    Some(best)
}

/// Butir di bawah judul "Yang berubah" (atau "What's new"), tanpa tanda tebal.
pub fn changes(body: &str) -> Vec<String> {
    let mut inside = false;
    let mut out = vec![];
    for line in body.lines().map(str::trim) {
        if let Some(head) = line.strip_prefix("## ") {
            let h = head.to_lowercase();
            inside = ["berubah", "baru", "new", "change"].iter().any(|w| h.contains(w));
        } else if let Some(item) = line.strip_prefix("- ").filter(|_| inside) {
            out.push(item.replace("**", ""));
        }
    }
    out.truncate(8);
    out
}

/// SHA-256 sebuah file menurut isi SHA256SUMS.txt.
pub fn expected(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, name) = l.trim().split_once(char::is_whitespace)?;
        let name = name.trim().trim_start_matches('*');
        (name.eq_ignore_ascii_case(file) && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hash.to_lowercase())
    })
}

fn problem(e: Net) -> String {
    match e {
        Net::Offline => t!("Tidak bisa terhubung ke GitHub. Periksa sambungan internet.", "Could not reach GitHub. Check the internet connection.").into(),
        Net::Status(403 | 429) => t!("GitHub sedang membatasi pemeriksaan. Coba lagi sekitar satu jam lagi.", "GitHub is limiting checks right now. Try again in about an hour.").into(),
        Net::Status(n) => f!("GitHub menjawab dengan kode {n}. Coba lagi nanti.", "GitHub answered with code {n}. Try again later."),
        Net::Broken => t!("Sambungan ke GitHub terputus. Coba lagi.", "The connection to GitHub dropped. Try again.").into(),
        Net::Cancelled => t!("Pembaruan dibatalkan.", "The update was cancelled.").into(),
    }
}

/// Unduh SalDisk baru ke `dest`, lalu pastikan isinya persis yang dirilis.
pub fn fetch(r: &Release, p: &Progress, dest: &str) -> Result<(), String> {
    let sums = win::http_get(&r.sums, "", 1 << 16, |_| !p.cancel.load(Relaxed)).map_err(problem)?;
    let want = expected(&String::from_utf8_lossy(&sums), EXE).ok_or_else(|| t!("Rilis itu tidak mencantumkan SHA-256 SalDisk.exe.", "That release does not list the SHA-256 of SalDisk.exe.").to_string())?;
    p.total.store(r.size, Relaxed);
    let data = win::http_get(&r.exe, "", (r.size as usize).saturating_add(1), |n| {
        p.done.store(n, Relaxed);
        !p.cancel.load(Relaxed)
    })
    .map_err(problem)?;
    let wrong = || t!("File yang diterima tidak sama dengan yang dirilis, jadi tidak dipakai. Coba lagi nanti.", "The file received does not match the release, so it was not used. Try again later.").to_string();
    let hash: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
    if data.len() as u64 != r.size || hash != want || !data.starts_with(b"MZ") {
        return Err(wrong());
    }
    std::fs::write(dest, &data).map_err(|_| unwritable())?;
    if win::file_version(dest) != Some(r.version) {
        let _ = std::fs::remove_file(dest);
        return Err(wrong());
    }
    Ok(())
}

fn unwritable() -> String {
    t!("Folder tempat SalDisk disimpan tidak bisa diubah. Unduh versi baru dari halaman GitHub, lalu ganti file lamanya.", "The folder SalDisk is stored in cannot be changed. Download the new version from GitHub and replace the old file.").into()
}

/// Ganti `exe` (yang boleh sedang berjalan) dengan `fresh`. Bila gagal di tengah, yang lama dikembalikan.
pub fn replace(exe: &str, fresh: &str) -> Result<(), String> {
    let old = format!("{exe}.lama");
    let _ = std::fs::remove_file(&old);
    // Sisa pembaruan sebelumnya yang masih terkunci: pakai nama lain.
    let old = (0..20).map(|i| if i == 0 { old.clone() } else { format!("{old}{i}") }).find(|p| !win::exists(p)).ok_or_else(unwritable)?;
    std::fs::rename(exe, &old).map_err(|_| unwritable())?;
    if std::fs::rename(fresh, exe).is_err() {
        let _ = std::fs::rename(&old, exe);
        return Err(unwritable());
    }
    Ok(())
}

/// Unduh, periksa, lalu pasang di tempat `exe`.
pub fn install(r: &Release, p: &Progress, exe: &str) -> Result<(), String> {
    let fresh = format!("{exe}.baru");
    std::fs::write(&fresh, b"").map_err(|_| unwritable())?;
    let done = fetch(r, p, &fresh).and_then(|_| replace(exe, &fresh));
    let _ = std::fs::remove_file(&fresh);
    done
}

/// Hapus sisa pembaruan di samping `exe`. SalDisk lama mungkin belum selesai menutup, jadi dicoba beberapa kali.
pub fn tidy(exe: &str) {
    let Some((dir, me)) = exe.rsplit_once('\\') else { return };
    let mine = |n: &str| {
        let n = n.to_lowercase();
        let base = format!("{}.", me.to_lowercase());
        n.strip_prefix(&base).is_some_and(|rest| rest == "baru" || rest.strip_prefix("lama").is_some_and(|d| d.bytes().all(|b| b.is_ascii_digit())))
    };
    for _ in 0..30 {
        let Ok(list) = std::fs::read_dir(dir) else { return };
        let left: Vec<_> = list.flatten().filter(|e| mine(&e.file_name().to_string_lossy())).map(|e| e.path()).collect();
        if left.iter().filter(|p| std::fs::remove_file(p).is_err()).count() == 0 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

// ------------------------------------------------------------ JSON secukupnya

#[derive(Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(o) => o.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn text(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
}

pub fn parse(s: &str) -> Option<Json> {
    let mut p = Parser { s: s.as_bytes(), i: 0, depth: 0 };
    let v = p.value()?;
    p.space();
    (p.i == p.s.len()).then_some(v)
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    depth: u32,
}

impl Parser<'_> {
    fn space(&mut self) {
        while self.s.get(self.i).is_some_and(|b| b.is_ascii_whitespace()) {
            self.i += 1;
        }
    }

    fn eat(&mut self, b: u8) -> bool {
        self.space();
        let ok = self.s.get(self.i) == Some(&b);
        self.i += ok as usize;
        ok
    }

    fn word(&mut self, w: &str, v: Json) -> Option<Json> {
        self.s[self.i..].starts_with(w.as_bytes()).then(|| {
            self.i += w.len();
            v
        })
    }

    fn value(&mut self) -> Option<Json> {
        self.space();
        self.depth += 1;
        if self.depth > 64 {
            return None;
        }
        let v = match *self.s.get(self.i)? {
            b'{' => {
                self.i += 1;
                let mut o = vec![];
                if !self.eat(b'}') {
                    loop {
                        self.space();
                        let k = self.string()?;
                        if !self.eat(b':') {
                            return None;
                        }
                        o.push((k, self.value()?));
                        if self.eat(b'}') {
                            break;
                        }
                        if !self.eat(b',') {
                            return None;
                        }
                    }
                }
                Json::Obj(o)
            }
            b'[' => {
                self.i += 1;
                let mut a = vec![];
                if !self.eat(b']') {
                    loop {
                        a.push(self.value()?);
                        if self.eat(b']') {
                            break;
                        }
                        if !self.eat(b',') {
                            return None;
                        }
                    }
                }
                Json::Arr(a)
            }
            b'"' => Json::Str(self.string()?),
            b't' => self.word("true", Json::Bool(true))?,
            b'f' => self.word("false", Json::Bool(false))?,
            b'n' => self.word("null", Json::Null)?,
            _ => {
                let start = self.i;
                while self.s.get(self.i).is_some_and(|b| b"+-.eE0123456789".contains(b)) {
                    self.i += 1;
                }
                Json::Num(std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok()?)
            }
        };
        self.depth -= 1;
        Some(v)
    }

    fn string(&mut self) -> Option<String> {
        if self.s.get(self.i) != Some(&b'"') {
            return None;
        }
        self.i += 1;
        let mut out = Vec::new();
        loop {
            match *self.s.get(self.i)? {
                b'"' => {
                    self.i += 1;
                    return String::from_utf8(out).ok();
                }
                b'\\' => {
                    let e = *self.s.get(self.i + 1)?;
                    self.i += 2;
                    let c = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let hi = self.hex()?;
                            if (0xD800..0xDC00).contains(&hi) && self.s[self.i..].starts_with(b"\\u") {
                                self.i += 2;
                                let lo = self.hex()?;
                                char::from_u32(0x10000 + ((hi - 0xD800) << 10) + (lo.checked_sub(0xDC00)?))?
                            } else {
                                char::from_u32(hi).unwrap_or('\u{FFFD}')
                            }
                        }
                        _ => return None,
                    };
                    out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
                }
                b => {
                    out.push(b);
                    self.i += 1;
                }
            }
        }
    }

    fn hex(&mut self) -> Option<u32> {
        let h = std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(h, 16).ok()
    }
}

#[cfg(test)]
mod uji {
    use super::*;

    fn asset(name: &str, url: &str) -> String {
        format!(r#"{{"name":"{name}","state":"uploaded","size":4096,"browser_download_url":"{url}","uploader":{{"login":"x","id":1}}}}"#)
    }

    fn release(tag: &str, draft: bool, assets: &[String]) -> String {
        format!(
            r#"{{"tag_name":"{tag}","draft":{draft},"prerelease":true,"html_url":"{PAGE}/tag/{tag}","body":"Teks \"kutip\" \u00e9\ud83d\ude00\n\n## Yang berubah\n\n- **Tombol** Update\n- Lebih cepat\n\n## Lain\n\n- bukan ini","assets":[{}]}}"#,
            assets.join(",")
        )
    }

    #[test]
    fn versi_dibaca() {
        assert_eq!(version("v3.4.0"), Some([3, 4, 0]));
        assert_eq!(version("10.0.12"), Some([10, 0, 12]));
        for bad in ["3.4", "v3.4.0-beta", "3.4.0.1", "v.1.2", "", "3..4"] {
            assert_eq!(version(bad), None, "{bad}");
        }
        assert_eq!(current(), version(env!("CARGO_PKG_VERSION")).unwrap());
    }

    #[test]
    fn json_dibaca() {
        let j = parse(r#" {"a":[1,-2.5e1,true,null,{"b":"x\"\\\/\n\u0041\ud83d\ude00"}],"c":{}} "#).unwrap();
        let Some(Json::Arr(a)) = j.get("a") else { panic!() };
        assert_eq!(a[1], Json::Num(-25.0));
        assert_eq!(a[4].get("b").and_then(Json::text), Some("x\"\\/\nA😀"));
        for bad in ["", "[1,]", "{\"a\" 1}", "[1] x", "\"tak selesai", &"[".repeat(100)] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn rilis_terbaru_yang_lengkap_dipilih() {
        let dl = |tag: &str, f: &str| format!("{DOWNLOADS}{tag}/{f}");
        let full = |tag: &str| vec![asset(EXE, &dl(tag, EXE)), asset(SUMS, &dl(tag, SUMS))];
        let json = format!(
            "[{},{},{},{},{}]",
            release("v9.0.0", true, &full("v9.0.0")),
            release("v3.6.0", false, &[asset(EXE, "https://contoh.com/SalDisk.exe"), asset(SUMS, &dl("v3.6.0", SUMS))]),
            release("v3.5.0", false, &[asset(EXE, &dl("v3.5.0", EXE))]),
            release("v3.3.0", false, &full("v3.3.0")),
            release("v3.4.0", false, &full("v3.4.0")),
        );
        let r = newest(&json, [3, 3, 0]).unwrap().expect("3.4.0 ditemukan");
        assert_eq!((r.version, r.size), ([3, 4, 0], 4096));
        assert_eq!(r.exe, dl("v3.4.0", EXE));
        assert_eq!(r.page, format!("{PAGE}/tag/v3.4.0"));
        assert_eq!(r.changes, ["Tombol Update", "Lebih cepat"]);
        assert_eq!(newest(&json, [3, 4, 0]), Some(None), "tidak ada yang lebih baru");
        assert_eq!(newest("{\"message\":\"Not Found\"}", [3, 4, 0]), None);
    }

    #[test]
    fn catatan_rilis_asli_terbaca() {
        let notes = std::fs::read_to_string("CATATAN-RILIS.md").unwrap();
        let c = changes(&notes);
        assert!(c.len() >= 3 && c.iter().all(|l| !l.contains("**")), "{c:?}");
    }

    #[test]
    fn sha256sums_dibaca() {
        let h = "A".repeat(64);
        let sums = format!("{} *LICENSE.txt\r\n{h}  SalDisk.exe\r\n", "b".repeat(64));
        assert_eq!(expected(&sums, EXE), Some(h.to_lowercase()));
        assert_eq!(expected("1234  SalDisk.exe", EXE), None);
    }

    #[test]
    fn exe_diganti_dan_sisanya_dibersihkan() {
        let dir = format!(r"{}\saldisk-update-{}", std::env::temp_dir().to_string_lossy().trim_end_matches('\\'), std::process::id());
        std::fs::create_dir_all(&dir).unwrap();
        let exe = format!(r"{dir}\SalDisk.exe");
        std::fs::write(&exe, "lama").unwrap();
        std::fs::write(format!("{exe}.baru"), "baru").unwrap();
        replace(&exe, &format!("{exe}.baru")).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "baru");
        assert_eq!(std::fs::read_to_string(format!("{exe}.lama")).unwrap(), "lama");
        // File baru hilang: yang lama dikembalikan.
        assert!(replace(&exe, &format!("{exe}.tidak-ada")).is_err());
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "baru");
        std::fs::write(format!("{exe}.lama3"), "").unwrap();
        std::fs::write(format!("{dir}\\catatan.txt"), "").unwrap();
        tidy(&exe);
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["SalDisk.exe", "catatan.txt"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Menghubungi GitHub sungguhan: `cargo test pembaruan_dari_github -- --ignored`.
    #[test]
    #[ignore]
    fn pembaruan_dari_github() {
        let r = check([3, 2, 0]).unwrap().expect("ada rilis setelah 3.2.0");
        assert!(r.version > [3, 2, 0] && r.exe.starts_with(DOWNLOADS) && r.sums.starts_with(DOWNLOADS), "{r:?}");
        assert_eq!(check([99, 0, 0]), Ok(None));
        let dir = format!(r"{}\saldisk-unduh-{}", std::env::temp_dir().to_string_lossy().trim_end_matches('\\'), std::process::id());
        std::fs::create_dir_all(&dir).unwrap();
        let exe = format!(r"{dir}\SalDisk.exe");
        std::fs::write(&exe, "lama").unwrap();
        let p = Progress::default();
        install(&r, &p, &exe).unwrap();
        assert_eq!(p.done.load(Relaxed), r.size);
        assert_eq!(win::file_version(&exe), Some(r.version));
        // Dibatalkan: tidak ada yang berubah.
        let p = Progress::default();
        p.cancel.store(true, Relaxed);
        let before = std::fs::read(&exe).unwrap();
        assert!(install(&r, &p, &exe).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), before);
        tidy(&exe);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
