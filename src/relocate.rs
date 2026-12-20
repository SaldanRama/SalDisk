//! Memindahkan folder program ke drive lain tanpa mengubah alamatnya. Isinya disalin dan diperiksa dulu, baru
//! folder lamanya diganti tautan folder (junction) ke tempat baru. Pintasan, registry, dan pembaruan program tetap
//! memakai alamat lama. Setiap langkah bisa dibatalkan, juga bila komputer mati di tengah jalan.

use crate::clean::{self, refused, Progress, Why};
use crate::programs::{self, Program};
use crate::rules::{norm, under, Env};
use crate::startup::{self, Advice, Hives};
use crate::{scan, sys, win};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

/// Folder penampung di drive tujuan. Namanya dikenal pemindai sebagai folder program.
pub const HOME: &str = "SalDisk Programs";
const OLD: &str = ".saldisk-lama";
const NEW: &str = ".saldisk-baru";
/// Ruang yang disisakan di drive tujuan.
pub const SPARE: u64 = 1 << 30;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    /// Sedang dipindahkan; belum tentu selesai.
    Leaving,
    Done,
    /// Sedang dikembalikan.
    Returning,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Moved {
    pub from: String,
    pub to: String,
    pub at: i64,
    stage: Stage,
}

// ---------------------------------------------------------------- catatan

fn file(dir: &str) -> String {
    format!(r"{dir}\pindahan.txt")
}

fn read(dir: &str) -> Vec<Moved> {
    let text = std::fs::read_to_string(file(dir)).unwrap_or_default();
    let one = |l: &str| {
        let p: Vec<&str> = l.split('\t').collect();
        let [stage, at, from, to] = p[..] else { return None };
        let stage = match stage {
            "pindah" => Stage::Leaving,
            "selesai" => Stage::Done,
            "kembali" => Stage::Returning,
            _ => return None,
        };
        Some(Moved { from: from.into(), to: to.into(), at: at.parse().ok()?, stage })
    };
    text.lines().filter_map(one).collect()
}

/// Ganti atau hapus (None) catatan satu folder. Ditulis ke file lain dulu supaya tidak pernah setengah jadi.
fn put(dir: &str, from: &str, entry: Option<Moved>) -> bool {
    let mut all = read(dir);
    all.retain(|m| norm(&m.from) != norm(from));
    all.extend(entry);
    let name = |s| match s {
        Stage::Leaving => "pindah",
        Stage::Done => "selesai",
        Stage::Returning => "kembali",
    };
    let text: String = all.iter().map(|m| format!("{}\t{}\t{}\t{}\n", name(m.stage), m.at, m.from, m.to)).collect();
    let temp = file(dir) + ".baru";
    let save = || {
        std::fs::create_dir_all(dir)?;
        let mut f = std::fs::File::create(&temp)?;
        std::io::Write::write_all(&mut f, text.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&temp, file(dir))
    };
    save().is_ok()
}

/// Program yang sekarang tinggal di drive lain.
pub fn list(dir: &str) -> Vec<Moved> {
    read(dir).into_iter().filter(|m| m.stage == Stage::Done && points(m)).collect()
}

fn points(m: &Moved) -> bool {
    win::junction_target(&m.from).is_some_and(|t| norm(&t) == norm(&m.to))
}

/// Hanya satu SalDisk yang boleh memindahkan program pada satu waktu.
fn lock(dir: &str) -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::create_dir_all(dir).ok()?;
    std::fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(format!(r"{dir}\pindahan.kunci")).ok()
}

/// Folder di bawah `HOME`, satu-satunya tempat yang boleh dihapus oleh modul ini.
fn ours(to: &str) -> bool {
    to.split('\\').rev().nth(1).is_some_and(|h| h.starts_with(HOME))
}

fn drop_copy(to: &str) -> bool {
    let gone = !ours(to) || !win::exists(to) || win::delete_tree(to);
    if let Some((home, _)) = to.rsplit_once('\\').filter(|_| ours(to)) {
        win::remove_empty_dir(home);
    }
    gone
}

/// Bereskan pemindahan yang terputus, misalnya karena listrik padam. Dipanggil saat SalDisk dibuka.
pub fn recover(dir: &str) {
    if !win::exists(&file(dir)) {
        return;
    }
    let Some(_lock) = lock(dir) else { return };
    for m in read(dir) {
        let (old, new) = (format!("{}{OLD}", m.from), format!("{}{NEW}", m.from));
        let real = win::stat(&m.from).is_some_and(|e| !e.is_link());
        match m.stage {
            Stage::Leaving if points(&m) => {
                put(dir, &m.from, Some(Moved { stage: Stage::Done, ..m.clone() }));
                win::delete_tree(&old);
            }
            Stage::Leaving => {
                if win::exists(&old) {
                    // Folder kosong bekas tautan yang belum sempat jadi.
                    win::remove_empty_dir(&m.from);
                    if win::rename(&old, &m.from).is_err() {
                        continue;
                    }
                }
                if win::exists(&m.from) && drop_copy(&m.to) {
                    put(dir, &m.from, None);
                }
            }
            Stage::Returning => {
                if real {
                    if drop_copy(&m.to) {
                        put(dir, &m.from, None);
                    }
                } else if points(&m) || win::make_junction(&m.from, &m.to).is_ok() {
                    win::delete_tree(&new);
                    put(dir, &m.from, Some(Moved { stage: Stage::Done, ..m.clone() }));
                }
            }
            Stage::Done if points(&m) => {
                win::delete_tree(&old);
            }
            // Programnya sudah dicopot atau dipasang ulang. Salinannya tidak disentuh; biar pengguna yang memutuskan.
            Stage::Done => {
                put(dir, &m.from, None);
            }
        }
    }
}

// ---------------------------------------------------------------- syarat

/// Kenapa program ini tidak bisa dipindahkan. None berarti boleh dicoba.
pub fn blocked(p: &Program, others: &[Program], env: &Env, h: &Hives) -> Option<&'static str> {
    let Some(f) = p.folder.as_deref().filter(|f| win::exists(f)) else {
        return Some(t!("Folder pemasangannya tidak diketahui.", "Its install folder is not known."));
    };
    let here = norm(f);
    let title = p.title.to_lowercase();
    let windows = title.contains("microsoft edge") || here.contains(r"\windowsapps\") || under(&here, &norm(&env.windows));
    if windows {
        return Some(t!("Bagian dari Windows, jadi harus tetap di tempatnya.", "Part of Windows, so it has to stay where it is."));
    }
    if programs::caution(p).is_some() {
        return Some(t!("Driver dan komponen bersama harus tetap di drive Windows.", "Drivers and shared components have to stay on the Windows drive."));
    }
    if startup::advise("", &p.title, &p.company, f).0 == Advice::Locked {
        return Some(t!("Program keamanan menolak dipindahkan.", "Security programs refuse to be moved."));
    }
    let me = std::env::current_exe().map(|e| norm(&e.to_string_lossy())).unwrap_or_default();
    if under(&me, &here) {
        return Some(t!("SalDisk sedang berjalan dari folder ini.", "SalDisk is running from this folder."));
    }
    let touches = |d: &String| norm(d) == here || under(&here, &norm(d));
    if env.onedrive.iter().any(touches) {
        return Some(t!("Foldernya berada di OneDrive.", "The folder is inside OneDrive."));
    }
    let common = here.contains(r"\common files\") || here.contains(r"\nvidia corporation\") || under(&here, &norm(&env.program_data));
    if common || programs::shared(p, others, env) {
        return Some(t!("Foldernya dipakai bersama program lain.", "The folder is shared with other programs."));
    }
    if startup::has_service(h, &here) {
        return Some(t!("Memasang layanan yang berjalan sejak Windows menyala, jadi harus tetap di tempatnya.", "Installs a service that starts with Windows, so it has to stay where it is."));
    }
    None
}

pub fn needs_admin(p: &Program, env: &Env) -> bool {
    let Some(here) = p.folder.as_deref().map(norm) else { return false };
    env.program_dirs.iter().chain([&env.program_data]).any(|d| under(&here, &norm(d))) || p.key.0
}

/// Drive yang bisa menampung program: terpasang tetap, NTFS, bukan USB, dan bukan drive asalnya.
pub fn fits(root: &str, from: &str) -> bool {
    let usb = || {
        let disk = sys::disk_of(root);
        disk.is_none() || sys::physical_disks().iter().any(|d| Some(d.number) == disk && d.usb)
    };
    !from.to_lowercase().starts_with(&root.to_lowercase()) && win::drive_type(root) == win::DRIVE_FIXED && win::is_ntfs(root) && !usb()
}

// ---------------------------------------------------------------- menyalin folder

#[derive(PartialEq)]
struct Part {
    /// Path terhadap folder asalnya.
    rel: String,
    dir: bool,
    size: u64,
    written: i64,
}

/// Daftar lengkap isi folder, induk selalu mendahului isinya.
fn survey(root: &str) -> Result<Vec<Part>, Why> {
    let mut out: Vec<Part> = vec![];
    let mut todo = vec![String::new()];
    while let Some(at) = todo.pop() {
        let mut bad = None;
        let full = if at.is_empty() { root.to_string() } else { format!(r"{root}\{at}") };
        let read = win::read_dir(&full, |e| {
            let Some(name) = &e.name else {
                bad = Some(Why::NotAllowed);
                return false;
            };
            // Tautan di dalamnya bisa menunjuk ke mana saja, dan .sys berarti driver.
            let cloud = e.attr & (win::ATTR_RECALL_OPEN | win::ATTR_RECALL_DATA | win::ATTR_OFFLINE) != 0;
            if e.is_link() || cloud {
                bad = Some(Why::HasLinks);
            } else if !e.is_dir() && name.to_lowercase().ends_with(".sys") {
                bad = Some(Why::HasDriver);
            }
            let rel = if at.is_empty() { name.clone() } else { format!(r"{at}\{name}") };
            if e.is_dir() {
                todo.push(rel.clone());
            }
            let (size, written) = if e.is_dir() { (0, 0) } else { (e.size, e.written) };
            out.push(Part { rel, dir: e.is_dir(), size, written });
            bad.is_none()
        });
        if let Some(why) = bad.or(read.err().map(|_| Why::NoAccess)) {
            return Err(why);
        }
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(out)
}

/// Izin akses tanpa tanda "diwarisi", supaya tetap sama di tempat yang induknya berbeda. `own`: hanya yang ditulis khusus.
fn access(path: &str, own: bool) -> Option<(String, bool)> {
    let text = win::read_access(path, false)?;
    let list = text.strip_prefix("D:")?;
    let start = list.find('(').unwrap_or(list.len());
    let alone = list[..start].contains('P');
    let mut out = String::from("D:");
    for ace in list[start..].split_terminator(')') {
        let mut p: Vec<String> = ace.strip_prefix('(')?.split(';').map(str::to_string).collect();
        // Izin bersyarat ditulis dengan kurung bersarang; program biasa tidak memakainya.
        if p.len() != 6 {
            return None;
        }
        let flags: Vec<String> = p[1].as_bytes().chunks(2).map(|c| String::from_utf8_lossy(c).into_owned()).collect();
        let inherited = flags.iter().any(|f| f == "ID");
        if own && inherited {
            continue;
        }
        p[1] = flags.into_iter().filter(|f| f != "ID").collect();
        out += &format!("({})", p.join(";"));
    }
    Some((out, alone))
}

/// Salin seluruh folder ke `to` yang belum ada, dengan izin akses yang sama, lalu cocokkan isinya.
fn copy_tree(from: &str, to: &str, parts: &[Part], p: &Progress) -> Result<(), Why> {
    let full = |base: &str, rel: &str| format!(r"{base}\{rel}");
    let (root_access, _) = access(from, false).ok_or(Why::NoAccess)?;
    std::fs::create_dir(win::long(to)).map_err(|_| Why::NoAccess)?;
    // Dipasang sebelum ada isinya, supaya tidak pernah bisa diubah oleh yang dulu tidak boleh.
    if !win::write_access(to, &root_access, true) {
        return Err(Why::NoAccess);
    }
    for part in parts.iter().filter(|x| x.dir) {
        std::fs::create_dir(win::long(&full(to, &part.rel))).map_err(|_| Why::CopyFailed)?;
    }
    // Antivirus memeriksa setiap file baru, jadi ribuan file kecil jauh lebih cepat bila dikerjakan bersamaan.
    let (next, failed) = (AtomicUsize::new(0), Mutex::new(None));
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some(part) = parts.get(next.fetch_add(1, Relaxed)) {
                    if failed.lock().unwrap().is_some() {
                        return;
                    }
                    if let Err(why) = copy_part(&full(from, &part.rel), &full(to, &part.rel), part, p) {
                        failed.lock().unwrap().get_or_insert(why);
                        return;
                    }
                }
            });
        }
    });
    failed.into_inner().unwrap().map_or(Ok(()), Err)
}

/// Salin satu file, cocokkan isinya, dan samakan izin khususnya. Folder sudah dibuat, tinggal izinnya.
fn copy_part(a: &str, b: &str, part: &Part, p: &Progress) -> Result<(), Why> {
    if p.cancel.load(Relaxed) {
        return Err(Why::Cancelled);
    }
    if !part.dir {
        p.show(a);
        let mut seen = 0;
        let mut count = |n: u64| {
            p.bytes.fetch_add(n.saturating_sub(seen), Relaxed);
            seen = seen.max(n);
            !p.cancel.load(Relaxed)
        };
        win::copy_file(a, b, &mut count).map_err(|e| match refused(e) {
            _ if p.cancel.load(Relaxed) => Why::Cancelled,
            Why::Failed => Why::CopyFailed,
            why => why,
        })?;
        count(part.size);
        win::settle(b);
        if win::stat(b).is_none_or(|e| e.size != part.size) || !scan::same_content(a, b, part.size) {
            return Err(Why::CopyFailed);
        }
        p.done.fetch_add(1, Relaxed);
    }
    let (own, alone) = access(a, true).ok_or(Why::NoAccess)?;
    if (alone || own.len() > 2) && !win::write_access(b, &own, alone) {
        return Err(Why::NoAccess);
    }
    Ok(())
}

fn running(folder: &str) -> bool {
    let here = norm(folder);
    sys::processes().iter().any(|x| sys::process_path(x.pid).is_some_and(|x| under(&norm(&x), &here)))
}

fn prepare(from: &str, room: &str, p: &Progress) -> Result<Vec<Part>, Why> {
    if running(from) {
        return Err(Why::InUse);
    }
    let parts = survey(from)?;
    let total: u64 = parts.iter().map(|x| x.size).sum();
    p.total.store(parts.iter().filter(|x| !x.dir).count() as u64, Relaxed);
    p.size.store(total, Relaxed);
    if win::drive_space(room).1 < total + SPARE {
        return Err(Why::NoRoom);
    }
    Ok(parts)
}

/// Folder penampung di drive tujuan. Izinnya ditiru dari `guard`: Program Files untuk program milik semua pengguna,
/// supaya isinya tidak bisa diganti oleh pengguna biasa.
fn home(root: &str, guard: &str, machine: bool) -> Result<String, Why> {
    let who = std::env::var("USERNAME").unwrap_or_default().replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "");
    let home = if machine { format!("{root}{HOME}") } else { format!("{root}{HOME} ({who})") };
    let (list, _) = access(guard, false).ok_or(Why::NoAccess)?;
    let fresh = std::fs::create_dir(win::long(&home)).is_ok();
    if win::stat(&home).is_none_or(|e| !e.is_dir() || e.is_link()) {
        return Err(Why::NoAccess);
    }
    if machine {
        let trusted = |o: String| ["O:BA", "O:SY"].contains(&o.as_str());
        if !fresh && !win::read_access(&home, true).is_some_and(trusted) {
            return Err(Why::NotAllowed);
        }
        if fresh && !win::write_access(&home, "O:BA", false) {
            return Err(Why::NoAccess);
        }
    }
    if win::write_access(&home, &list, true) { Ok(home) } else { Err(Why::NoAccess) }
}

// ---------------------------------------------------------------- pindah dan kembali

/// Pindahkan folder program `from` ke drive `root`. Bila gagal di langkah mana pun, keadaannya kembali seperti semula.
pub fn relocate(from: &str, root: &str, guard: &str, machine: bool, dir: &str, log: &str, p: &Progress) -> Result<u64, Why> {
    let _lock = lock(dir).ok_or(Why::InUse)?;
    let (_, leaf) = from.rsplit_once('\\').ok_or(Why::NotAllowed)?;
    if win::stat(from).is_none_or(|e| !e.is_dir() || e.is_link()) {
        return Err(Why::Changed);
    }
    let old = format!("{from}{OLD}");
    if win::exists(&old) {
        return Err(Why::Changed);
    }
    let parts = prepare(from, root, p)?;
    let home = home(root, guard, machine)?;
    let to = (1..).map(|n| if n == 1 { format!(r"{home}\{leaf}") } else { format!(r"{home}\{leaf} ({n})") }).find(|t| !win::exists(t)).unwrap();
    let m = Moved { from: from.into(), to: to.clone(), at: win::now(), stage: Stage::Leaving };
    if !put(dir, from, Some(m.clone())) {
        drop_copy(&to);
        return Err(Why::NoAccess);
    }
    let undo = |why: Why| {
        if drop_copy(&to) {
            put(dir, from, None);
        }
        Err(why)
    };
    if let Err(why) = copy_tree(from, &to, &parts, p) {
        return undo(why);
    }
    match survey(from) {
        Ok(now) if now == parts => {}
        _ => return undo(Why::Changed),
    }
    // Mulai di sini singkat dan tidak bisa dibatalkan. Windows menolak mengganti nama bila ada file yang terbuka.
    p.sealed.store(true, Relaxed);
    if p.cancel.load(Relaxed) {
        return undo(Why::Cancelled);
    }
    // Antivirus kadang masih memegang file yang baru dibaca, jadi dicoba beberapa kali.
    let mut left = 10;
    while let Err(e) = win::rename(from, &old) {
        left -= 1;
        if left == 0 {
            return undo(if refused(e) == Why::NoAccess { Why::InUse } else { refused(e) });
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let sound = || parts.iter().filter(|x| !x.dir).take(50).all(|x| win::stat(&format!(r"{from}\{}", x.rel)).is_some_and(|e| e.size == x.size));
    if win::make_junction(from, &to).is_err() || !sound() {
        win::remove_empty_dir(from);
        // Bila nama lamanya pun tidak bisa dikembalikan sekarang, `recover` mencobanya lagi saat SalDisk dibuka.
        return match win::rename(&old, from) {
            Ok(()) => undo(Why::Failed),
            Err(_) => Err(Why::Failed),
        };
    }
    let m = Moved { stage: Stage::Done, ..m };
    put(dir, from, Some(m));
    win::delete_tree(&old);
    let size = parts.iter().map(|x| x.size).sum();
    clean::note(log, clean::MOVED, size, &format!("{from} → {to}"));
    Ok(size)
}

/// Kembalikan program ke folder asalnya.
pub fn bring_back(m: &Moved, dir: &str, log: &str, p: &Progress) -> Result<u64, Why> {
    let _lock = lock(dir).ok_or(Why::InUse)?;
    if !points(m) || !ours(&m.to) {
        return Err(Why::Changed);
    }
    if running(&m.from) {
        return Err(Why::InUse);
    }
    let parent = m.from.rsplit_once('\\').ok_or(Why::NotAllowed)?.0;
    let parts = prepare(&m.to, parent, p)?;
    let new = format!("{}{NEW}", m.from);
    if win::exists(&new) && !win::delete_tree(&new) {
        return Err(Why::NoAccess);
    }
    if let Err(why) = copy_tree(&m.to, &new, &parts, p) {
        win::delete_tree(&new);
        return Err(why);
    }
    p.sealed.store(true, Relaxed);
    if p.cancel.load(Relaxed) || !survey(&m.to).is_ok_and(|now| now == parts) {
        win::delete_tree(&new);
        return Err(if p.cancel.load(Relaxed) { Why::Cancelled } else { Why::Changed });
    }
    put(dir, &m.from, Some(Moved { stage: Stage::Returning, ..m.clone() }));
    let swapped = win::remove_empty_dir(&m.from) && win::rename(&new, &m.from).is_ok();
    if !swapped {
        if points(m) || win::make_junction(&m.from, &m.to).is_ok() {
            put(dir, &m.from, Some(m.clone()));
            win::delete_tree(&new);
        }
        return Err(Why::Failed);
    }
    if drop_copy(&m.to) {
        put(dir, &m.from, None);
    }
    let size = parts.iter().map(|x| x.size).sum();
    clean::note(log, clean::MOVED, size, &format!("{} → {}", m.to, m.from));
    Ok(size)
}

#[cfg(test)]
pub fn pretend(dir: &str, from: &str, to: &str, returning: bool) {
    let stage = if returning { Stage::Returning } else { Stage::Leaving };
    assert!(put(dir, from, Some(Moved { from: from.into(), to: to.into(), at: 1, stage })));
}
