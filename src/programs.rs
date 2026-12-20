//! Daftar program terpasang, uninstaller-nya, dan folder yang tertinggal. Program dihapus oleh uninstaller
//! miliknya sendiri; SalDisk hanya membereskan folder sisa, dan selalu lewat Recycle Bin.

use crate::clean::Why;
use crate::rules::{norm, under, Env};
use crate::startup::{split_command, Hives};
use crate::{clean, sys, win};
use std::collections::HashMap;
use winreg::enums::KEY_READ;
use winreg::RegKey;

#[derive(Clone, PartialEq)]
pub struct Program {
    /// (milik semua pengguna, 32-bit, nama kunci).
    pub key: (bool, bool, String),
    pub title: String,
    pub company: String,
    pub version: String,
    pub folder: Option<String>,
    pub size: u64,
    pub command: String,
    /// Terakhir dibuka menurut catatan Windows. None bila tidak tercatat.
    pub opened: Option<i64>,
}

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
const USER_ASSIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist";

fn root(h: &Hives, machine: bool, wow: bool) -> Option<RegKey> {
    let hive = if machine { (h.machine)() } else { (h.user)() };
    hive.open_subkey_with_flags(if wow { UNINSTALL32 } else { UNINSTALL }, KEY_READ).ok()
}

pub fn still_there(h: &Hives, p: &Program) -> bool {
    root(h, p.key.0, p.key.1).is_some_and(|r| r.open_subkey(&p.key.2).is_ok_and(|k| k.get_raw_value("UninstallString").is_ok()))
}

pub fn list(h: &Hives) -> Vec<Program> {
    let opened = last_opened(h);
    let mut out: Vec<Program> = vec![];
    for (machine, wow) in [(true, false), (true, true), (false, false)] {
        let Some(r) = root(h, machine, wow) else { continue };
        for name in r.enum_keys().flatten() {
            let Ok(k) = r.open_subkey(&name) else { continue };
            let get = |v: &str| k.get_value::<String, _>(v).unwrap_or_default().trim_matches(['\0', ' ']).to_string();
            let (title, command) = (get("DisplayName"), get("UninstallString"));
            let hidden = k.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1;
            // Entri yang menempel pada program lain, misalnya pembaruan.
            if title.is_empty() || command.is_empty() || hidden || !get("ParentKeyName").is_empty() {
                continue;
            }
            let folder = home(&title, &get("InstallLocation"), &[get("DisplayIcon"), command.clone()]);
            let p = Program {
                key: (machine, wow, name),
                company: get("Publisher"),
                version: get("DisplayVersion"),
                folder,
                size: k.get_value::<u32, _>("EstimatedSize").unwrap_or(0) as u64 * 1024,
                command,
                opened: None,
                title,
            };
            if !out.iter().any(|o| o.title == p.title && o.version == p.version && o.command == p.command) {
                out.push(p);
            }
        }
    }
    for i in 0..out.len() {
        let Some(f) = out[i].folder.as_deref().map(norm) else { continue };
        // Folder yang dipakai beberapa program tidak bisa memberi tahu program mana yang dibuka.
        let shared = out.iter().enumerate().any(|(n, o)| n != i && o.folder.as_deref().map(norm).is_some_and(|o| o == f || under(&o, &f)));
        if !shared {
            out[i].opened = opened.iter().filter(|o| under(o.0, &f)).map(|o| *o.1).max();
        }
    }
    out
}

/// Folder milik program: dari catatannya, atau dari letak uninstaller bila nama foldernya cocok.
fn home(title: &str, location: &str, hints: &[String]) -> Option<String> {
    let name = plain(title);
    let place = location.replace('/', "\\");
    let place = place.trim_matches(['"', ' ']).trim_end_matches('\\');
    if place.len() > 3 && place.as_bytes()[1] == b':' {
        let mut own = None;
        let _ = win::read_dir(place, |e| {
            own = e.name.clone().filter(|n| e.is_dir() && plain(n) == name);
            own.is_none()
        });
        return Some(own.map_or(place.to_string(), |o| format!(r"{place}\{o}")));
    }
    hints.iter().find_map(|h| {
        let dir = split_command(h).0.rsplit_once('\\')?.0.to_string();
        let last = plain(dir.rsplit('\\').next()?);
        (dir.contains(":\\") && last.len() >= 4 && (name.starts_with(&last) || last.starts_with(&name))).then_some(dir)
    })
}

/// Path program (huruf kecil) dan kapan terakhir dibuka, dari catatan Explorer milik pengguna ini.
fn last_opened(h: &Hives) -> HashMap<String, i64> {
    let mut out = HashMap::new();
    let Ok(root) = (h.user)().open_subkey(USER_ASSIST) else { return out };
    for id in root.enum_keys().flatten() {
        let Ok(k) = root.open_subkey(format!(r"{id}\Count")) else { continue };
        for (name, v) in k.enum_values().flatten() {
            let Some(t) = v.bytes.get(60..68).map(|b| i64::from_le_bytes(b.try_into().unwrap())).filter(|t| *t > 0) else { continue };
            let mut plain = known_prefix(&rot13(&name));
            if plain.to_lowercase().ends_with(".lnk") {
                let Some(target) = win::shortcut_target(&plain) else { continue };
                plain = target;
            }
            let e = out.entry(norm(&plain)).or_insert(t);
            *e = (*e).max(t);
        }
    }
    out
}

fn rot13(s: &str) -> String {
    let turn = |c: char, a: u8| (((c as u8 - a + 13) % 26) + a) as char;
    s.chars()
        .map(|c| match c {
            'a'..='z' => turn(c, b'a'),
            'A'..='Z' => turn(c, b'A'),
            _ => c,
        })
        .collect()
}

/// Explorer menulis folder program sebagai kode.
fn known_prefix(s: &str) -> String {
    let menu = r"\Microsoft\Windows\Start Menu\Programs";
    let (var, more) = match s.get(..38) {
        Some("{6D809377-6AF0-444B-8957-A3773F02200E}") => ("ProgramW6432", ""),
        Some("{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}") => ("ProgramFiles(x86)", ""),
        Some("{0139D44E-6AFE-49F2-8690-3DAFCAE6FFB8}") => ("ProgramData", menu),
        Some("{A77F5D77-2E2B-44C3-A6A2-ABA601054A51}") => ("APPDATA", menu),
        _ => return s.to_string(),
    };
    std::env::var(var).unwrap_or_default() + more + &s[38..]
}

/// (program, argumen) untuk membuka uninstaller. Err bila file uninstaller-nya sudah tidak ada.
pub fn uninstaller(p: &Program) -> Result<(String, String), ()> {
    let (exe, args) = split_command(&p.command);
    let name = exe.rsplit('\\').next().unwrap_or(&exe).to_lowercase();
    if name == "msiexec.exe" || name == "msiexec" {
        // Banyak paket mencatat /I (ubah atau pasang ulang); yang diminta di sini adalah menghapus.
        let code = args.find('{').and_then(|a| args[a..].find('}').map(|b| &args[a..=a + b]));
        return code.map(|c| ("msiexec.exe".to_string(), format!("/X{c}"))).ok_or(());
    }
    if exe.contains('\\') && win::missing(&exe) {
        return Err(());
    }
    Ok((exe, args))
}

/// Peringatan untuk komponen yang biasanya dipakai program lain.
pub fn caution(p: &Program) -> Option<&'static str> {
    let t = p.title.to_lowercase();
    let shared = ["visual c++", "redistributable", "runtime", ".net", "directx", "physx", "webview2", "vulkan", "openal"];
    let driver = ["driver", "chipset", "graphics", "realtek", "synaptics", "elan ", "bluetooth", "firmware"];
    if shared.iter().any(|s| t.contains(s)) {
        Some(t!("Komponen ini dipakai program lain. Mencopotnya bisa membuat program atau game lain gagal dibuka.", "Other programs use this component. Removing it can stop other programs or games from opening."))
    } else if driver.iter().any(|s| t.contains(s)) {
        Some(t!("Kemungkinan bagian dari driver. Perangkat terkait bisa berhenti berfungsi bila dicopot.", "Probably part of a driver. The related device may stop working if you remove it."))
    } else {
        None
    }
}

// ---------------------------------------------------------------- folder sisa

#[derive(Clone, PartialEq, Debug)]
pub struct Leftover {
    pub path: String,
    pub size: u64,
    /// Berisi pengaturan atau data pengguna, bukan file program.
    pub data: bool,
}

/// Nama program tanpa versi dan keterangan dalam kurung, hanya huruf dan angka.
fn plain(title: &str) -> String {
    let t = title.split(" (").next().unwrap_or(title);
    let words = t.split_whitespace().filter(|w| !(w.contains('.') && w.trim_start_matches(['v', 'V']).chars().all(|c| c.is_ascii_digit() || c == '.')));
    words.flat_map(|w| w.chars()).filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Nama yang dipakai bersama oleh banyak program.
const SHARED: [&str; 18] = [
    "microsoft", "windows", "google", "adobe", "autodesk", "commonfiles", "intel", "nvidia", "packages", "programs", "temp", "mozilla", "apple",
    "lenovo", "data", "apps", "games", "software",
];

/// Folder yang namanya persis nama program yang baru dihapus, dan tidak dipakai program lain.
pub fn leftovers(p: &Program, others: &[Program], env: &Env) -> Vec<Leftover> {
    let name = plain(&p.title);
    if name.len() < 4 || SHARED.contains(&name.as_str()) || others.iter().any(|o| plain(&o.title) == name) {
        return vec![];
    }
    let company = plain(&p.company);
    let local_programs = format!(r"{}\Programs", env.local);
    let mut bases: Vec<(String, bool)> = env.program_dirs.iter().chain([&local_programs]).map(|d| (d.clone(), false)).collect();
    bases.extend([&env.program_data, &env.local, &env.roaming, &env.local_low].map(|d| (d.clone(), true)));

    let mut found: Vec<(String, bool)> = vec![];
    let folders = |dir: &str| {
        let mut v = vec![];
        let _ = win::read_dir(dir, |e| {
            if e.is_dir() && !e.is_link() {
                v.extend(e.name);
            }
            true
        });
        v
    };
    for (base, data) in &bases {
        for f in folders(base) {
            if plain(&f) == name {
                found.push((format!(r"{base}\{f}"), *data));
            } else if company.len() >= 4 && plain(&f) == company {
                let inside = folders(&format!(r"{base}\{f}")).into_iter().filter(|g| plain(g) == name);
                found.extend(inside.map(|g| (format!(r"{base}\{f}\{g}"), *data)));
            }
        }
    }
    if let Some(f) = p.folder.as_ref().filter(|f| f.rsplit('\\').next().is_some_and(|n| plain(n) == name)) {
        found.push((f.clone(), false));
    }
    let mut out: Vec<Leftover> = vec![];
    for (path, data) in found {
        // Di luar Program Files bisa ada karya pengguna, misalnya situs di C:\xampp\htdocs.
        let data = data || !env.program_dirs.iter().chain([&local_programs]).any(|d| under(&norm(&path), &norm(d)));
        if allowed(&path, others, env) && !out.iter().any(|o| norm(&o.path) == norm(&path)) {
            out.push(Leftover { size: folder_size(&path), path, data });
        }
    }
    out
}

/// Penjaga terakhir: bukan folder Windows, bukan folder pribadi atau induknya, dan tidak menyentuh program lain.
fn allowed(path: &str, others: &[Program], env: &Env) -> bool {
    let p = norm(path);
    if p.split('\\').count() < 2 || p.len() < 5 || win::stat(path).is_none_or(|e| !e.is_dir() || e.is_link()) {
        return false;
    }
    let touches = |other: &str| !other.is_empty() && (under(&norm(other), &p) || under(&p, &norm(other)));
    let inside = |other: &str| !other.is_empty() && under(&norm(other), &p);
    let system = [&env.profile, &env.local, &env.roaming, &env.local_low, &env.program_data, &env.users];
    let personal = env.personal.iter().chain(&env.onedrive);
    !touches(&env.windows)
        && !system.into_iter().chain(&env.program_dirs).any(|d| inside(d))
        && !personal.into_iter().any(|d| touches(d))
        && !others.iter().filter_map(|o| o.folder.as_deref()).any(touches)
}

/// Ukuran sebenarnya folder pemasangan. None bila foldernya bukan milik satu program saja.
pub fn measured(p: &Program, others: &[Program], env: &Env) -> Option<u64> {
    (!shared(p, others, env)).then(|| p.folder.as_deref().map(folder_size)).flatten()
}

/// True bila folder pemasangannya bukan milik program ini saja, atau tidak ada.
pub fn shared(p: &Program, others: &[Program], env: &Env) -> bool {
    let Some(f) = &p.folder else { return true };
    let here = norm(f);
    let shares = |o: &Program| o.key != p.key && o.folder.as_ref().is_some_and(|o| under(&norm(o), &here));
    let system = [&env.windows, &env.profile, &env.local, &env.roaming, &env.program_data].into_iter().chain(&env.program_dirs).chain(&env.personal);
    let too_wide = system.into_iter().any(|d| norm(d) == here || under(&norm(d), &here)) || under(&here, &norm(&env.windows));
    too_wide || others.iter().any(shares) || !win::exists(f)
}

fn folder_size(dir: &str) -> u64 {
    let (mut sum, mut subs) = (0, vec![]);
    let _ = win::read_dir(dir, |e| {
        if e.is_dir() && !e.is_link() {
            subs.extend(e.name);
        } else if !e.is_dir() {
            sum += e.size;
        }
        true
    });
    sum + subs.iter().map(|s| folder_size(&format!(r"{dir}\{s}"))).sum::<u64>()
}

/// Pindahkan folder sisa ke Recycle Bin. Semua syarat diperiksa ulang dari nol. Err berisi alasannya.
pub fn recycle(l: &Leftover, p: &Program, h: &Hives, env: &Env, log: &str) -> Result<(), Why> {
    if still_there(h, p) {
        return Err(Why::StillInstalled);
    }
    let others = list(h);
    if !leftovers(p, &others, env).iter().any(|x| x.path == l.path) {
        return Err(Why::Changed);
    }
    let here = norm(&l.path);
    if sys::processes().iter().any(|x| sys::process_path(x.pid).is_some_and(|x| under(&norm(&x), &here))) {
        return Err(Why::InUse);
    }
    if l.path.encode_utf16().count() >= 259 {
        return Err(Why::TooLong);
    }
    let size = folder_size(&l.path);
    if size > win::recycle_bin_room(&l.path[..3]) {
        return Err(Why::BinFull);
    }
    let _com = win::Com::new();
    win::send_to_recycle_bin(std::slice::from_ref(&l.path));
    if win::exists(&l.path) {
        return Err(Why::NoAccess);
    }
    clean::note(log, "Recycle Bin", size, &l.path);
    Ok(())
}

#[test]
fn nama_program_disederhanakan() {
    assert_eq!(plain("Mozilla Firefox (x64 en-US)"), "mozillafirefox");
    assert_eq!(plain("Blender 4.2.1"), "blender");
    assert_eq!(plain("AutoCAD 2024"), "autocad2024");
    assert_eq!(rot13("Cebtenz.rkr"), "Program.exe");
}
