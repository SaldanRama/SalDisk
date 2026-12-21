//! Keadaan aplikasi, pekerjaan latar belakang, dan kerangka jendela. Isi tiap halaman ada di `pages.rs`.

mod growing;
mod intro;
mod motion;
mod moving;
#[cfg(test)]
pub use moving::Room;
mod pages;
mod perf;
mod preview;
mod stage;
pub mod theme;
pub mod updating;
mod widgets;

use crate::clean::{self, target, Why, Cleaner, Report, Target};
use crate::rules::{self, Classifier, Env, Kind, Level, Rule};
use crate::scan::{self, FileItem, ScanResult, Tree};
use crate::monitor::AppLoad;
use crate::programs::{Leftover, Program};
use crate::startup::{self, Hives};
use crate::settings::{Settings, Theme};
use crate::{fmt, growth, lang, relocate, update, win};
use eframe::egui::{self, pos2, vec2, Color32, Key, Rect, Stroke, Ui, ViewportCommand};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use motion::*;
use theme::*;
use widgets::*;

/// Argumen untuk langsung membuka halaman Startup, dipakai saat beralih ke mode administrator.
pub const OPEN_STARTUP: &str = "--startup";
pub const OPEN_PROGRAMS: &str = "--programs";

const FRAME: Duration = Duration::from_millis(15);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Overview,
    Safe,
    Files(Level),
    Map,
    Growth,
    History,
    Startup,
    Monitor,
    Programs,
    Health,
    Schedule,
    Settings,
}

impl Page {
    /// Halaman yang tidak memerlukan hasil pindai.
    fn standalone(self) -> bool {
        use Page::*;
        matches!(self, History | Startup | Monitor | Programs | Health | Schedule | Settings)
    }
}

pub struct Drive {
    pub root: String,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub on: bool,
}

/// Satu kelompok di halaman Aman dihapus. `rule` None berarti Recycle Bin.
pub struct Group {
    pub rule: Option<Rule>,
    pub bytes: u64,
    pub items: u64,
    pub on: bool,
    pub warning: Option<String>,
    /// (path, nama singkat, ukuran), terbesar dulu.
    pub folders: Vec<(String, String, u64)>,
}

impl Group {
    pub fn title(&self) -> &'static str {
        self.rule.map_or("Recycle Bin", |r| r.info().title)
    }
    pub fn what(&self) -> &'static str {
        self.rule.map_or(t!("File yang sudah Anda hapus, tetapi masih memakan ruang.", "Files you already deleted that still take up space."), |r| r.info().what)
    }
    pub fn effect(&self) -> &'static str {
        self.rule.map_or(
            t!("Isinya hilang permanen dan tidak bisa dikembalikan. Periksa dulu isinya lewat ikon Recycle Bin di desktop.", "The contents are gone for good. Check them first through the Recycle Bin icon on the desktop."),
            |r| r.info().effect,
        )
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Sort {
    Name,
    Size,
    Touched,
    Reason,
}

#[derive(Default)]
pub struct Totals {
    pub safe: u64,
    pub unused: u64,
    pub review: u64,
    pub locked: u64,
    /// File pribadi besar menurut jenisnya, terbesar dulu.
    pub kinds: Vec<(Kind, u64, u32)>,
}

pub struct Table {
    pub rows: Vec<u32>,
    pub min: u64,
    pub query: String,
    pub sort: Sort,
    pub down: bool,
    pub selected: Option<u32>,
    stale: bool,
}

pub struct LogLine {
    pub date: String,
    pub how: String,
    pub size: u64,
    pub path: String,
}

/// Yang dijalankan bila dialog disetujui. Sasarannya dibawa serta, jadi yang dikerjakan persis yang disetujui.
pub enum Action {
    Clean,
    Recycle(Level),
    MoveFiles,
    Carry(moving::Carry),
    /// Buka sebuah folder di Explorer.
    Reveal(String),
    Elevate,
    Flip(Box<startup::Item>),
    Close(Box<AppLoad>),
    Kill(Box<AppLoad>),
    Uninstall(Box<Program>),
    Leftovers(Box<Program>, Vec<Leftover>),
    Update(Box<update::Release>),
    /// Buka sebuah halaman web.
    Visit(String),
}

pub struct Dialog {
    pub title: String,
    pub list: Vec<String>,
    /// Baris dengan kotak centang, untuk memilih sebagian.
    pub choices: Vec<(String, bool)>,
    pub body: String,
    pub warnings: Vec<String>,
    /// Drive tujuan yang bisa dipilih, dan yang sedang dipilih.
    pub drives: Vec<moving::Room>,
    pub drive: usize,
    /// Kenapa folder yang baru dipilih tidak bisa dipakai.
    pub problem: &'static str,
    pub ok: &'static str,
    /// Tulisan tombol yang tidak melakukan apa-apa.
    pub no: &'static str,
    pub color: Color32,
    /// None: hanya pemberitahuan dengan satu tombol.
    pub action: Option<Action>,
    /// Dikunci saat dialog dibuka: yang dihapus persis yang disetujui.
    items: Vec<Target>,
    empty_bin: Vec<String>,
    fresh: bool,
}

#[derive(Clone)]
pub enum How {
    Delete,
    Bin,
    /// Ke folder ini.
    Move(String),
}

enum Job {
    Scan { progress: Arc<scan::Progress>, rx: Receiver<Option<ScanResult>>, expected: u64 },
    Clean { progress: Arc<clean::Progress>, rx: Receiver<Report>, how: How },
    /// Memindahkan folder program.
    Carry { progress: Arc<clean::Progress>, rx: Receiver<Dialog>, from: String, to: String },
    /// Pekerjaan singkat yang hasilnya langsung berupa dialog.
    Other { title: &'static str, rx: Receiver<Dialog> },
    /// Mengunduh dan memasang SalDisk versi baru.
    Update { progress: Arc<update::Progress>, rx: Receiver<Result<(), String>>, version: String },
}

pub struct App {
    c: Arc<Classifier>,
    pub perf: perf::Perf,
    admin: bool,
    pub animate: bool,
    log_path: String,
    /// Folder pengaturan dan catatan SalDisk.
    home: String,
    pub drives: Vec<Drive>,
    pub page: Page,
    pub result: Option<ScanResult>,
    pub groups: Vec<Group>,
    pub group: usize,
    pub checked: HashSet<u32>,
    pub table: Table,
    pub totals: Totals,
    pub folder: Option<u32>,
    /// Isi folder yang sedang dibuka, terbesar dulu.
    pub folder_rows: Vec<u32>,
    hover: Option<u32>,
    /// Folder pribadi yang lebih dari separuh isinya video, foto, atau musik.
    media: HashSet<u32>,
    pub history: Vec<LogLine>,
    pub dialog: Option<Dialog>,
    job: Option<Job>,
    closing: bool,
    /// Huruf tambahan yang sudah dimuat: (Han dan Kana, Hangul).
    asian: (bool, bool),
    /// False hanya pada uji dengan profil tiruan.
    live: bool,
    pub settings: Settings,
    /// Jendela Windows milik aplikasi ini, untuk mewarnai judulnya. 0 bila belum ada.
    pub window: isize,
    /// Kapan tema Windows terakhir diperiksa.
    glanced: Instant,
    pub growth: growth::State,
    pub previews: preview::Previews,
    /// Drive tujuan pengganti, untuk uji.
    pub elsewhere: Vec<moving::Room>,
    fate: Option<moving::Fate>,
    /// Jendela pilih folder sedang terbuka.
    picking: Option<Receiver<Option<String>>>,
    /// Kapan layar pembuka mulai tampil.
    splash: Option<Instant>,
    /// Langkah perkenalan yang sedang tampil.
    pub intro: Option<usize>,
    started: Instant,
    born: Instant,
    drawn: Instant,
    /// Halaman yang sedang tampil, dan kapan ia dibuka.
    open: String,
    turned: Instant,
    /// Kapan isi halaman datang atau diganti; barisnya muncul berurutan sejak saat ini.
    filled: Instant,
    /// Bagian pekerjaan yang ditampilkan; mengejar angka sebenarnya dengan halus.
    seen: f32,
    zoom: Option<(pages::Zoom, Instant)>,
    /// True selama dialog tampil, dan kapan dialog terakhir dibuka atau ditutup.
    veil: (bool, Instant),
    pub updater: updating::Updater,
}

impl App {
    pub fn new(env: Env, log_path: String, drives: Vec<Drive>, hives: Hives) -> App {
        let dir = log_path.rsplit_once('\\').map_or(String::new(), |d| d.0.to_string());
        App {
            growth: growth::State::load(&dir),
            settings: Settings { lang: if lang::en() { lang::Lang::En } else { lang::Lang::Id }, look: Theme::Light, welcomed: true, folders: vec![], updates: false },
            window: 0,
            previews: Default::default(),
            elsewhere: vec![],
            fate: None,
            picking: None,
            glanced: Instant::now(),
            splash: None,
            intro: None,
            perf: perf::Perf::new(hives, dir.clone()),
            c: Arc::new(Classifier::new(env)),
            admin: win::is_admin(),
            animate: win::animations_enabled(),
            home: dir.clone(),
            log_path,
            drives,
            page: Page::Overview,
            result: None,
            groups: vec![],
            group: 0,
            checked: HashSet::new(),
            table: Table { rows: vec![], min: scan::LARGE_FROM, query: String::new(), sort: Sort::Size, down: true, selected: None, stale: true },
            totals: Totals::default(),
            folder: None,
            folder_rows: vec![],
            hover: None,
            media: HashSet::new(),
            history: vec![],
            dialog: None,
            job: None,
            closing: false,
            asian: (false, false),
            live: false,
            started: Instant::now(),
            born: Instant::now(),
            drawn: Instant::now(),
            open: String::new(),
            turned: Instant::now(),
            filled: Instant::now(),
            seen: 0.0,
            zoom: None,
            veil: (false, Instant::now() - Duration::from_secs(1)),
            updater: updating::Updater { relaunch: false, ..updating::Updater::new(false) },
        }
    }

    pub fn real() -> Option<App> {
        let env = Env::real()?;
        let log = format!(r"{}\SalDisk\riwayat-hapus.txt", env.local);
        let dir = format!(r"{}\SalDisk", env.local);
        let settings = Settings::load(&dir);
        lang::set(settings.lang);
        adopt_history(&format!(r"{}\SapuDisk\riwayat-hapus.txt", env.local), &log);
        let drives = win::drive_roots()
            .into_iter()
            .filter(|r| matches!(win::drive_type(r), win::DRIVE_FIXED | win::DRIVE_REMOVABLE))
            .filter_map(|root| {
                let (total, free) = win::drive_space(&root);
                let label = win::volume_label(&root);
                let label = if label.is_empty() { t!("Disk", "Disk").to_string() } else { label };
                let on = win::drive_type(&root) == win::DRIVE_FIXED;
                (total > 0).then_some(Drive { label: format!("{label} ({})", &root[..2]), root, total, free, on })
            })
            .collect();
        let hives = Hives::real(&dir);
        let mut app = App::new(env, log, drives, hives);
        app.live = true;
        app.intro = (!settings.welcomed).then_some(0);
        app.splash = app.animate.then(Instant::now);
        app.settings = settings;
        app.updater = updating::Updater::new(win::packaged());
        if !win::packaged() {
            let exe = app.updater.target.clone();
            std::thread::spawn(move || update::tidy(&exe));
        }
        // Bereskan pemindahan program yang terputus. Bisa lama, jadi di latar belakang.
        std::thread::spawn(move || relocate::recover(&dir));
        Some(app)
    }

    pub fn setup(&mut self, ctx: &egui::Context) -> bool {
        self.apply_look(ctx);
        if self.live && self.settings.updates {
            self.check_updates(ctx);
        }
        if self.splash.is_some() {
            self.splash = Some(Instant::now());
        }
        install_fonts(ctx, false, false)
    }

    fn data_dir(&self) -> String {
        self.home.clone()
    }

    fn save_settings(&self) {
        self.settings.save(&self.data_dir());
    }

    /// Pasang tema yang dipilih, termasuk warna judul jendelanya.
    fn apply_look(&mut self, ctx: &egui::Context) {
        set_dark(self.settings.dark());
        install_style(ctx, self.animate);
        if self.window != 0 {
            let c = pal().side;
            win::caption_color(self.window, c.r(), c.g(), c.b());
        }
        ctx.request_repaint();
    }

    /// Bila temanya mengikuti Windows, perubahannya ikut berlaku tanpa membuka ulang SalDisk.
    fn follow_windows(&mut self, ctx: &egui::Context) {
        if self.settings.look == Theme::System && self.glanced.elapsed() > Duration::from_secs(1) {
            self.glanced = Instant::now();
            if self.settings.dark() != pal().dark {
                self.apply_look(ctx);
            }
        }
    }

    /// Sebagian teks dibuat saat data dibaca, jadi data itu dibaca ulang dalam bahasa yang baru.
    fn change_language(&mut self, ctx: &egui::Context) {
        lang::set(self.settings.lang);
        self.save_settings();
        self.load(false);
        self.reload_perf(ctx);
        ctx.request_repaint();
    }

    // ------------------------------------------------------------ pekerjaan latar belakang

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn start_scan(&mut self, ctx: &egui::Context) {
        let roots: Vec<String> = self.drives.iter().filter(|d| d.on).map(|d| d.root.clone()).collect();
        if self.busy() || self.dialog.is_some() || roots.is_empty() {
            return;
        }
        self.refresh_drives();
        let expected = self.drives.iter().filter(|d| d.on).map(|d| d.total - d.free).sum();
        // Aturan dibuat ulang supaya daftar program terpasang dan waktu login selalu terbaru.
        if let Some(env) = Env::real().filter(|_| self.live) {
            self.c = Arc::new(Classifier::new(env));
        }
        let progress = Arc::new(scan::Progress::default());
        let (tx, rx) = channel();
        let (c, p, ctx) = (self.c.clone(), progress.clone(), ctx.clone());
        // Saat diuji, bahasa berlaku per thread; tulisan kemajuan pindaian ikut bahasa yang dipilih.
        let language = if lang::en() { lang::Lang::En } else { lang::Lang::Id };
        std::thread::spawn(move || {
            lang::set(language);
            let _ = tx.send(scan::run(&c, &roots, &p));
            ctx.request_repaint();
        });
        self.started = Instant::now();
        self.seen = 0.0;
        self.job = Some(Job::Scan { progress, rx, expected });
    }

    fn start_clean(&mut self, ctx: &egui::Context, items: Vec<Target>, empty_bin: Vec<String>, how: How) {
        let progress = Arc::new(clean::Progress::default());
        progress.total.store(items.len() as u64, Relaxed);
        let (tx, rx) = channel();
        let (c, p, ctx, log) = (self.c.clone(), progress.clone(), ctx.clone(), self.log_path.clone());
        let todo = how.clone();
        std::thread::spawn(move || {
            let mut cleaner = Cleaner::new(&c, Some(log));
            let mut r = match &todo {
                How::Delete => cleaner.delete(&items, &p),
                How::Bin => cleaner.recycle(&items, &p),
                How::Move(dest) => cleaner.relocate(&items, dest, &p),
            };
            if !p.cancel.load(Relaxed) && !empty_bin.is_empty() {
                let _com = win::Com::new();
                for root in empty_bin {
                    let (before, n) = win::query_recycle_bin(&root);
                    if n == 0 {
                        continue;
                    }
                    win::empty_recycle_bin(&root);
                    let (after, left) = win::query_recycle_bin(&root);
                    r.bytes += before.saturating_sub(after);
                    if left > 0 {
                        r.skip(Why::BinItem, left);
                    }
                }
            }
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.started = Instant::now();
        self.seen = 0.0;
        self.job = Some(Job::Clean { progress, rx, how });
    }

    fn start_other(&mut self, ctx: &egui::Context, title: &'static str, work: impl FnOnce() -> Dialog + Send + 'static) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
        self.started = Instant::now();
        self.seen = 0.0;
        self.job = Some(Job::Other { title, rx });
    }

    fn cancel(&self) {
        match &self.job {
            Some(Job::Scan { progress, .. }) => progress.cancel.store(true, Relaxed),
            Some(Job::Clean { progress, .. } | Job::Carry { progress, .. }) => progress.cancel.store(true, Relaxed),
            Some(Job::Update { progress, .. }) => progress.cancel.store(true, Relaxed),
            Some(Job::Other { .. }) | None => {}
        }
    }

    /// Ambil hasil pekerjaan yang sudah selesai.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let crashed = |what: &str| {
            let body = f!("{what} berhenti karena kesalahan yang tidak terduga. File lain tidak terpengaruh. Silakan pindai ulang.", "{what} stopped because of an unexpected error. Other files are not affected. Please scan again.");
            Dialog::notice(t!("Pekerjaan berhenti", "The job stopped"), body, pal().coral)
        };
        match &self.job {
            Some(Job::Scan { rx, .. }) => match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    self.dialog = Some(crashed(t!("Pemindaian", "The scan")));
                }
                Ok(r) => {
                    self.job = None;
                    if let Some(r) = r {
                        self.refresh_drives();
                        let used: Vec<(String, u64)> = self.drives.iter().map(|d| (d.root.clone(), d.total - d.free)).collect();
                        self.growth.record(&r, &used, self.admin);
                        self.result = Some(r);
                        self.checked.clear();
                        self.folder = None;
                        self.page = Page::Overview;
                        self.load(true);
                        self.load_asian_fonts(ctx);
                        win::release_memory();
                    }
                }
            },
            Some(Job::Clean { rx, progress, how }) => match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    self.dialog = Some(crashed(t!("Penghapusan", "The cleanup")));
                }
                Ok(r) => {
                    let (stopped, how) = (progress.cancel.load(Relaxed), how.clone());
                    self.job = None;
                    self.forget(&r);
                    self.refresh_drives();
                    self.load(false);
                    self.dialog = Some(match &how {
                        How::Move(dest) => moving::moved_report(report(&r, false, stopped), &r, dest, stopped),
                        how => report(&r, matches!(how, How::Bin), stopped),
                    });
                    if self.closing {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
            },
            Some(Job::Other { rx, .. } | Job::Carry { rx, .. }) => match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    self.dialog = Some(crashed(t!("Pekerjaan ini", "This job")));
                }
                Ok(d) => {
                    self.job = None;
                    self.refresh_drives();
                    self.perf.moved = relocate::list(&self.home);
                    self.dialog = Some(d);
                    if self.closing {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
            },
            Some(Job::Update { rx, progress, version }) => match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    self.dialog = Some(crashed(t!("Pembaruan", "The update")));
                }
                Ok(done) => {
                    let (cancelled, version) = (progress.cancel.load(Relaxed), version.clone());
                    self.job = None;
                    self.finish_update(ctx, done, version, cancelled);
                }
            },
            None => {}
        }
    }

    fn refresh_drives(&mut self) {
        for d in &mut self.drives {
            let (total, free) = win::drive_space(&d.root);
            if total > 0 {
                (d.total, d.free) = (total, free);
            }
        }
    }

    /// Huruf Han, Kana, dan Hangul cukup besar, jadi hanya dimuat bila ada nama file yang membutuhkannya.
    fn load_asian_fonts(&mut self, ctx: &egui::Context) {
        let Some(r) = &self.result else { return };
        let (mut han, mut hangul) = (false, false);
        let names = r.large.iter().map(|f| &*f.name).chain(r.tree.dirs.iter().filter(|d| d.size > 1 << 20).map(|d| &*d.name));
        for c in names.filter(|n| !n.is_ascii()).flat_map(|n| n.chars()) {
            match c as u32 {
                0x3040..=0x30FF | 0x3400..=0x9FFF | 0xFF00..=0xFFEF => han = true,
                0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => hangul = true,
                _ => {}
            }
        }
        if (han, hangul) != self.asian {
            self.asian = (han, hangul);
            install_fonts(ctx, han, hangul);
        }
    }

    // ------------------------------------------------------------ data turunan

    /// Susun ulang semua yang dihitung dari hasil pindai.
    fn load(&mut self, first: bool) {
        let Some(r) = &self.result else { return };
        let probe = Cleaner::new(&self.c, None);
        let before: HashMap<Option<Rule>, bool> = self.groups.iter().map(|g| (g.rule, g.on)).collect();
        let mut groups: Vec<Group> = Rule::ALL
            .iter()
            .filter_map(|rule| r.safe.get(rule).map(|files| make_group(*rule, files, &r.tree, &probe, &self.c.env)))
            .filter(|g| g.bytes >= 1 << 20)
            .collect();
        groups.sort_by_key(|g| std::cmp::Reverse(g.bytes));
        self.totals = make_totals(r);
        self.media = make_media(r);

        let mut bin = Group { rule: None, bytes: 0, items: 0, on: false, warning: None, folders: vec![] };
        for root in &r.roots {
            let (bytes, n) = win::query_recycle_bin(root);
            bin.bytes += bytes;
            bin.items += n;
            if n > 0 {
                bin.folders.push((root.clone(), format!("Drive {}", root.trim_end_matches('\\')), bytes));
            }
        }
        if bin.items > 0 {
            groups.push(bin);
        }
        for g in &mut groups {
            let usable = g.rule.is_some_and(|r| self.admin || !r.info().needs_admin);
            g.on = if first { usable } else { before.get(&g.rule).copied().unwrap_or(usable) };
        }
        self.group = self.group.min(groups.len().saturating_sub(1));
        self.groups = groups;
        self.table.stale = true;
        self.open_folder(self.folder);
        self.filled = Instant::now();
    }

    pub fn open_folder(&mut self, id: Option<u32>) {
        let Some(r) = &self.result else { return };
        let mut rows: Vec<u32> = match id {
            None => r.tree.roots.clone(),
            Some(id) => r.tree.child_ids(id).collect(),
        };
        rows.retain(|&i| r.tree.dirs[i as usize].size > 0);
        rows.sort_by_key(|&i| std::cmp::Reverse(r.tree.dirs[i as usize].size));
        self.folder_rows = rows;
        self.folder = id;
        self.hover = None;
        self.zoom = None;
        self.filled = Instant::now();
    }

    pub fn go(&mut self, page: Page) {
        if page == self.page {
            return;
        }
        if matches!(page, Page::Files(_)) {
            self.table.selected = None;
            self.table.stale = true;
        }
        if page == Page::History {
            self.history = read_history(&self.log_path);
        }
        self.page = page;
    }

    /// Buka halaman Performa, dan mulai membaca isinya.
    pub fn visit(&mut self, page: Page, ctx: &egui::Context) {
        if page != self.page {
            self.go(page);
            self.enter_perf(page, ctx);
        }
    }

    /// Saring dan urutkan tabel file untuk halaman yang sedang dibuka.
    fn refresh_table(&mut self, level: Level) {
        if !std::mem::take(&mut self.table.stale) {
            return;
        }
        let Some(r) = &self.result else { return };
        let q = self.table.query.trim().to_lowercase();
        let t = &mut self.table;
        t.rows = (0..r.large.len() as u32)
            .filter(|&i| {
                let f = &r.large[i as usize];
                f.level == level && f.size >= t.min && (q.is_empty() || r.tree.file_path(f).to_lowercase().contains(&q))
            })
            .collect();
        let f = |i: &u32| &r.large[*i as usize];
        t.rows.sort_by(|a, b| {
            let order = match t.sort {
                Sort::Name => f(a).name.to_lowercase().cmp(&f(b).name.to_lowercase()),
                Sort::Size => f(a).size.cmp(&f(b).size),
                Sort::Touched => f(a).touched.cmp(&f(b).touched),
                Sort::Reason => rules::reason(f(a), &r.tree).cmp(rules::reason(f(b), &r.tree)),
            };
            (if t.down { order.reverse() } else { order }).then(f(b).size.cmp(&f(a).size))
        });
        if !t.selected.is_some_and(|s| t.rows.contains(&s)) {
            t.selected = t.rows.first().copied();
        }
    }

    /// (jumlah, ukuran) file yang dicentang pada satu status.
    fn chosen(&self, level: Level) -> (u64, u64) {
        let Some(r) = &self.result else { return (0, 0) };
        let it = self.checked.iter().map(|&i| &r.large[i as usize]).filter(|f| f.level == level);
        it.fold((0, 0), |(n, b), f| (n + 1, b + f.size))
    }

    /// Keluarkan file yang sudah terhapus dari hasil pindai, tanpa memindai ulang.
    fn forget(&mut self, report: &Report) {
        let Some(r) = &mut self.result else { return };
        let mut gone: HashMap<Option<Rule>, HashSet<u32>> = HashMap::new();
        for (rule, i) in &report.gone {
            gone.entry(*rule).or_default().insert(*i);
        }
        let tree = &mut r.tree;
        let mut shrink = |f: &FileItem| {
            let mut at = f.dir;
            while at != scan::NONE {
                let d = &mut tree.dirs[at as usize];
                d.size = d.size.saturating_sub(f.size);
                d.files = d.files.saturating_sub(1);
                at = d.parent;
            }
        };
        for (rule, set) in &gone {
            let list = match rule {
                Some(rule) => r.safe.entry(*rule).or_default(),
                None => &mut r.large,
            };
            // Nomor file bergeser setelah penghapusan, jadi tautan duplikat dan centang ikut dipetakan ulang.
            let mut map = vec![None; list.len()];
            let (mut i, mut next) = (0u32, 0u32);
            list.retain(|f| {
                let keep = !set.contains(&i);
                if keep {
                    map[i as usize] = Some(next);
                    next += 1;
                } else {
                    shrink(f);
                }
                i += 1;
                keep
            });
            if rule.is_none() {
                for f in list.iter_mut().filter(|f| f.dup_of.is_some()) {
                    f.dup_of = f.dup_of.and_then(|k| map[k as usize]);
                    if f.dup_of.is_none() {
                        f.level = Level::Review;
                    }
                }
                self.checked = self.checked.iter().filter_map(|&k| map[k as usize]).collect();
                self.table.selected = self.table.selected.and_then(|k| map[k as usize]);
            }
        }
    }

    // ------------------------------------------------------------ persetujuan

    pub fn ask(&mut self, action: Action) {
        let Some(r) = &self.result else { return };
        self.dialog = Some(match action {
            Action::Clean => {
                let on: Vec<&Group> = self.groups.iter().filter(|g| g.on).collect();
                let caches = on.iter().filter(|g| g.rule.is_some());
                let list: Vec<String> = caches.map(|g| format!("{}, {}", g.title(), fmt::size(g.bytes))).collect();
                let body = if list.is_empty() {
                    String::new()
                } else {
                    t!("File di atas dihapus permanen dan tidak masuk Recycle Bin. File yang sedang dipakai program lain dilewati otomatis.", "The files above are deleted for good and skip the Recycle Bin. Files in use by other programs are left alone.").into()
                };
                let bin = on.iter().find(|g| g.rule.is_none());
                let warnings = bin.map(|g| {
                    f!("Recycle Bin dikosongkan ({} item, {}). Isinya tidak bisa dikembalikan.", "The Recycle Bin will be emptied ({} items, {}). Its contents cannot be restored.", fmt::count(g.items), fmt::size(g.bytes))
                });
                let mut items = vec![];
                for rule in on.iter().filter_map(|g| g.rule) {
                    for (i, f) in r.safe.get(&rule).into_iter().flatten().enumerate() {
                        items.push(target(r, f, i as u32));
                    }
                }
                Dialog {
                    items,
                    empty_bin: if bin.is_some() { r.roots.clone() } else { vec![] },
                    title: f!("Bersihkan {}?", "Clean up {}?", fmt::size(on.iter().map(|g| g.bytes).sum())),
                    list,
                    body,
                    warnings: warnings.into_iter().collect(),
                    ok: t!("Hapus permanen", "Delete for good"),
                    color: pal().coral,
                    action: Some(action),
                    ..Dialog::blank()
                }
            }
            Action::Recycle(level) => {
                let mut picked: Vec<u32> = self.checked.iter().copied().filter(|&i| r.large[i as usize].level == level).collect();
                picked.sort_by_key(|&i| std::cmp::Reverse(r.large[i as usize].size));
                let file = |i: u32| &r.large[i as usize];
                let mut list: Vec<String> =
                    picked.iter().take(6).map(|&i| format!("{}, {}", file(i).name, fmt::size(file(i).size))).collect();
                if picked.len() > 6 {
                    list.push(f!("dan {} file lain", "and {} more files", fmt::count(picked.len() as u64 - 6)));
                }
                let cloud = picked.iter().filter(|&&i| self.c.in_onedrive(&r.tree.path(file(i).dir))).count();
                let mut warnings = vec![];
                if cloud > 0 {
                    warnings.push(f!("{cloud} file ada di OneDrive dan akan ikut hilang dari cloud dan perangkat lain.", "{cloud} of these files are in OneDrive and will also disappear from the cloud and your other devices."));
                }
                Dialog {
                    items: picked.iter().map(|&i| target(r, file(i), i)).collect(),
                    title: f!("Pindahkan {} ke Recycle Bin?", "Move {} to the Recycle Bin?", fmt::files(picked.len() as u64)),
                    list,
                    body: t!("File bisa dikembalikan dari Recycle Bin. Ruang disk baru bertambah setelah Recycle Bin dikosongkan.", "You can restore files from the Recycle Bin. Disk space is only freed once the bin is emptied.").into(),
                    warnings,
                    ok: t!("Pindahkan", "Move"),
                    color: level_color(level),
                    action: Some(action),
                    ..Dialog::blank()
                }
            }
            // Tindakan lain menyusun dialognya sendiri di halamannya.
            _ => return,
        });
    }

    pub fn confirm(&mut self, ctx: &egui::Context) {
        let Some(d) = self.dialog.take() else { return };
        match d.action {
            None => {}
            Some(Action::Clean) => self.start_clean(ctx, d.items, d.empty_bin, How::Delete),
            Some(Action::Recycle(_)) => self.start_clean(ctx, d.items, d.empty_bin, How::Bin),
            Some(Action::MoveFiles) => {
                if let Some(t) = d.drives.get(d.drive).filter(|t| t.fits) {
                    self.start_move(ctx, d.items, t.clone());
                }
            }
            Some(Action::Carry(what)) => {
                let root = d.drives.get(d.drive).filter(|t| t.fits).map(|t| t.root.clone());
                self.start_carry(ctx, what, root);
            }
            Some(Action::Reveal(path)) => {
                if self.live {
                    win::launch(&path, "", false);
                }
            }
            Some(Action::Elevate) => self.reopen_as_admin(ctx),
            Some(Action::Update(r)) => self.start_update(ctx, *r),
            Some(Action::Visit(url)) => {
                if self.live {
                    win::launch(&url, "", false);
                }
            }
            Some(Action::Flip(it)) => self.flip(&it),
            Some(Action::Close(a)) => self.close_app(*a),
            Some(Action::Kill(a)) => self.kill_app(&a),
            Some(Action::Uninstall(p)) => self.uninstall(*p),
            Some(Action::Leftovers(p, left)) => {
                let picked: Vec<Leftover> = left.into_iter().zip(&d.choices).filter(|x| x.1 .1).map(|x| x.0).collect();
                if !picked.is_empty() {
                    self.sweep(ctx, *p, picked);
                }
            }
        }
    }

    fn reopen_as_admin(&self, ctx: &egui::Context) {
        let args = match self.page {
            Page::Startup => OPEN_STARTUP,
            Page::Programs => OPEN_PROGRAMS,
            _ => "",
        };
        if win::launch(&win::me(), args, true) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    // ------------------------------------------------------------ kerangka jendela

    pub fn frame(&mut self, ctx: &egui::Context) {
        self.poll(ctx);
        self.poll_perf(ctx);
        self.poll_picking();
        self.poll_updates();
        if ctx.input(|i| i.viewport().close_requested()) {
            if let Some(Job::Clean { .. } | Job::Carry { .. }) = self.job {
                // Biarkan penghapusan berhenti rapi, jangan diputus di tengah.
                self.cancel();
                self.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
        }
        let (tab, click) = ctx.input(|i| (i.key_pressed(Key::Tab), i.pointer.any_pressed()));
        if tab || click {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("keyboard"), tab));
        }
        self.follow_windows(ctx);
        if self.intro.is_some() {
            self.show_intro(ctx);
            return self.show_splash(ctx);
        }
        if ctx.input(|i| i.key_pressed(Key::F5)) {
            self.start_scan(ctx);
        }

        let side = egui::Frame::new().fill(pal().side);
        egui::SidePanel::left("sisi").exact_width(268.0).resizable(false).show_separator_line(false).frame(side).show(ctx, |ui| {
            self.sidebar(ui);
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(pal().bg)).show(ctx, |ui| {
            let area = ui.max_rect().shrink2(vec2(28.0, 24.0));
            let key = if self.busy() { "sibuk".to_string() } else { format!("{:?}{}", self.page, self.result.is_some()) };
            if key != self.open {
                self.open.clone_from(&key);
                self.turned = Instant::now();
                self.filled = self.turned;
            }
            // Halaman baru muncul sambil naik sedikit. Tombolnya sudah bisa diklik sejak gambar pertama.
            let t = since(ctx, self.turned, 0.22);
            let area = area.translate(vec2(0.0, snap(ctx, 12.0 * (1.0 - t))));
            ui.scope_builder(egui::UiBuilder::new().max_rect(area).id_salt(key), |ui| {
                ui.set_opacity(t);
                if self.busy() {
                    self.page_busy(ui);
                } else if self.page.standalone() {
                    match self.page {
                        Page::Startup => self.page_startup(ui),
                        Page::Monitor => self.page_monitor(ui),
                        Page::Programs => self.page_programs(ui),
                        Page::Health => self.page_health(ui),
                        Page::Schedule => self.page_schedule(ui),
                        Page::Settings => self.page_settings(ui),
                        _ => self.page_history(ui),
                    }
                } else if self.result.is_none() {
                    self.page_start(ui);
                } else {
                    match self.page {
                        Page::Overview => self.page_overview(ui),
                        Page::Safe => self.page_safe(ui),
                        Page::Files(level) => {
                            self.refresh_table(level);
                            self.page_files(ui, level);
                        }
                        Page::Map => self.page_map(ui),
                        Page::Growth => self.page_growth(ui),
                        _ => {}
                    }
                }
            });
        });
        self.show_viewer(ctx);
        self.show_dialog(ctx);
        self.show_splash(ctx);

        if self.busy() {
            ctx.request_repaint_after(if self.animate { FRAME } else { Duration::from_millis(250) });
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        ui.painter().vline(full.right() - 0.5, full.y_range(), Stroke::new(1.0_f32, pal().line));
        let mut r = full.shrink2(vec2(14.0, 14.0));

        let top = cut_top(&mut r, 42.0);
        let mark = stage::mark_place(full);
        if !self.opening() {
            logo(ui.painter(), mark, 1.0);
        }
        line(ui.painter(), mark.right() + 12.0, mark.center().y, "SalDisk", display(19.0), pal().ink, 110.0);
        let set = Rect::from_center_size(pos2(top.right() - 18.0, mark.center().y), vec2(32.0, 32.0));
        let free = !self.busy();
        if icon_button(ui, set, icon::SETTINGS, t!("Pengaturan", "Settings"), free).clicked() {
            self.go(Page::Settings);
        }
        let night = pal().dark;
        let (c, name) = if night { (icon::SUN, t!("Mode terang", "Light mode")) } else { (icon::MOON, t!("Mode gelap", "Dark mode")) };
        if icon_button(ui, set.translate(vec2(-38.0, 0.0)), c, name, true).clicked() {
            self.settings.look = if night { Theme::Light } else { Theme::Dark };
            self.save_settings();
            self.apply_look(ui.ctx());
        }
        cut_top(&mut r, 6.0);

        let ready = self.result.is_some() && !self.busy();
        let t = &self.totals;
        let level = |l: Level, b: u64| (Page::Files(l), level_icon(l), level_name(l), Some(b), level_color(l));
        let nav: [(Page, char, &str, Option<u64>, Color32); 13] = [
            (Page::Overview, icon::HOME, t!("Ringkasan", "Overview"), None, pal().ink),
            (Page::Safe, level_icon(Level::Safe), level_name(Level::Safe), Some(t.safe), pal().mint),
            level(Level::Unused, t.unused),
            level(Level::Review, t.review),
            level(Level::Protected, t.locked),
            (Page::Map, icon::MAP, t!("Peta folder", "Folder map"), None, pal().ink),
            (Page::Growth, icon::GROWTH, t!("Apa yang bertambah?", "What grew?"), None, pal().ink),
            (Page::History, icon::HISTORY, t!("Riwayat hapus", "Deletion history"), None, pal().ink),
            (Page::Startup, icon::POWER, t!("Startup", "Startup"), None, pal().ink),
            (Page::Monitor, icon::SCAN, t!("Monitor beban", "Load monitor"), None, pal().ink),
            (Page::Programs, icon::PACKAGE, t!("Copot program", "Uninstall programs"), None, pal().ink),
            (Page::Health, icon::HEART, t!("Kesehatan", "Health"), None, pal().ink),
            (Page::Schedule, icon::CALENDAR, t!("Jadwal bersih", "Cleanup schedule"), None, pal().ink),
        ];
        // Tinggi menu mengikuti jendela, dengan menyisakan tempat untuk drive, tombol pindai, dan tautan administrator.
        let card = 46.0;
        let drives = self.drives.len().clamp(1, 2) as f32 * card;
        let news = if self.updater.found().is_some() { 62.0 } else { 0.0 };
        let room = full.bottom() - 102.0 - 12.0 - drives - news - r.top() - 46.0;
        let height = (room / nav.len() as f32).clamp(29.0, 40.0);
        let mut go = None;
        // Latar menu yang dipilih digambar di bawah tulisan dan bergeser ke pilihan baru.
        let pill = ui.painter().add(egui::Shape::Noop);
        for (i, (page, c, name, bytes, color)) in nav.into_iter().enumerate() {
            if i == 1 || i == 5 {
                let gap = cut_top(&mut r, 10.0);
                ui.painter().hline(gap.x_range().shrink(8.0), gap.center().y, Stroke::new(1.0_f32, pal().line));
            } else if i == 8 {
                let gap = cut_top(&mut r, 26.0);
                let used = line(ui.painter(), gap.left() + 10.0, gap.center().y + 1.0, t!("Performa", "Performance"), text(12.0), pal().muted, 100.0);
                let from = gap.left() + 20.0 + used;
                ui.painter().hline(from..=gap.right() - 8.0, gap.center().y + 2.0, Stroke::new(1.0_f32, pal().line));
            }
            let slot = cut_top(&mut r, height).shrink2(vec2(0.0, 1.0));
            let enabled = !self.busy() && (ready || page.standalone() || page == Page::Overview);
            if enabled && page == self.page {
                let id = egui::Id::new("menu terpilih");
                let [y, h] = glide(ui.ctx(), id, [slot.top(), slot.height()], 0.24);
                let tint = glide_color(ui.ctx(), id, color, 0.24);
                let spot = Rect::from_min_size(pos2(slot.left(), y), vec2(slot.width(), h));
                let mark = Rect::from_min_size(spot.min + vec2(0.0, h / 2.0 - 8.0), vec2(3.0, 16.0));
                let fill = |r, round: f32, c| egui::Shape::from(egui::epaint::RectShape::filled(r, round, c));
                ui.painter().set(pill, egui::Shape::Vec(vec![fill(spot, 9.0, tint.gamma_multiply(pal().tint)), fill(mark, 1.5, tint)]));
            }
            if self.nav_item(ui, slot, page, c, name, bytes.filter(|_| ready), color, enabled) {
                go = Some(page);
            }
        }
        if let Some(p) = go {
            self.visit(p, ui.ctx());
        }

        // Bawah: pilih drive, lalu pindai.
        let admin = Rect::from_min_max(pos2(r.left(), full.bottom() - 42.0), pos2(r.right(), full.bottom() - 14.0));
        if self.admin {
            glyph(ui.painter(), pos2(admin.left() + 16.0, admin.center().y), icon::ADMIN, 14.0, pal().mint);
            line(ui.painter(), admin.left() + 32.0, admin.center().y, t!("Mode administrator", "Administrator mode"), text(13.0), pal().muted, 180.0);
        } else {
            glyph(ui.painter(), pos2(admin.left() + 16.0, admin.center().y), icon::ADMIN, 14.0, pal().muted);
            let at = pos2(admin.left() + 32.0, admin.center().y - 9.0);
            let resp = link(ui, at, "admin", t!("Buka sebagai administrator", "Open as administrator"), pal().muted)
                .on_hover_text(t!("Supaya folder sistem yang terkunci ikut terpindai", "So locked system folders are scanned too"));
            if resp.clicked() && !self.busy() {
                self.reopen_as_admin(ui.ctx());
            }
        }
        let scan = Rect::from_min_max(pos2(r.left(), admin.top() - 52.0), pos2(r.right(), admin.top() - 8.0));
        let again = self.result.is_some();
        let (c, label) = if again { (icon::REFRESH, t!("Pindai ulang", "Scan again")) } else { (icon::SCAN, t!("Pindai", "Scan")) };
        let can = !self.busy() && self.drives.iter().any(|d| d.on);
        if button(ui, scan, "pindai", Some(c), label, Look::Ghost, can).clicked() {
            self.start_scan(ui.ctx());
        }

        let mut scan_top = scan.top();
        if self.updater.found().is_some() {
            let news = Rect::from_min_max(pos2(r.left(), scan.top() - 12.0 - 54.0), pos2(r.right(), scan.top() - 12.0));
            self.update_card(ui, news);
            scan_top = news.top();
        }
        let room = (scan_top - 12.0 - r.top()).max(card);
        let height = (self.drives.len() as f32 * card).min(room);
        let list = Rect::from_min_max(pos2(r.left(), scan_top - 12.0 - height), pos2(r.right(), scan_top - 12.0));
        let busy = self.busy();
        ui.scope_builder(egui::UiBuilder::new().max_rect(list).id_salt("drive"), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                for d in &mut self.drives {
                    let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), card), egui::Sense::hover());
                    drive_card(ui, slot.shrink2(vec2(0.0, 2.0)), d, !busy);
                }
            });
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn nav_item(&self, ui: &Ui, r: Rect, page: Page, c: char, name: &str, bytes: Option<u64>, color: Color32, enabled: bool) -> bool {
        let on = self.page == page && enabled;
        let full_name = bytes.map_or(name.to_string(), |b| format!("{name} {}", fmt::size(b)));
        let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
        let resp = ui.interact(r, ui.id().with(name), sense);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, enabled, on, &full_name));
        let t = flow(ui, resp.id, resp.hovered() && enabled && !on);
        let p = ui.painter();
        if t > 0.0 {
            rounded(p, r, 9.0, pal().soft.gamma_multiply(t), Stroke::NONE);
        }
        let dim = if enabled { 1.0 } else { 0.42 };
        glyph(p, pos2(r.left() + 24.0, r.center().y), c, 17.0, color.gamma_multiply(dim));
        let ink = if on { pal().ink } else { pal().ink.gamma_multiply(dim) };
        line(p, r.left() + 46.0, r.center().y, name, if on { bold(13.5) } else { text(13.5) }, ink, 146.0);
        if let Some(b) = bytes {
            line_right(p, r.right() - 10.0, r.center().y + 0.5, &fmt::size(b), display(13.0), if on { color } else { pal().muted });
        }
        if show_focus(ui, &resp) {
            p.rect_stroke(r, 9, Stroke::new(1.5_f32, pal().ink), egui::StrokeKind::Inside);
        }
        if enabled {
            resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
        } else {
            false
        }
    }

    fn show_dialog(&mut self, ctx: &egui::Context) {
        if self.veil.0 != self.dialog.is_some() {
            self.veil = (self.dialog.is_some(), Instant::now());
        }
        let t = since(ctx, self.veil.1, 0.2);
        let Some(d) = &mut self.dialog else {
            // Bayangan di belakang dialog memudar; jendelanya sendiri sudah bisa dipakai.
            if t < 1.0 {
                let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("bayangan"));
                ctx.layer_painter(layer).rect_filled(ctx.content_rect(), 0.0, Color32::from_black_alpha((70.0 * (1.0 - t)) as u8));
            }
            return;
        };
        let opened = self.veil.1;
        let (mut answer, mut pick, picking) = (None, false, self.picking.is_some());
        let frame = egui::Frame::new().inner_margin(egui::Margin::same(28));
        let rise = vec2(0.0, snap(ctx, 16.0 * (1.0 - t)));
        let area = egui::Modal::default_area(egui::Id::new("dialog")).anchor(egui::Align2::CENTER_CENTER, rise);
        let modal = egui::Modal::new(egui::Id::new("dialog")).area(area).frame(frame).backdrop_color(Color32::from_black_alpha(70)).show(ctx, |ui| {
            ui.set_width(440.0);
            let back = ui.painter().add(egui::Shape::Noop);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), egui::Sense::hover());
                let c = match d.action {
                    Some(Action::Clean) => icon::BROOM,
                    Some(Action::Recycle(_) | Action::Uninstall(_) | Action::Leftovers(..)) => icon::DELETE,
                    Some(Action::MoveFiles | Action::Carry(moving::Carry::Away(_))) => icon::MOVE,
                    Some(Action::Carry(_)) => icon::UNDO,
                    Some(Action::Reveal(_)) => icon::CHECK,
                    Some(Action::Elevate) => icon::ADMIN,
                    Some(Action::Update(_)) => icon::DOWNLOAD,
                    Some(Action::Visit(_)) => icon::WARNING,
                    Some(Action::Flip(_)) => icon::POWER,
                    Some(Action::Close(_) | Action::Kill(_)) => icon::CLOSE,
                    None if d.color == pal().coral => icon::WARNING,
                    None => icon::CHECK,
                };
                if c == icon::CHECK {
                    // Berhasil: centangnya digambar, dengan satu lingkaran yang melebar lalu hilang.
                    let t = since(ctx, opened, 0.6);
                    let p = ui.painter();
                    rounded(p, r, 10.4, d.color.gamma_multiply(pal().tint), Stroke::NONE);
                    tick(p, r.center(), 18.0, 2.5, ease((t - 0.35) / 0.65), d.color);
                    if t < 1.0 {
                        p.circle_stroke(r.center(), 20.0 + 14.0 * t, Stroke::new(1.5_f32, d.color.gamma_multiply(0.5 * (1.0 - t))));
                    }
                } else {
                    chip(ui.painter(), r, c, d.color);
                }
                ui.add_space(14.0);
                ui.add(egui::Label::new(egui::RichText::new(&d.title).font(display(20.0))).wrap());
            });
            ui.add_space(16.0);
            for item in &d.list {
                ui.horizontal(|ui| {
                    ui.add_space(2.0);
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 22.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center() - vec2(4.0, 0.0), 2.5, d.color);
                    ui.add(egui::Label::new(egui::RichText::new(item).font(text(14.0))).truncate());
                });
            }
            for (i, (name, on)) in d.choices.iter_mut().enumerate() {
                let galley = ui.painter().layout(name.clone(), text(13.5), pal().ink, 400.0);
                let (r, _) = ui.allocate_exact_size(vec2(440.0, galley.size().y + 10.0), egui::Sense::hover());
                if checkbox(ui, Rect::from_min_size(r.min, vec2(24.0, 28.0)), ("pilihan", i), *on, true, d.color, name).clicked() {
                    *on = !*on;
                }
                ui.painter().galley(r.min + vec2(34.0, 5.0), galley, pal().ink);
            }
            for (i, t) in d.drives.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(440.0, 50.0), egui::Sense::hover());
                ui.add_space(8.0);
                if drive_row(ui, r, t, i == d.drive, d.color) {
                    (d.drive, d.problem) = (i, "");
                }
            }
            if let Some(t) = d.drives.get(d.drive).filter(|t| !t.dest.is_empty()) {
                let (r, _) = ui.allocate_exact_size(vec2(440.0, 50.0), egui::Sense::hover());
                pick = folder_row(ui, r, &t.dest, !picking);
                ui.add_space(8.0);
                if !d.problem.is_empty() {
                    ui.add(egui::Label::new(egui::RichText::new(d.problem).font(text(14.0)).color(pal().coral).line_height(Some(21.0))).wrap());
                    ui.add_space(8.0);
                }
            }
            if !d.body.is_empty() {
                if !d.list.is_empty() || !d.choices.is_empty() {
                    ui.add_space(12.0);
                }
                ui.add(egui::Label::new(egui::RichText::new(&d.body).font(text(14.0)).color(pal().muted).line_height(Some(21.0))).wrap());
            }
            for w in &d.warnings {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(24.0, 20.0), egui::Sense::hover());
                    glyph(ui.painter(), r.center() - vec2(4.0, 0.0), icon::WARNING, 15.0, pal().amber);
                    ui.add(egui::Label::new(egui::RichText::new(w).font(text(14.0)).color(pal().amber).line_height(Some(21.0))).wrap());
                });
            }
            ui.add_space(24.0);
            let (mut bar, _) = ui.allocate_exact_size(vec2(440.0, 42.0), egui::Sense::hover());
            let ok = cut_right(&mut bar, button_width(ui, None, d.ok, Look::Solid(d.color)).max(110.0));
            let yes = button(ui, ok, "setuju", None, d.ok, Look::Solid(d.color), true);
            if yes.clicked() {
                answer = Some(true);
            }
            let mut first = yes;
            if d.action.is_some() {
                cut_right(&mut bar, 10.0);
                let no = button(ui, cut_right(&mut bar, 96.0), "batal", None, d.no, Look::Ghost, true);
                if no.clicked() {
                    answer = Some(false);
                }
                first = no;
            }
            // Fokus awal di Batal, supaya Enter yang tertekan tidak sengaja tidak menghapus apa pun.
            if std::mem::take(&mut d.fresh) {
                first.request_focus();
            }
            let area = ui.min_rect().expand(28.0);
            let shadow = egui::epaint::Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(50) };
            let sheet = egui::epaint::RectShape::filled(area, 16, pal().panel);
            ui.painter().set(back, egui::Shape::Vec(vec![shadow.as_shape(area, 16).into(), sheet.into()]));
        });
        if pick {
            self.pick_folder(ctx);
        }
        if modal.should_close() && !picking {
            answer = answer.or(Some(false));
        }
        match answer {
            Some(true) => self.confirm(ctx),
            Some(false) => self.dialog = None,
            None => {}
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        // Cukup sekitar 60 gambar per detik. Tanpa batas ini, layar 165 Hz membuat CPU bekerja hampir tiga kali lipat.
        let since = self.drawn.elapsed();
        if since < FRAME {
            std::thread::sleep(FRAME - since);
        }
        self.drawn = Instant::now();
        self.frame(ctx);
    }
}

impl Dialog {
    fn notice(title: &str, body: String, color: Color32) -> Dialog {
        Dialog { title: title.into(), body, color, ..Dialog::blank() }
    }

    fn blank() -> Dialog {
        Dialog {
            title: String::new(),
            list: vec![],
            choices: vec![],
            body: String::new(),
            warnings: vec![],
            drives: vec![],
            drive: 0,
            problem: "",
            ok: t!("Selesai", "Done"),
            no: t!("Batal", "Cancel"),
            color: pal().ink,
            action: None,
            items: vec![],
            empty_bin: vec![],
            fresh: true,
        }
    }
}

/// Satu pilihan drive tujuan di dialog.
fn drive_row(ui: &Ui, r: Rect, t: &moving::Room, on: bool, color: Color32) -> bool {
    let sense = if t.fits { egui::Sense::click() } else { egui::Sense::hover() };
    let resp = ui.interact(r, ui.id().with(("tujuan", &t.root)), sense);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, t.fits, on, &t.label));
    let dim = if t.fits { 1.0 } else { 0.5 };
    let p = ui.painter();
    let edge = if on || show_focus(ui, &resp) { color } else if resp.hovered() && t.fits { pal().faint } else { pal().line };
    rounded(p, r, 10.0, if on { color.gamma_multiply(pal().tint) } else { pal().panel }, Stroke::new(if on { 1.5_f32 } else { 1.0 }, edge));
    let dot = pos2(r.left() + 22.0, r.center().y);
    p.circle_stroke(dot, 7.5, Stroke::new(1.5_f32, if on { color } else { pal().faint.gamma_multiply(dim) }));
    if on {
        p.circle_filled(dot, 4.0, color);
    }
    glyph(p, pos2(r.left() + 52.0, r.center().y), icon::DRIVE, 18.0, pal().muted.gamma_multiply(dim));
    let mut free = f!("{} kosong", "{} free", fmt::size(t.free));
    if !t.fits {
        free += t!(", tidak cukup", ", not enough");
    }
    let w = line_right(p, r.right() - 16.0, r.center().y, &free, text(13.0), pal().muted);
    line(p, r.left() + 74.0, r.center().y, &t.label, bold(14.0), pal().ink.gamma_multiply(dim), r.width() - 104.0 - w);
    let cursor = if t.fits { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default };
    resp.on_hover_cursor(cursor).clicked()
}

/// Folder tujuan di drive yang dipilih, dengan tombol untuk menggantinya. True bila tombolnya ditekan.
fn folder_row(ui: &Ui, r: Rect, path: &str, enabled: bool) -> bool {
    let mut area = r.shrink2(vec2(0.0, 6.0));
    let name = t!("Pilih folder…", "Choose folder…");
    let b = cut_right(&mut area, button_width(ui, None, name, Look::Ghost));
    let p = ui.painter();
    glyph(p, pos2(r.left() + 22.0, r.center().y), icon::FOLDER, 17.0, pal().blue);
    let width = area.right() - r.left() - 54.0;
    let fits = |s: &str| p.layout_no_wrap(s.into(), text(13.5), pal().ink).size().x <= width;
    // Nama folder terakhir yang paling penting, jadi yang disingkat bagian tengahnya.
    let parts: Vec<&str> = path.split('\\').collect();
    let mut shown = path.to_string();
    for skip in 2..parts.len() {
        if fits(&shown) {
            break;
        }
        shown = format!(r"{}\…\{}", parts[0], parts[skip..].join("\\"));
    }
    line(p, r.left() + 42.0, r.center().y, &shown, text(13.5), pal().ink, width);
    let rest = Rect::from_min_max(r.min, pos2(area.right(), r.bottom()));
    let about = ui.interact(rest, ui.id().with("folder tujuan"), egui::Sense::hover());
    about.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, f!("Folder tujuan: {path}", "Target folder: {path}")));
    if shown != path {
        about.on_hover_text(path);
    }
    button(ui, b, "pilih folder", None, name, Look::Ghost, enabled).clicked()
}

fn drive_card(ui: &Ui, r: Rect, d: &mut Drive, enabled: bool) {
    let name = f!("{} {} kosong dari {}", "{} {} free of {}", d.label, fmt::size(d.free), fmt::size(d.total));
    let p = ui.painter();
    let dim = if enabled { 1.0 } else { 0.5 };
    let resp = checkbox(ui, r, &d.root, d.on, enabled, pal().ink, &name);
    // Kotak centang digambar di tengah area klik; tutup lalu gambar ulang di posisinya yang sebenarnya.
    rounded(p, r, 10.0, pal().panel, Stroke::new(1.0_f32, if resp.hovered() && enabled { pal().faint } else { pal().line }));
    let b = Rect::from_center_size(pos2(r.right() - 18.0, r.top() + 14.0), vec2(16.0, 16.0));
    let t = flow(ui, resp.id, d.on);
    rounded(p, b, 5.0, pal().bg.lerp_to_gamma(pal().ink.gamma_multiply(dim), t), Stroke::new(1.5_f32, pal().faint.gamma_multiply(1.0 - t)));
    if d.on {
        tick(p, b.center(), 10.0, 1.6, t, pal().on_color);
    }
    glyph(p, pos2(r.left() + 17.0, r.top() + 14.0), icon::DRIVE, 15.0, if d.on { pal().ink } else { pal().muted }.gamma_multiply(dim));
    line(p, r.left() + 32.0, r.top() + 14.0, &d.label, bold(13.0), pal().ink.gamma_multiply(dim), r.width() - 66.0);
    let used = 1.0 - d.free as f32 / d.total.max(1) as f32;
    // Setelah membersihkan, batangnya terlihat menyusut.
    let [used] = glide(ui.ctx(), resp.id.with("terisi"), [used], 0.8);
    let free = f!("{} kosong", "{} free", fmt::size(d.free));
    let w = line_right(p, r.right() - 10.0, r.bottom() - 11.0, &free, text(12.0), pal().muted.gamma_multiply(dim));
    let bar = Rect::from_min_max(pos2(r.left() + 11.0, r.bottom() - 13.0), pos2(r.right() - 20.0 - w, r.bottom() - 9.0));
    meter(p, bar, used, if used > 0.9 { pal().amber } else { pal().steel }.gamma_multiply(dim));
    if show_focus(ui, &resp) {
        p.rect_stroke(r, 9, Stroke::new(1.5_f32, pal().ink), egui::StrokeKind::Outside);
    }
    if resp.clicked() {
        d.on = !d.on;
    }
}

// ---------------------------------------------------------------- fungsi bantu

fn make_totals(r: &ScanResult) -> Totals {
    let mut t = Totals { safe: r.safe.values().flatten().map(|f| f.size).sum(), ..Default::default() };
    let mut kinds: HashMap<Kind, (u64, u32)> = HashMap::new();
    for f in &r.large {
        match f.level {
            Level::Safe => continue,
            Level::Protected => {
                t.locked += f.size;
                continue;
            }
            Level::Unused => t.unused += f.size,
            Level::Review => t.review += f.size,
        }
        let k = kinds.entry(rules::kind(&f.name)).or_default();
        k.0 += f.size;
        k.1 += 1;
    }
    t.kinds = kinds.into_iter().map(|(k, (b, n))| (k, b, n)).collect();
    t.kinds.sort_by_key(|k| std::cmp::Reverse(k.1));
    t
}

fn make_media(r: &ScanResult) -> HashSet<u32> {
    let mut sums: HashMap<u32, u64> = HashMap::new();
    for f in r.large.iter().filter(|f| matches!(rules::kind(&f.name), Kind::Video | Kind::Image | Kind::Audio)) {
        let mut at = f.dir;
        while at != scan::NONE {
            *sums.entry(at).or_default() += f.size;
            at = r.tree.dirs[at as usize].parent;
        }
    }
    sums.into_iter().filter(|(d, bytes)| *bytes > r.tree.dirs[*d as usize].size / 2).map(|x| x.0).collect()
}

fn make_group(rule: Rule, files: &[FileItem], tree: &Tree, probe: &Cleaner, env: &Env) -> Group {
    let mut by_dir: HashMap<u32, u64> = HashMap::new();
    for f in files {
        *by_dir.entry(f.dir).or_default() += f.size;
    }
    let roots = [&env.local, &env.roaming].map(|r| rules::norm(r));
    let mut sums: HashMap<String, u64> = HashMap::new();
    let mut open: Vec<String> = vec![];
    for (dir, bytes) in &by_dir {
        let path = tree.path(*dir);
        if matches!(rule, Rule::Browser | Rule::AppCache) {
            if let Some(o) = probe.running_owner(&path).filter(|o| !open.contains(o)) {
                open.push(o);
            }
        }
        // Ringkas path di AppData menjadi folder milik aplikasinya, misalnya Google\Chrome.
        let lower = path.to_lowercase();
        let inside = roots.iter().find(|r| rules::under(&lower, r)).map(|r| r.split('\\').count() + 2);
        let short = inside.map_or(path.clone(), |n| path.split('\\').take(n).collect::<Vec<_>>().join("\\"));
        *sums.entry(short).or_default() += bytes;
    }
    open.sort();
    let mut folders: Vec<(String, String, u64)> = sums
        .into_iter()
        .map(|(path, bytes)| {
            let lower = path.to_lowercase();
            let skip = roots.iter().find(|r| rules::under(&lower, r)).map_or(0, |r| r.split('\\').count());
            let short = path.split('\\').skip(skip).collect::<Vec<_>>().join("\\");
            (path, short, bytes)
        })
        .collect();
    folders.sort_by_key(|f| std::cmp::Reverse(f.2));
    folders.truncate(60);
    Group {
        rule: Some(rule),
        bytes: files.iter().map(|f| f.size).sum(),
        items: files.len() as u64,
        on: false,
        warning: (!open.is_empty()).then(|| f!("Tutup dulu {} supaya cache-nya ikut terhapus", "Close {} first so its cache can be removed too", open.join(", "))),
        folders,
    }
}

fn report(r: &Report, recycle: bool, stopped: bool) -> Dialog {
    let n = fmt::files(r.gone.len() as u64);
    let title = if r.gone.is_empty() && r.bytes == 0 {
        t!("Tidak ada file yang dihapus", "No files were deleted").to_string()
    } else if recycle {
        f!("{n} dipindahkan ke Recycle Bin", "{n} moved to the Recycle Bin")
    } else {
        f!("{} berhasil dibersihkan", "{} cleaned up", fmt::size(r.bytes))
    };
    let mut body = match (r.gone.is_empty(), recycle) {
        (true, _) => String::new(),
        (_, true) => f!("Kosongkan Recycle Bin dari halaman Aman dihapus untuk mendapatkan kembali {}.", "Empty the Recycle Bin from the Safe to delete page to get {} back.", fmt::size(r.bytes)),
        (_, false) => f!("{n} dihapus.", "{n} deleted."),
    };
    if stopped {
        body += t!(" Dihentikan sebelum selesai.", " Stopped before it finished.");
    }
    let mut skipped: Vec<_> = r.skipped.iter().collect();
    skipped.sort_by_key(|s| std::cmp::Reverse(*s.1));
    let warnings = skipped.iter().take(6).map(|(why, n)| f!("{} dilewati: {why}", "{} skipped: {why}", fmt::files(**n))).collect();
    Dialog { title, body: body.trim().into(), warnings, color: pal().mint, ..Dialog::blank() }
}

/// Lanjutkan riwayat dari masa aplikasi ini masih bernama SapuDisk. Catatan lamanya dibiarkan di tempatnya.
pub fn adopt_history(old: &str, new: &str) {
    if win::exists(new) || !win::exists(old) {
        return;
    }
    if let Some((dir, _)) = new.rsplit_once('\\') {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::copy(old, new);
}

/// Baca bagian terakhir riwayat, terbaru dulu. Filenya bisa sangat panjang setelah membersihkan cache.
fn read_history(path: &str) -> Vec<LogLine> {
    use std::io::{Read, Seek, SeekFrom};
    const TAIL: u64 = 1 << 20;
    let Ok(mut f) = std::fs::File::open(path) else { return vec![] };
    let len = f.metadata().map_or(0, |m| m.len());
    let mut bytes = vec![];
    if f.seek(SeekFrom::Start(len.saturating_sub(TAIL))).is_err() || f.read_to_end(&mut bytes).is_err() {
        return vec![];
    }
    let all = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<LogLine> = all
        .lines()
        .skip(usize::from(len > TAIL))
        .filter_map(|l| {
            let mut p = l.trim_start_matches('\u{feff}').splitn(4, '\t');
            let (date, how, size, path) = (p.next()?, p.next()?, p.next()?, p.next()?);
            Some(LogLine { date: date.into(), how: how.into(), size: size.parse().ok()?, path: path.into() })
        })
        .collect();
    lines.reverse();
    lines
}
