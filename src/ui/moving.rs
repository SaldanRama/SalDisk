//! Memindahkan file dan program ke drive lain: dialog pilihan drive, halaman kemajuan, dan laporannya.

use super::theme::*;
use super::widgets::*;
use super::*;
use crate::relocate::{self, Moved};

/// Drive tujuan yang ditawarkan di dialog.
#[derive(Clone, Default)]
pub struct Room {
    pub root: String,
    pub label: String,
    pub free: u64,
    /// Ruangnya cukup.
    pub fits: bool,
    /// Folder tujuan di drive ini. Kosong bila yang dipindah program, karena tempatnya sudah tetap.
    pub dest: String,
}

/// Yang dikerjakan atas program.
pub enum Carry {
    Away(Box<Program>),
    Back(Box<Program>, Moved),
}

/// Hasil pemeriksaan satu program: alasan tidak bisa dipindah, dan apakah perlu administrator.
pub struct Fate {
    key: (bool, bool, String),
    pub blocked: Option<&'static str>,
    admin: bool,
}

fn letter(path: &str) -> &str {
    path.get(..2).unwrap_or(path)
}

/// True bila file atau folder ini sudah berada di drive itu.
fn on_drive(path: &str, root: &str) -> bool {
    path.to_lowercase().starts_with(&root.to_lowercase())
}

impl App {
    /// Semua drive yang bisa dijadikan tujuan, yang paling lega dulu.
    fn places(&self, need: u64, ok: impl Fn(&str) -> bool) -> Vec<Room> {
        let mut all = self.elsewhere.clone();
        if self.live {
            let roots = win::drive_roots().into_iter().filter(|r| matches!(win::drive_type(r), win::DRIVE_FIXED | win::DRIVE_REMOVABLE));
            all = roots
                .map(|root| {
                    let name = win::volume_label(&root);
                    let name = if name.is_empty() { t!("Disk", "Disk").to_string() } else { name };
                    Room { label: format!("{name} ({})", letter(&root)), root, ..Room::default() }
                })
                .collect();
        }
        all.retain(|t| ok(&t.root));
        for t in &mut all {
            let (total, free) = win::drive_space(&t.root);
            (t.free, t.fits) = (free, total > 0 && free >= need);
        }
        all.sort_by_key(|t| std::cmp::Reverse(t.free));
        all
    }

    /// Dialog pemindahan file yang dicentang.
    pub(super) fn ask_move(&mut self, level: Level) {
        let Some(r) = &self.result else { return };
        let mut picked: Vec<u32> = self.checked.iter().copied().filter(|&i| r.large[i as usize].level == level).collect();
        picked.sort_by_key(|&i| std::cmp::Reverse(r.large[i as usize].size));
        let items: Vec<_> = picked.iter().map(|&i| target(r, &r.large[i as usize], i)).collect();
        let total: u64 = items.iter().map(|t| t.length).sum();
        // Drive yang sudah memuat semua file ini bukan tujuan.
        let mut drives = self.places(total + clean::SPARE, |root| items.iter().any(|t| !on_drive(&t.path, root)));
        if !drives.iter().any(|d| d.fits) {
            let body = if drives.is_empty() {
                t!("SalDisk tidak menemukan drive lain. Sambungkan hard disk eksternal atau flashdisk, lalu coba lagi.", "SalDisk found no other drive. Connect an external hard drive or USB stick, then try again.").to_string()
            } else {
                f!("File yang dipilih butuh {}, dan tidak ada drive lain dengan ruang sebanyak itu.", "The selected files need {}, and no other drive has that much room.", fmt::size(total))
            };
            self.dialog = Some(Dialog::notice(t!("Belum ada tujuan", "Nowhere to move to"), body, pal().coral));
            return;
        }
        for d in &mut drives {
            // Folder yang terakhir dipilih di drive itu, atau satu folder bawaan.
            let last = self.settings.folders.iter().find(|f| on_drive(f, &d.root) && win::exists(f));
            let from = items.iter().find(|t| !on_drive(&t.path, &d.root)).map_or("C", |t| t.path.as_str());
            d.dest = last.cloned().unwrap_or_else(|| clean::moved_home(&d.root, from));
        }
        let mut warnings = vec![];
        if items.iter().any(|t| matches!(rules::kind(&t.path), Kind::VirtualDisk | Kind::Database | Kind::Email | Kind::Project)) {
            warnings.push(t!("Ada disk virtual, proyek, atau data program di antaranya. Programnya perlu ditunjukkan lokasi barunya.", "Some of these are virtual disks, projects or program data. You will need to show the program where they moved.").to_string());
        }
        let cloud = items.iter().filter(|t| self.c.in_onedrive(&t.path)).count();
        if cloud > 0 {
            warnings.push(f!("{cloud} file ada di OneDrive dan akan hilang dari cloud dan perangkat lain, karena pindah ke luar OneDrive.", "{cloud} of these files are in OneDrive and will disappear from the cloud and your other devices, because they move out of it."));
        }
        self.dialog = Some(Dialog {
            title: f!("Pindahkan {}, {}?", "Move {}, {}?", fmt::files(items.len() as u64), fmt::size(total)),
            body: t!("Hanya filenya yang pindah, tanpa folder pembungkusnya. File disalin dan dicocokkan dulu, baru aslinya dihapus. Pintasan dan daftar file terakhir yang menunjuk ke tempat lama tidak ikut berubah.", "Only the files move, without the folders around them. They are copied and checked first, and only then are the originals removed. Shortcuts and recent-file lists keep pointing to the old place.").into(),
            warnings,
            ok: t!("Pindahkan", "Move"),
            color: pal().blue,
            drive: drives.iter().position(|d| d.fits).unwrap_or(0),
            drives,
            action: Some(Action::MoveFiles),
            items,
            ..Dialog::blank()
        });
    }

    /// Buka jendela pilih folder milik Windows. Di thread sendiri, supaya jendela SalDisk tetap digambar.
    pub(super) fn pick_folder(&mut self, ctx: &egui::Context) {
        let Some(t) = self.dialog.as_ref().and_then(|d| d.drives.get(d.drive)) else { return };
        if !self.live || self.picking.is_some() {
            return;
        }
        let start = if win::exists(&t.dest) { t.dest.clone() } else { t.root.clone() };
        let (tx, rx) = channel();
        let (window, title, ctx) = (self.window, t!("Pilih folder tujuan", "Choose the target folder"), ctx.clone());
        std::thread::spawn(move || {
            let _com = win::Com::new();
            let _ = tx.send(win::pick_folder(window, &start, title));
            ctx.request_repaint();
        });
        self.picking = Some(rx);
    }

    pub(super) fn poll_picking(&mut self) {
        match self.picking.as_ref().map(|rx| rx.try_recv()) {
            None | Some(Err(TryRecvError::Empty)) => {}
            Some(out) => {
                self.picking = None;
                if let Ok(Some(path)) = out {
                    self.picked(&path);
                }
            }
        }
    }

    /// Pakai folder pilihan pengguna sebagai tujuan, atau jelaskan kenapa tidak bisa.
    pub fn picked(&mut self, path: &str) {
        let Some(d) = &mut self.dialog else { return };
        let at = d.drives.iter().position(|t| on_drive(path, &t.root));
        let problem = match at {
            None => t!("Folder itu tidak berada di drive tujuan di atas. Pilih folder di salah satu drive itu.", "That folder is not on a target drive above. Choose a folder on one of those drives."),
            Some(i) if !d.drives[i].fits => t!("Drive folder itu tidak punya cukup ruang.", "The drive of that folder does not have enough room."),
            _ if self.c.resolve(path).place.protected() => t!("Folder itu milik Windows atau sebuah program. Pilih folder lain.", "That folder belongs to Windows or a program. Choose another one."),
            _ if Cleaner::new(&self.c, None).behind_link(path.trim_end_matches('\\')) => t!("Folder itu tautan ke tempat lain. Pilih folder aslinya.", "That folder is a link to another place. Choose the real folder."),
            _ if !win::can_write(path) => t!("Windows tidak mengizinkan menyimpan file di folder itu. Pilih folder lain.", "Windows does not allow saving files in that folder. Choose another one."),
            Some(i) => {
                d.drive = i;
                d.drives[i].dest = path.into();
                ""
            }
        };
        d.problem = problem;
    }

    /// Apakah program ini bisa dipindah. Memeriksa daftar layanan Windows, jadi hasilnya disimpan.
    pub(super) fn fate(&mut self, p: &Program) -> &Fate {
        if self.fate.as_ref().is_none_or(|f| f.key != p.key) {
            let env = &self.c.env;
            let blocked = relocate::blocked(p, &self.perf.programs, env, &self.perf.hives);
            self.fate = Some(Fate { key: p.key.clone(), blocked, admin: relocate::needs_admin(p, env) });
        }
        self.fate.as_ref().unwrap()
    }

    fn ask_admin(&mut self) {
        let body = t!("Program ini dipasang untuk semua pengguna, jadi Windows meminta izin administrator untuk memindahkannya. SalDisk akan dibuka ulang, lalu pilih programnya sekali lagi.", "This program is installed for all users, so Windows asks for administrator permission to move it. SalDisk will reopen; then pick the program again.");
        self.dialog = Some(Dialog {
            title: t!("Perlu izin administrator", "Administrator permission needed").into(),
            body: body.into(),
            ok: t!("Buka ulang", "Reopen"),
            action: Some(Action::Elevate),
            ..Dialog::blank()
        });
    }

    pub(super) fn ask_relocate(&mut self, p: Program) {
        let Some(from) = p.folder.clone() else { return };
        if self.fate(&p).admin && !self.admin && self.live {
            return self.ask_admin();
        }
        let live = self.live;
        let drives = self.places(p.size + relocate::SPARE, |root| !live || relocate::fits(root, &from));
        if !drives.iter().any(|d| d.fits) {
            let body = if drives.is_empty() {
                t!("Program hanya bisa dipindah ke drive yang terpasang tetap di komputer dan berformat NTFS. SalDisk tidak menemukannya.", "Programs can only move to a drive that is built into the computer and formatted as NTFS. SalDisk found none.").to_string()
            } else {
                f!("Program ini butuh {}, dan tidak ada drive lain dengan ruang sebanyak itu.", "This program needs {}, and no other drive has that much room.", fmt::size(p.size))
            };
            self.dialog = Some(Dialog::notice(t!("Belum ada tujuan", "Nowhere to move to"), body, pal().coral));
            return;
        }
        let here = letter(&from);
        self.dialog = Some(Dialog {
            title: f!("Pindahkan {}?", "Move {}?", p.title),
            body: f!("Isi folder program disalin dan dicocokkan, lalu alamat lamanya di {here} diarahkan ke tempat baru. Pintasan, pengaturan, dan pembaruan tetap memakai alamat yang sama. Bila ada masalah, tekan Kembalikan di halaman ini.", "The program folder is copied and checked, then its old address on {here} points to the new place. Shortcuts, settings and updates keep using the same address. If anything goes wrong, press Move back on this page."),
            warnings: vec![t!("Tutup programnya dulu. Jangan lepas atau format drive tujuan selama program ini tinggal di sana.", "Close the program first. Do not remove or format the target drive while the program lives there.").into()],
            ok: t!("Pindahkan", "Move"),
            color: pal().blue,
            drive: drives.iter().position(|d| d.fits).unwrap_or(0),
            drives,
            action: Some(Action::Carry(Carry::Away(Box::new(p)))),
            ..Dialog::blank()
        });
    }

    pub(super) fn ask_return(&mut self, p: Program, m: Moved) {
        if self.fate(&p).admin && !self.admin && self.live {
            return self.ask_admin();
        }
        self.dialog = Some(Dialog {
            title: f!("Kembalikan {} ke {}?", "Move {} back to {}?", p.title, letter(&m.from)),
            body: f!("Isi folder program disalin kembali ke tempat asalnya dan dicocokkan, lalu salinan di {} dihapus.", "The program folder is copied back to its original place and checked, then the copy on {} is removed.", letter(&m.to)),
            warnings: vec![t!("Tutup programnya dulu.", "Close the program first.").into()],
            ok: t!("Kembalikan", "Move back"),
            color: pal().blue,
            action: Some(Action::Carry(Carry::Back(Box::new(p), m))),
            ..Dialog::blank()
        });
    }

    pub(super) fn start_move(&mut self, ctx: &egui::Context, mut items: Vec<Target>, to: Room) {
        items.retain(|t| !on_drive(&t.path, &to.root));
        // Pilihan ini ditawarkan lagi lain kali.
        self.settings.folders.retain(|f| !on_drive(f, &to.root));
        self.settings.folders.push(to.dest.clone());
        self.save_settings();
        self.start_clean(ctx, items, vec![], How::Move(to.dest));
    }

    pub(super) fn start_carry(&mut self, ctx: &egui::Context, what: Carry, root: Option<String>) {
        let progress = Arc::new(clean::Progress::default());
        let (tx, rx) = channel();
        let (p, dir, log) = (progress.clone(), self.home.clone(), self.log_path.clone());
        let env = &self.c.env;
        let (from, to, machine) = match (&what, root) {
            (Carry::Away(x), Some(root)) => (x.folder.clone().unwrap_or_default(), root, relocate::needs_admin(x, env)),
            (Carry::Back(_, m), _) => (m.to.clone(), m.from.clone(), false),
            _ => return,
        };
        // Izin folder penampungnya ditiru dari folder yang setara di Windows.
        let guard = if machine { env.program_dirs.first().cloned().unwrap_or_default() } else { env.local.clone() };
        let (a, b, repaint) = (from.clone(), to.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (title, back) = match &what {
                Carry::Away(x) => (x.title.clone(), false),
                Carry::Back(x, _) => (x.title.clone(), true),
            };
            let out = match &what {
                Carry::Away(_) => relocate::relocate(&a, &b, &guard, machine, &dir, &log, &p),
                Carry::Back(_, m) => relocate::bring_back(m, &dir, &log, &p),
            };
            let _ = tx.send(carried(&title, back, out, letter(&a), letter(&b)));
            repaint.request_repaint();
        });
        self.started = Instant::now();
        self.seen = 0.0;
        self.job = Some(Job::Carry { progress, rx, from, to });
    }

    /// Halaman kemajuan pemindahan: file beterbangan dari drive asal ke drive tujuan.
    pub(super) fn page_moving(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        let current = |p: &clean::Progress| p.current.lock().map(|c| c.clone()).unwrap_or_default();
        let (progress, from, to) = match &self.job {
            Some(Job::Clean { progress, how: How::Move(dest), .. }) => (progress.clone(), current(progress), dest.clone()),
            Some(Job::Carry { progress, from, to, .. }) => (progress.clone(), from.clone(), to.clone()),
            _ => return,
        };
        let (done, total) = (progress.done.load(Relaxed), progress.total.load(Relaxed));
        let (bytes, size) = (progress.bytes.load(Relaxed), progress.size.load(Relaxed));
        let fraction = (bytes as f32 / size.max(1) as f32).min(1.0);
        let sealed = progress.sealed.load(Relaxed);
        self.seen = if self.animate { self.seen + (fraction - self.seen) * 0.10 } else { fraction };

        let p = ui.painter().clone();
        let c = pos2(full.center().x, full.top() + (full.height() * 0.40).max(220.0));
        let reach = (full.width() * 0.33).min(290.0);
        let (a, b) = (c - vec2(reach, 0.0), c + vec2(reach, 0.0));
        let time = if self.animate { self.started.elapsed().as_secs_f32() } else { 0.0 };
        let looks: Vec<_> = stage::looks(0);
        stage::fly(&p, a - vec2(0.0, 54.0), b - vec2(0.0, 54.0), time, &looks, self.animate);
        let used = |path: &str| {
            let d = self.drives.iter().find(|d| on_drive(path, &d.root));
            d.map_or(0.0, |d| 1.0 - d.free as f32 / d.total.max(1) as f32)
        };
        stage::drive_mark(&p, a, letter(&from), used(&from), pal().steel);
        stage::drive_mark(&p, b, letter(&to), used(&to), pal().blue);
        center(&p, c - vec2(0.0, 6.0), &format!("{}%", (self.seen * 100.0) as u32), display(40.0), pal().ink);
        meter(&p, Rect::from_center_size(c + vec2(0.0, 32.0), vec2((reach - 90.0) * 1.5, 8.0)), self.seen, pal().blue);

        let mut y = c.y + 116.0;
        let title = if sealed { t!("Menyelesaikan…", "Finishing up…").to_string() } else { f!("Memindahkan ke {}", "Moving to {}", letter(&to)) };
        center(&p, pos2(c.x, y), &title, display(24.0), pal().ink);
        y += 32.0;
        let counts = if size == 0 {
            t!("Memeriksa isinya…", "Checking the contents…").into()
        } else {
            f!("{} dari {}, {} dari {}", "{} of {}, {} of {}", fmt::count(done), fmt::files(total), fmt::size(bytes), fmt::size(size))
        };
        center(&p, pos2(c.x, y), &counts, text(15.0), pal().ink);
        y += 25.0;
        let g = elide(&p, &current(&progress), text(12.5), pal().muted, 620.0);
        p.galley(pos2(c.x, y) - g.size() / 2.0, g, pal().muted);
        let slot = Rect::from_center_size(pos2(c.x, y + 44.0), vec2(126.0, 38.0));
        if button(ui, slot, "batalkan", Some(icon::CLOSE), t!("Batalkan", "Cancel"), Look::Ghost, !sealed).clicked() {
            self.cancel();
        }
    }
}

/// Laporan setelah memindahkan atau mengembalikan program.
fn carried(title: &str, back: bool, out: Result<u64, Why>, from: &str, to: &str) -> Dialog {
    match out {
        Ok(size) if back => {
            let body = f!("{} kembali ke {to}. Programnya siap dipakai seperti semula.", "{} went back to {to}. The program is ready to use as before.", fmt::size(size));
            Dialog::notice(&f!("{title} sudah kembali", "{title} is back"), body, pal().mint)
        }
        Ok(size) => {
            let body = f!("{} di {from} sekarang kosong lagi. Buka programnya lewat pintasan yang biasa untuk memastikan semuanya berjalan. Bila ada masalah, tekan Kembalikan.", "{} on {from} is free again. Open the program from its usual shortcut to make sure everything works. If not, press Move back.", fmt::size(size));
            Dialog::notice(&f!("{title} sudah dipindahkan", "{title} was moved"), body, pal().mint)
        }
        Err(Why::Cancelled) => {
            let body = f!("{title} tetap di tempatnya dan tidak berubah.", "{title} stays where it was, unchanged.");
            Dialog::notice(t!("Pemindahan dibatalkan", "Move cancelled"), body, pal().amber)
        }
        Err(why) => {
            let hint = match why {
                Why::InUse => t!(" Tutup programnya, termasuk ikonnya di dekat jam, lalu coba lagi.", " Close the program, including its icon near the clock, then try again."),
                _ => "",
            };
            let body = f!("{title}: {why}. Programnya tetap seperti semula.{hint}", "{title}: {why}. The program is unchanged.{hint}");
            Dialog::notice(t!("Tidak jadi dipindahkan", "Not moved"), body, pal().coral)
        }
    }
}

/// Laporan setelah memindahkan file, dengan tombol ke folder barunya.
pub fn moved_report(mut d: Dialog, r: &Report, dest: &str, stopped: bool) -> Dialog {
    if r.gone.is_empty() {
        d.title = t!("Tidak ada file yang dipindahkan", "No files were moved").into();
        return d;
    }
    d.title = f!("{} dipindahkan ke {}", "{} moved to {}", fmt::files(r.gone.len() as u64), letter(dest));
    d.body = f!("Tempat barunya {dest}. {} di drive asal sekarang kosong lagi.", "The new place is {dest}. {} on the original drive is free again.", fmt::size(r.bytes));
    if stopped {
        d.body += t!(" Dihentikan sebelum selesai; file yang belum dipindah tetap di tempatnya.", " Stopped before it finished; files not yet moved stay where they were.");
    }
    (d.ok, d.no) = (t!("Buka folder", "Open folder"), t!("Selesai", "Done"));
    d.action = Some(Action::Reveal(dest.into()));
    d
}
