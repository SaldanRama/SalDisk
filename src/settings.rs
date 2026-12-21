//! Pilihan tampilan milik pengguna, disimpan sebagai teks biasa di folder SalDisk.

use crate::lang::Lang;
use crate::win;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Theme {
    /// Mengikuti mode aplikasi di Windows.
    System,
    Light,
    Dark,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub lang: Lang,
    pub look: Theme,
    /// Perkenalan sudah pernah dilihat.
    pub welcomed: bool,
    /// Folder tujuan yang terakhir dipilih untuk memindahkan file, satu untuk tiap drive.
    pub folders: Vec<String>,
    /// Periksa pembaruan di GitHub setiap kali SalDisk dibuka.
    pub updates: bool,
}

const FILE: &str = "pengaturan.txt";

impl Settings {
    pub fn load(dir: &str) -> Settings {
        let mut s = Settings { lang: Lang::Id, look: Theme::System, welcomed: false, folders: vec![], updates: true };
        let Ok(text) = std::fs::read_to_string(format!(r"{dir}\{FILE}")) else {
            // Versi sebelum 3.3 hanya berbahasa Indonesia; pemakai lamanya tidak dialihkan diam-diam.
            let used = ["riwayat-hapus.txt", "jadwal.txt"].iter().any(|f| win::exists(&format!(r"{dir}\{f}")));
            if !used && !win::speaks_indonesian() {
                s.lang = Lang::En;
            }
            return s;
        };
        for line in text.lines() {
            match line.trim().split_once('=') {
                Some(("bahasa", v)) => s.lang = if v == "en" { Lang::En } else { Lang::Id },
                Some(("tema", "terang")) => s.look = Theme::Light,
                Some(("tema", "gelap")) => s.look = Theme::Dark,
                Some(("tujuan", v)) => s.folders.push(v.into()),
                Some(("perkenalan", v)) => s.welcomed = v == "selesai",
                Some(("pembaruan", v)) => s.updates = v != "manual",
                _ => {}
            }
        }
        s
    }

    pub fn save(&self, dir: &str) -> bool {
        let lang = if self.lang == Lang::En { "en" } else { "id" };
        let look = match self.look {
            Theme::System => "windows",
            Theme::Light => "terang",
            Theme::Dark => "gelap",
        };
        let seen = if self.welcomed { "selesai" } else { "belum" };
        let check = if self.updates { "otomatis" } else { "manual" };
        let mut text = format!("bahasa={lang}\ntema={look}\nperkenalan={seen}\npembaruan={check}\n");
        for f in &self.folders {
            text += &format!("tujuan={f}\n");
        }
        std::fs::create_dir_all(dir).is_ok() && std::fs::write(format!(r"{dir}\{FILE}"), text).is_ok()
    }

    pub fn dark(&self) -> bool {
        match self.look {
            Theme::System => win::prefers_dark(),
            Theme::Light => false,
            Theme::Dark => true,
        }
    }
}

#[test]
fn pengaturan_tersimpan() {
    let dir = format!(r"{}\saldisk-atur-{}", std::env::temp_dir().to_string_lossy().trim_end_matches('\\'), std::process::id());
    let s = Settings { lang: Lang::En, look: Theme::Dark, welcomed: true, folders: vec![r"D:\Arsip = lama".into(), "E:\\".into()], updates: false };
    assert!(s.save(&dir) && Settings::load(&dir) == s);
    std::fs::remove_file(format!(r"{dir}\{FILE}")).unwrap();
    std::fs::write(format!(r"{dir}\jadwal.txt"), "menyala=ya").unwrap();
    let old = Settings::load(&dir);
    assert_eq!((old.lang, old.welcomed), (Lang::Id, false), "pemakai lama tetap berbahasa Indonesia");
    assert!(old.updates, "pemeriksaan pembaruan menyala bila belum pernah diatur");
    std::fs::remove_dir_all(dir).unwrap();
}
