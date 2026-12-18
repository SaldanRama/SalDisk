//! Program dan layanan yang jalan sendiri saat Windows menyala. Mematikannya memakai tanda yang sama dengan
//! Task Manager, jadi tidak ada entri yang dihapus dan semuanya bisa dinyalakan lagi.

use crate::{sys, win};
use std::collections::HashSet;
use winreg::enums::*;
use winreg::{RegKey, RegValue};

/// Akar registry. Dibuat terpisah supaya bisa diuji pada registry tiruan.
#[derive(Clone)]
pub struct Hives {
    pub user: fn() -> RegKey,
    pub machine: fn() -> RegKey,
    /// Daftar layanan yang dimatikan lewat SalDisk.
    pub notes: String,
    /// Folder Startup milik pengguna dan milik semua pengguna.
    pub folders: [Option<String>; 2],
}

impl Hives {
    pub fn real(data_dir: &str) -> Hives {
        use windows_sys::Win32::UI::Shell::{FOLDERID_CommonStartup, FOLDERID_Startup};
        Hives {
            user: || RegKey::predef(HKEY_CURRENT_USER),
            machine: || RegKey::predef(HKEY_LOCAL_MACHINE),
            notes: format!(r"{data_dir}\layanan-dimatikan.txt"),
            folders: [win::known_folder(&FOLDERID_Startup), win::known_folder(&FOLDERID_CommonStartup)],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    Run { machine: bool, wow: bool },
    Folder { machine: bool },
    Store,
    Service,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Advice {
    /// Aman dimatikan; program tetap bisa dibuka sendiri.
    Optional,
    /// Ada fungsi yang hilang bila dimatikan.
    Depends,
    /// Sebaiknya dibiarkan menyala.
    Keep,
    /// Keamanan komputer: tidak bisa dimatikan dari sini.
    Locked,
    Unknown,
}

#[derive(Clone)]
pub struct Item {
    /// Nama entri di registry, nama file pintasan, atau nama layanan.
    pub id: String,
    pub title: String,
    pub company: String,
    pub program: String,
    pub source: Source,
    pub on: bool,
    pub advice: Advice,
    pub note: String,
    pub needs_admin: bool,
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const STORE: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";
const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
const SERVICES: &str = r"SYSTEM\CurrentControlSet\Services";

const LATER: &str = "Program tetap bisa dibuka sendiri kapan saja.";
const SYNC: &str = "Sinkronisasi berhenti sampai Anda membuka programnya.";
const LICENSE: &str = "Memeriksa lisensi. Program yang memakainya bisa gagal dibuka bila layanan ini tidak berjalan.";
const BROWSER_UPDATE: &str = "Memasang pembaruan keamanan browser. Bebannya kecil.";
const DRIVER: &str = "Bagian dari driver. Fungsi perangkat bisa berkurang bila dimatikan.";
const SECURITY: &str = "Melindungi komputer. Tidak bisa dimatikan dari sini.";
const UPDATER: &str = "Hanya memeriksa pembaruan. Anda tetap bisa memperbarui dari programnya.";

/// Potongan nama (huruf kecil) dan penjelasannya. Yang lebih dulu cocok yang dipakai.
static KNOWN: &[(&str, Advice, &str)] = {
    use Advice::*;
    &[
        ("securityhealth", Locked, SECURITY),
        ("defender", Locked, SECURITY),
        ("msmpeng", Locked, SECURITY),
        ("malwarebytes", Locked, SECURITY),
        ("kaspersky", Locked, SECURITY),
        ("bitdefender", Locked, SECURITY),
        ("avast", Locked, SECURITY),
        ("avira", Locked, SECURITY),
        ("avgui", Locked, SECURITY),
        ("norton", Locked, SECURITY),
        ("mcafee", Locked, SECURITY),
        ("eset", Locked, SECURITY),
        ("sophos", Locked, SECURITY),
        ("smadav", Locked, SECURITY),
        ("google update", Keep, BROWSER_UPDATE),
        ("googleupdat", Keep, BROWSER_UPDATE),
        ("microsoftedgeupdate", Keep, BROWSER_UPDATE),
        ("edgeupdate", Keep, BROWSER_UPDATE),
        ("braveupdate", Keep, BROWSER_UPDATE),
        ("brave-browser\\update", Keep, BROWSER_UPDATE),
        ("rtkaud", Keep, DRIVER),
        ("realtek", Keep, DRIVER),
        ("nvcontainer", Keep, DRIVER),
        ("nvidia", Keep, DRIVER),
        ("intel", Keep, DRIVER),
        ("appup.intelgraphics", Keep, DRIVER),
        ("synaptics", Keep, DRIVER),
        ("elan", Keep, DRIVER),
        ("flexnet", Keep, LICENSE),
        ("adsklicensing", Keep, LICENSE),
        ("psi_svc", Keep, LICENSE),
        ("vanguard", Depends, "Anti-curang untuk Valorant dan game Riot. Game itu tidak bisa dimainkan selama ini mati, dan komputer perlu dinyalakan ulang setelah mengaktifkannya lagi."),
        ("onedrive", Depends, SYNC),
        ("dropbox", Depends, SYNC),
        ("googledrive", Depends, SYNC),
        ("cloudflare", Depends, "VPN dan DNS Cloudflare tidak tersambung otomatis sampai Anda membukanya."),
        ("rainmeter", Depends, "Widget di desktop tidak muncul sampai Rainmeter dibuka."),
        ("lively", Depends, "Wallpaper animasi tidak berjalan sampai Lively dibuka."),
        ("steelseries", Depends, "Pengaturan lampu, makro, dan suara perangkat SteelSeries tidak diterapkan sampai programnya dibuka."),
        ("logitech", Depends, "Pengaturan khusus mouse dan keyboard Logitech tidak diterapkan sampai programnya dibuka."),
        ("razer", Depends, "Pengaturan khusus perangkat Razer tidak diterapkan sampai programnya dibuka."),
        ("lenovo", Depends, "Dipakai untuk pengaturan baterai, tombol khusus, dan pembaruan driver Lenovo."),
        ("vantage", Depends, "Dipakai untuk pengaturan baterai, tombol khusus, dan pembaruan driver Lenovo."),
        ("apple mobile device", Depends, "Diperlukan saat menghubungkan iPhone atau iPad dengan kabel."),
        ("sharemouse", Depends, "Berbagi mouse antar komputer tidak berjalan sampai programnya dibuka."),
        ("camoservice", Depends, "Kamera ponsel sebagai webcam tidak tersedia sampai Camo dibuka."),
        ("camostudio", Depends, "Kamera ponsel sebagai webcam tidak tersedia sampai Camo dibuka."),
        ("appleinc.icloud", Depends, SYNC),
        ("translucenttb", Depends, "Taskbar kembali ke warna biasa sampai TranslucentTB dibuka."),
        ("crossdevice", Depends, "Menghubungkan ponsel ke Windows. Matikan bila Anda tidak memakai Phone Link."),
        ("cowork", Depends, "Dipakai aplikasi Claude untuk menjalankan tugas di ruang terpisah."),
        ("gameinput", Keep, "Dukungan gamepad untuk game."),
        ("xboxservice", Keep, "Dukungan gamepad untuk game."),
        ("redis", Depends, "Server database untuk pemrograman. Proyek yang memakainya perlu Redis dinyalakan sendiri."),
        ("mysql", Depends, "Server database untuk pemrograman. Proyek yang memakainya perlu MySQL dinyalakan sendiri."),
        ("postgres", Depends, "Server database untuk pemrograman. Proyek yang memakainya perlu PostgreSQL dinyalakan sendiri."),
        ("docker", Depends, "Docker baru berjalan saat Anda membukanya."),
        ("epson", Depends, "Pemantau tinta dan status printer Epson. Mencetak biasanya tetap bisa."),
        ("epltarget", Depends, "Pemantau tinta dan status printer Epson. Mencetak biasanya tetap bisa."),
        ("eppccmon", Depends, "Pemantau tinta dan status printer Epson. Mencetak biasanya tetap bisa."),
        ("bonjour", Depends, "Menemukan perangkat di jaringan, misalnya printer AirPrint. Dipakai iTunes dan sebagian program Adobe."),
        ("send to onenote", Optional, "Ikon OneNote di dekat jam. OneNote tetap bisa dibuka seperti biasa."),
        ("onenote", Optional, "Ikon OneNote di dekat jam. OneNote tetap bisa dibuka seperti biasa."),
        ("steam", Optional, LATER),
        ("epic games", Optional, LATER),
        ("epicgames", Optional, LATER),
        ("riot client", Optional, LATER),
        ("riotclient", Optional, LATER),
        ("roblox", Optional, LATER),
        ("ubisoft", Optional, LATER),
        ("ea desktop", Optional, LATER),
        ("battle.net", Optional, LATER),
        ("discord", Optional, "Pesan dan panggilan Discord tidak masuk sampai Discord dibuka."),
        ("whatsapp", Optional, "Notifikasi WhatsApp tidak masuk sampai WhatsApp dibuka."),
        ("telegram", Optional, "Notifikasi Telegram tidak masuk sampai Telegram dibuka."),
        ("msteams", Optional, "Panggilan dan pesan Teams tidak masuk sampai Teams dibuka."),
        ("microsoftteams", Optional, "Panggilan dan pesan Teams tidak masuk sampai Teams dibuka."),
        ("autodesk genuine", Optional, "Pemeriksaan keaslian dari Autodesk. Program Autodesk menyalakannya sendiri bila perlu."),
        ("xbox.app", Optional, LATER),
        ("wondershare", Optional, "Hanya menampilkan pemberitahuan dan pembaruan dari Wondershare."),
        ("teams", Optional, "Panggilan dan pesan Teams tidak masuk sampai Teams dibuka."),
        ("slack", Optional, "Pesan Slack tidak masuk sampai Slack dibuka."),
        ("zoom", Optional, LATER),
        ("spotify", Optional, LATER),
        ("notion", Optional, LATER),
        ("microsoftedgeautolaunch", Optional, "Edge dibuka diam-diam supaya terasa cepat. Edge tetap bisa dibuka seperti biasa."),
        ("adobeaam", Optional, UPDATER),
        ("adobearm", Optional, UPDATER),
        ("adobeupdate", Optional, UPDATER),
        ("agmservice", Optional, "Pemeriksaan keaslian dari Adobe. Program Adobe menyalakannya sendiri bila perlu."),
        ("agsservice", Optional, "Pemeriksaan keaslian dari Adobe. Program Adobe menyalakannya sendiri bila perlu."),
        ("creative cloud", Optional, "Sinkronisasi dan pembaruan Adobe berhenti sampai Creative Cloud dibuka."),
        ("autodesk access", Optional, UPDATER),
        ("autodesk cer", Optional, "Hanya mengirim laporan kerusakan ke Autodesk."),
        ("uniconverter", Optional, UPDATER),
        ("*updater", Optional, UPDATER),
        ("*updatehelper", Optional, UPDATER),
    ]
};

/// Potongan harus berada di awal kata, dan yang pendek harus satu kata utuh, supaya "eset" tidak cocok dengan
/// "preset". Tanda * di depan berarti boleh di mana saja.
fn mentions(all: &str, part: &str) -> bool {
    if let Some(p) = part.strip_prefix('*') {
        return all.contains(p);
    }
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    all.match_indices(part).any(|(i, _)| {
        let after = all[i + part.len()..].chars().next();
        !letter(all[..i].chars().next_back()) && (part.len() > 5 || !letter(after))
    })
}

pub fn advise(id: &str, title: &str, company: &str, program: &str) -> (Advice, &'static str) {
    // Nama pengguna ikut tertulis di path, dan bisa saja sama dengan nama perusahaan.
    let mut parts: Vec<&str> = program.split('\\').collect();
    if parts.get(1).is_some_and(|p| p.eq_ignore_ascii_case("users")) {
        parts.drain(..3.min(parts.len()));
    }
    let all = format!("{id}|{title}|{company}|{}", parts.join("\\")).to_lowercase();
    KNOWN.iter().find(|k| mentions(&all, k.0)).map_or((Advice::Unknown, "SalDisk belum mengenal program ini. Cari namanya dulu sebelum mematikannya."), |k| (k.1, k.2))
}

/// Pisahkan perintah menjadi (program, argumen). Menangani tanda kutip dan path berspasi tanpa kutip.
pub fn split_command(cmd: &str) -> (String, String) {
    let cmd = sys::expand(cmd.trim().trim_matches('\0').trim());
    if let Some(rest) = cmd.strip_prefix('"') {
        if let Some((exe, args)) = rest.split_once('"') {
            return (exe.trim().to_string(), args.trim().to_string());
        }
    }
    let lower = cmd.to_ascii_lowercase();
    for ext in [".exe", ".cmd", ".bat"] {
        if let Some(i) = lower.find(ext).filter(|i| matches!(lower.as_bytes().get(i + 4), None | Some(b' ' | b',' | b'\t'))) {
            return (cmd[..i + 4].to_string(), cmd[i + 4..].trim().to_string());
        }
    }
    let (exe, args) = cmd.split_once(' ').unwrap_or((&cmd, ""));
    (exe.to_string(), args.trim().to_string())
}

fn describe(id: &str, program: &str, source: Source, on: bool, title: Option<String>) -> Item {
    let (what, company) = sys::file_info(program).unwrap_or_default();
    let stem = program.rsplit('\\').next().unwrap_or(program).trim_end_matches(".exe").to_string();
    // Sebagian program hanya mengisi keterangan umum; nama entrinya lebih jelas.
    let lower = what.to_lowercase();
    let vague = what.len() < 3 || lower.contains("host") || lower == "update" || lower == "electron";
    let title = title.filter(|t| !t.is_empty()).unwrap_or(if vague { id.to_string() } else { what });
    let (mut advice, note) = advise(id, &title, &company, program);
    let mut note = note.to_string();
    if advice != Advice::Locked && program.len() > 3 && program.as_bytes()[1] == b':' && win::missing(program) {
        (advice, note) = (Advice::Optional, "Filenya sudah tidak ada. Ini sisa program yang pernah dihapus.".into());
    }
    let title = if title.is_empty() { stem } else { title };
    let needs_admin = matches!(source, Source::Run { machine: true, .. } | Source::Folder { machine: true } | Source::Service);
    Item { id: id.into(), title, company, program: program.into(), source, on, advice, note, needs_admin }
}

fn approved_key(source: Source) -> Option<(bool, &'static str)> {
    match source {
        Source::Run { machine, wow } => Some((machine, if wow { "Run32" } else { "Run" })),
        Source::Folder { machine } => Some((machine, "StartupFolder")),
        _ => None,
    }
}

fn hive(h: &Hives, machine: bool) -> RegKey {
    if machine {
        (h.machine)()
    } else {
        (h.user)()
    }
}

/// Tanpa catatan berarti menyala. Byte pertama ganjil berarti dimatikan.
fn approved(h: &Hives, source: Source, id: &str) -> bool {
    let Some((machine, part)) = approved_key(source) else { return true };
    let value = hive(h, machine).open_subkey(format!(r"{APPROVED}\{part}")).and_then(|k| k.get_raw_value(id));
    value.map_or(true, |v| v.bytes.first().is_none_or(|b| b & 1 == 0))
}

pub fn programs(h: &Hives) -> Vec<Item> {
    let mut out = vec![];
    for (machine, wow) in [(false, false), (true, false), (true, true)] {
        let source = Source::Run { machine, wow };
        let Ok(key) = hive(h, machine).open_subkey(if wow { RUN32 } else { RUN }) else { continue };
        for (id, _) in key.enum_values().flatten() {
            let Ok(cmd) = key.get_value::<String, _>(&id) else { continue };
            let (mut program, args) = split_command(&cmd);
            if program.to_lowercase().ends_with("rundll32.exe") {
                program = split_command(&args).0.split(',').next().unwrap_or_default().to_string();
            }
            if !id.is_empty() && !program.is_empty() {
                out.push(describe(&id, &program, source, approved(h, source, &id), None));
            }
        }
    }
    for (machine, folder) in [(false, &h.folders[0]), (true, &h.folders[1])] {
        let Some(folder) = folder else { continue };
        let source = Source::Folder { machine };
        let _ = win::read_dir(folder, |e| {
            let name = e.name.clone().unwrap_or_default();
            if !e.is_dir() && !name.eq_ignore_ascii_case("desktop.ini") {
                let title = name.rsplit_once('.').map_or(name.as_str(), |n| n.0).to_string();
                let link = format!(r"{folder}\{name}");
                let program = win::shortcut_target(&link).unwrap_or(link);
                out.push(describe(&name, &program, source, approved(h, source, &name), Some(title)));
            }
            true
        });
    }
    if let Ok(root) = (h.user)().open_subkey(STORE) {
        let names = store_names(h);
        for package in root.enum_keys().flatten() {
            let Ok(p) = root.open_subkey(&package) else { continue };
            for task in p.enum_keys().flatten() {
                // 2 = menyala, 1 = dimatikan pengguna. Nilai lain berarti belum pernah dipakai atau diatur kantor.
                let state: u32 = p.open_subkey(&task).and_then(|k| k.get_value("State")).unwrap_or(0);
                if state == 1 || state == 2 {
                    let full = package.split('_').next().unwrap_or(&package);
                    let name = names.iter().find(|n| n.0 == package).map(|n| n.1.clone());
                    let name = name.unwrap_or_else(|| full.rsplit('.').next().unwrap_or(full).to_string());
                    let it = describe(&format!(r"{package}\{task}"), "", Source::Store, state == 2, Some(name));
                    out.push(it);
                }
            }
        }
    }
    sort(&mut out);
    out
}

/// (keluarga paket, nama yang ditampilkan) aplikasi Microsoft Store.
fn store_names(h: &Hives) -> Vec<(String, String)> {
    let Ok(root) = (h.user)().open_subkey(PACKAGES) else { return vec![] };
    let name = |full: String| {
        // Nama_versi_arsitektur_bahasa_penerbit menjadi Nama_penerbit.
        let family = format!("{}_{}", full.split('_').next()?, full.rsplit('_').next()?);
        let shown: String = root.open_subkey(&full).ok()?.get_value("DisplayName").ok()?;
        let shown = if shown.starts_with('@') { sys::indirect(&shown)? } else { shown };
        (!shown.is_empty() && !shown.starts_with("ms-resource")).then_some((family, shown))
    };
    root.enum_keys().flatten().filter_map(name).collect()
}

pub fn services(h: &Hives) -> Vec<Item> {
    let mine = noted(h);
    let windows = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase() + "\\";
    let mut out = vec![];
    let Ok(root) = (h.machine)().open_subkey(SERVICES) else { return out };
    for id in root.enum_keys().flatten() {
        let Ok(k) = root.open_subkey(&id) else { continue };
        let kind: u32 = k.get_value("Type").unwrap_or(0);
        let start: u32 = k.get_value("Start").unwrap_or(4);
        const OWN_OR_SHARED: u32 = 0x30;
        let off = start == 3 && mine.contains(&id);
        if kind & OWN_OR_SHARED == 0 || !(start == 2 || off) {
            continue;
        }
        let Ok(path) = k.get_value::<String, _>("ImagePath") else { continue };
        let (program, _) = split_command(&path);
        if program.to_lowercase().starts_with(&windows) {
            continue;
        }
        let shown: String = k.get_value("DisplayName").unwrap_or_default();
        let title = if shown.starts_with('@') { sys::indirect(&shown) } else { Some(shown) };
        let mut it = describe(&id, &program, Source::Service, !off, Some(title.filter(|t| !t.is_empty()).unwrap_or(id.clone())));
        if it.company.to_lowercase().contains("microsoft") && it.advice != Advice::Locked {
            continue;
        }
        if program.to_lowercase().contains(r"\windows defender") {
            (it.advice, it.note) = (Advice::Locked, SECURITY.into());
        }
        out.push(it);
    }
    sort(&mut out);
    out
}

fn sort(v: &mut [Item]) {
    let rank = |a: Advice| match a {
        Advice::Optional => 0,
        Advice::Depends => 1,
        Advice::Unknown => 2,
        Advice::Keep => 3,
        Advice::Locked => 4,
    };
    v.sort_by_key(|i| (!i.on, rank(i.advice), i.title.to_lowercase()));
}

fn noted(h: &Hives) -> HashSet<String> {
    std::fs::read_to_string(&h.notes).unwrap_or_default().lines().map(str::to_string).collect()
}

fn remember(h: &Hives, id: &str, off: bool) -> bool {
    let mut set = noted(h);
    if off {
        set.insert(id.to_string());
    } else {
        set.remove(id);
    }
    if let Some((dir, _)) = h.notes.rsplit_once('\\') {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut all: Vec<String> = set.into_iter().collect();
    all.sort();
    std::fs::write(&h.notes, all.join("\n")).is_ok()
}

/// Nyalakan atau matikan. Berlaku mulai Windows dinyalakan berikutnya; yang sedang berjalan tidak dihentikan.
pub fn set(h: &Hives, item: &Item, on: bool) -> bool {
    if item.advice == Advice::Locked {
        return false;
    }
    match item.source {
        Source::Service => {
            // Catat dulu: tanpa catatan, layanan yang sudah manual tidak akan muncul lagi di daftar.
            (on || remember(h, &item.id, true)) && sys::set_service_auto(&item.id, on) && (!on || remember(h, &item.id, false))
        }
        Source::Store => {
            let key = (h.user)().open_subkey_with_flags(format!(r"{STORE}\{}", item.id), KEY_SET_VALUE);
            key.and_then(|k| k.set_value("State", &if on { 2u32 } else { 1 })).is_ok()
        }
        _ => {
            let Some((machine, part)) = approved_key(item.source) else { return false };
            let mut bytes = vec![if on { 2u8 } else { 3 }, 0, 0, 0];
            bytes.extend(if on { 0 } else { win::now() }.to_le_bytes());
            let Ok((key, _)) = hive(h, machine).create_subkey_with_flags(format!(r"{APPROVED}\{part}"), KEY_SET_VALUE) else { return false };
            key.set_raw_value(&item.id, &RegValue { vtype: REG_BINARY, bytes: bytes.into() }).is_ok()
        }
    }
}

#[test]
fn saran_tidak_salah_kenal() {
    let a = |id: &str, title: &str, company: &str| advise(id, title, company, "").0;
    assert_eq!(a("Preset Manager", "Preset Manager", "Studio"), Advice::Unknown);
    assert_eq!(a("Tool", "Tool", "Northern Technologies"), Advice::Unknown);
    assert_eq!(a("egui", "ESET Security", "ESET"), Advice::Locked);
    assert_eq!(a("Steam", "Steam", "Valve"), Advice::Optional);
    assert_eq!(a("SecurityHealth", "Windows Security notification icon", "Microsoft"), Advice::Locked);
}

#[test]
fn perintah_dipisah() {
    let s = |c: &str| split_command(c);
    assert_eq!(s(r#""C:\A B\x.exe" --diam"#), (r"C:\A B\x.exe".into(), "--diam".into()));
    assert_eq!(s(r"C:\Program Files\A\x.exe /q"), (r"C:\Program Files\A\x.exe".into(), "/q".into()));
    assert_eq!(s(r"MsiExec.exe /I{12}"), ("MsiExec.exe".into(), "/I{12}".into()));
}
