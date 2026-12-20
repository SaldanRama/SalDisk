//! Halaman Performa: startup, monitor beban, copot program, kesehatan, dan jadwal bersih.

use crate::relocate::Moved;
use super::motion::*;
use super::theme::*;
use super::widgets::*;
use super::*;
use crate::health::{self, Check, Part, State};
use crate::monitor::{AppLoad, Sampler, Snapshot};
use crate::programs::{self, Leftover, Program};
use crate::schedule::{self, Plan};
use crate::startup::{self, Advice, Hives, Item, Source};
use crate::sys;
use std::collections::VecDeque;
use std::sync::mpsc::sync_channel;

/// Lama gerakan setelah tiap pengukuran. Sengaja singkat: halaman pengukur beban tidak boleh ikut membebani.
const PULSE: f32 = 0.2;

/// Nilai yang sedang dihitung di thread lain.
pub struct Later<T> {
    rx: Option<Receiver<T>>,
    pub value: Option<T>,
}

impl<T: Send + 'static> Later<T> {
    fn empty() -> Later<T> {
        Later { rx: None, value: None }
    }

    fn start(&mut self, ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
        self.rx = Some(rx);
    }

    /// True tepat saat nilainya baru datang.
    fn arrived(&mut self) -> bool {
        match self.rx.as_ref().map(|r| r.try_recv()) {
            Some(Ok(v)) => {
                self.value = Some(v);
                self.rx = None;
                true
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.rx = None;
                false
            }
            _ => false,
        }
    }

    pub fn waiting(&self) -> bool {
        self.rx.is_some()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum LoadSort {
    Ram,
    Cpu,
    Io,
}

#[derive(Clone, Copy, PartialEq)]
enum ProgramSort {
    Size,
    Opened,
    Name,
}

enum ProgramNews {
    List(Vec<Program>),
    Size((bool, bool, String), u64),
    Done,
}

pub struct Perf {
    pub hives: Hives,
    /// Folder pengaturan SalDisk.
    dir: String,

    pub startup: Later<[Vec<Item>; 2]>,
    services: bool,
    item: usize,

    watch: Option<Receiver<Snapshot>>,
    pub load: Option<Snapshot>,
    trail: VecDeque<[f32; 3]>,
    /// Kapan pengukuran terakhir masuk.
    beat: Instant,
    load_sort: LoadSort,
    order: Vec<String>,
    closing: Option<(AppLoad, Instant)>,

    news: Option<Receiver<ProgramNews>>,
    pub programs: Vec<Program>,
    query: String,
    program_sort: ProgramSort,
    rows: Vec<usize>,
    program: Option<(bool, bool, String)>,
    /// Program yang uninstaller-nya sedang terbuka, dan kapan entrinya hilang.
    removing: Option<(Program, Option<Instant>)>,
    leftovers: Later<(Program, Vec<Leftover>)>,

    pub health: Later<Vec<Check>>,

    /// Program yang sekarang tinggal di drive lain.
    pub moved: Vec<Moved>,

    pub plan: Plan,
    saved: Plan,
    last: Option<(i64, u64, u64)>,
}

impl Perf {
    pub fn new(hives: Hives, dir: String) -> Perf {
        let plan = Plan::load(&dir);
        Perf {
            hives,
            startup: Later::empty(),
            services: false,
            item: 0,
            watch: None,
            load: None,
            trail: VecDeque::new(),
            beat: Instant::now(),
            load_sort: LoadSort::Ram,
            order: vec![],
            closing: None,
            news: None,
            programs: vec![],
            query: String::new(),
            program_sort: ProgramSort::Size,
            rows: vec![],
            program: None,
            removing: None,
            leftovers: Later::empty(),
            health: Later::empty(),
            moved: vec![],
            saved: plan.clone(),
            plan,
            last: None,
            dir,
        }
    }

    #[cfg(test)]
    pub fn settled(&self) -> bool {
        !self.startup.waiting() && !self.health.waiting() && self.news.is_none() && !self.leftovers.waiting()
    }
}

fn watch(ctx: &egui::Context) -> Receiver<Snapshot> {
    // Kapasitas satu: bila jendela diperkecil, pengukuran ikut berhenti.
    let (tx, rx) = sync_channel(1);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let mut s = Sampler::default();
        s.sample();
        let mut pause = Duration::from_millis(600);
        loop {
            std::thread::sleep(pause);
            pause = Duration::from_secs(2);
            if tx.send(s.sample()).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    });
    rx
}

fn advice_look(a: Advice) -> (&'static str, Color32) {
    match a {
        Advice::Optional => (t!("Aman dimatikan", "Safe to turn off"), pal().mint),
        Advice::Depends => (t!("Ada fungsi yang hilang", "Some features will stop"), pal().amber),
        Advice::Keep => (t!("Sebaiknya dibiarkan", "Better left on"), pal().steel),
        Advice::Locked => (t!("Dilindungi", "Protected"), pal().steel),
        Advice::Unknown => (t!("Belum dikenal", "Not recognized"), pal().blue),
    }
}

fn state_look(s: State) -> (&'static str, Color32, char) {
    match s {
        State::Good => (t!("Baik", "Good"), pal().mint, icon::CHECK),
        State::Watch => (t!("Perhatikan", "Watch"), pal().amber, icon::WARNING),
        State::Bad => (t!("Bermasalah", "Problem"), pal().coral, icon::WARNING),
        State::Unknown => (t!("Tidak terbaca", "Unreadable"), pal().steel, icon::INFO),
    }
}

fn percent(v: f32) -> String {
    if v < 9.95 { fmt::decimal(format!("{v:.1}%")) } else { format!("{v:.0}%") }
}

fn opened(p: &Program) -> String {
    p.opened.map_or(t!("tidak tercatat", "not recorded").into(), fmt::ago)
}

pub(super) fn say(ui: &mut Ui, s: &str, font: egui::FontId, ink: Color32) {
    ui.add(egui::Label::new(egui::RichText::new(s).font(font).color(ink)).wrap_mode(egui::TextWrapMode::Wrap));
}

pub(super) fn facts(ui: &mut Ui, list: &[(&str, String)]) {
    for (name, value) in list.iter().filter(|f| !f.1.is_empty()) {
        ui.add_space(10.0);
        say(ui, name, text(12.5), pal().muted);
        ui.add_space(2.0);
        say(ui, value, text(14.0), pal().ink);
    }
}

/// Pemberitahuan dengan lingkaran berputar selama isinya masih dibaca.
fn loading(ui: &Ui, r: Rect, s: &str) {
    if enabled(ui.ctx()) {
        comet(ui.painter(), r.center() - vec2(0.0, 34.0), 15.0, 3.0, turn(ui.ctx(), 0.9), 0.6, pal().ink);
    }
    wait_note(ui, r, s);
}

fn wait_note(ui: &Ui, r: Rect, s: &str) {
    center(ui.painter(), r.center(), s, text(14.0), pal().muted);
}

/// Isi panel rincian yang bisa digulir.
pub(super) fn detail<R>(ui: &mut Ui, r: Rect, id: impl std::hash::Hash, add: impl FnOnce(&mut Ui, f32) -> R) -> R {
    panel(ui.painter(), r);
    ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink2(vec2(20.0, 18.0))).id_salt(id), |ui| {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let w = ui.available_width() - 6.0;
            ui.set_max_width(w);
            add(ui, w)
        })
    })
    .inner
    .inner
}

impl App {
    /// Dipanggil setiap gambar: mulai dan hentikan pekerjaan halaman, terima hasilnya.
    pub(super) fn poll_perf(&mut self, ctx: &egui::Context) {
        let page = if self.busy() { None } else { Some(self.page) };
        let f = &mut self.perf;
        // Isi yang baru datang muncul berurutan; pembacaan ulang cukup mengganti angkanya.
        let first = [f.startup.value.is_none(), f.health.value.is_none()];
        let came = [f.startup.arrived(), f.health.arrived()];
        if first[0] && came[0] || first[1] && came[1] {
            self.filled = Instant::now();
        }

        // Pengukuran hanya berjalan selama halamannya terbuka.
        if page != Some(Page::Monitor) {
            f.watch = None;
            f.closing = None;
        } else if f.watch.is_none() {
            f.watch = Some(watch(ctx));
        }
        if let Some(Ok(s)) = f.watch.as_ref().map(|w| w.try_recv()) {
            let part = s.ram as f32 / s.ram_total.max(1) as f32 * 100.0;
            f.beat = Instant::now();
            if f.trail.is_empty() {
                self.filled = f.beat;
            }
            f.trail.push_back([s.cpu, part, s.io as f32]);
            if f.trail.len() > 60 {
                f.trail.pop_front();
            }
            if let Some((app, since)) = f.closing.take() {
                let alive = s.apps.iter().find(|a| a.key == app.key && a.pids.iter().any(|p| app.pids.contains(p)));
                if let Some(a) = alive {
                    if since.elapsed() < Duration::from_secs(5) || self.dialog.is_some() {
                        f.closing = Some((app, since));
                    } else {
                        self.dialog = Some(kill_dialog(a, t!("Program ini belum menutup. Mungkin ia menunggu Anda menyimpan pekerjaan, atau tetap aktif di dekat jam.", "This program has not closed yet. It may be waiting for you to save your work, or it stays active near the clock.")));
                    }
                }
            }
            f.load = Some(s);
        }

        // Daftar program, lalu ukuran sebenarnya satu per satu.
        let mut sort = false;
        while let Some(n) = f.news.as_ref().map(|n| n.try_recv()) {
            match n {
                Ok(ProgramNews::List(l)) => {
                    f.programs = l;
                    self.filled = Instant::now();
                    sort = true;
                }
                Ok(ProgramNews::Size(key, bytes)) => {
                    if let Some(p) = f.programs.iter_mut().find(|p| p.key == key) {
                        p.size = bytes;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Ok(ProgramNews::Done) | Err(TryRecvError::Disconnected) => {
                    f.news = None;
                    sort = true;
                    break;
                }
            }
        }
        if sort {
            self.sort_programs();
        }
        self.poll_removal(ctx);
    }

    /// Dipanggil saat halaman dibuka.
    pub(super) fn enter_perf(&mut self, page: Page, ctx: &egui::Context) {
        match page {
            Page::Startup => self.load_startup(ctx),
            Page::Programs => {
                self.perf.moved = relocate::list(&self.perf.dir);
                self.fate = None;
                if self.perf.programs.is_empty() && self.perf.news.is_none() {
                    self.load_programs(ctx);
                }
            }
            Page::Health => self.load_health(ctx),
            Page::Schedule => {
                self.perf.saved = Plan::load(&self.perf.dir);
                self.perf.plan = self.perf.saved.clone();
                self.perf.last = schedule::last(&self.perf.dir);
            }
            _ => {}
        }
    }

    /// Baca ulang isi yang teksnya bergantung pada bahasa.
    pub(super) fn reload_perf(&mut self, ctx: &egui::Context) {
        if self.perf.startup.value.is_some() {
            self.load_startup(ctx);
        }
        if self.perf.health.value.is_some() {
            self.load_health(ctx);
        }
        (self.perf.load, self.perf.watch, self.fate) = (None, None, None);
    }

    // ------------------------------------------------------------ startup

    fn load_startup(&mut self, ctx: &egui::Context) {
        let h = self.perf.hives.clone();
        self.perf.startup.start(ctx, move || {
            let _com = win::Com::new();
            [startup::programs(&h), startup::services(&h)]
        });
    }

    pub(super) fn page_startup(&mut self, ui: &mut Ui) {
        let mut r = ui.max_rect();
        self.header(ui, &mut r, icon::POWER, pal().ink, t!("Startup", "Startup"), t!("Yang jalan sendiri saat Windows menyala. Mematikannya tidak menghapus program.", "What starts by itself with Windows. Turning it off does not remove the program."));
        let Some(lists) = &self.perf.startup.value else {
            if self.perf.startup.waiting() {
                return loading(ui, r, t!("Membaca daftar startup…", "Reading the startup list…"));
            }
            return wait_note(ui, r, t!("Daftar startup tidak bisa dibaca.", "The startup list could not be read."));
        };
        let mut bar = cut_top(&mut r, 36.0);
        cut_top(&mut r, 12.0);
        let mut services = self.perf.services;
        let names = [f!("Program ({})", "Programs ({})", lists[0].len()), f!("Layanan ({})", "Services ({})", lists[1].len())];
        let used = segments(ui, bar.min, 36.0, "jenis", &[(false, &names[0]), (true, &names[1])], &mut services, pal().ink);
        cut_left(&mut bar, used + 16.0);
        let list = &lists[services as usize];
        let on = list.iter().filter(|i| i.on).count();
        line(ui.painter(), bar.left(), bar.center().y, &f!("{on} menyala. Perubahan berlaku saat Windows dinyalakan lagi.", "{on} turned on. Changes apply the next time Windows starts."), text(13.0), pal().muted, bar.width());
        if services != self.perf.services {
            self.perf.services = services;
            self.perf.item = 0;
            self.filled = Instant::now();
        }

        let (base, show) = (ui.opacity(), Reveal::new(ui.ctx(), self.filled));
        let side = cut_right(&mut r, 310.0);
        cut_right(&mut r, 14.0);
        panel(ui.painter(), r);
        let mut flip = None;
        let mut pick = self.perf.item.min(list.len().saturating_sub(1));
        if list.is_empty() {
            wait_note(ui, r, t!("Tidak ada yang jalan sendiri di sini.", "Nothing starts by itself here."));
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink2(vec2(1.0, 13.0))).id_salt(("startup", services)), |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 52.0, list.len(), |ui, range| {
                let top = range.start;
                for i in range {
                    let it = &list[i];
                    let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), egui::Sense::hover());
                    let slot = show.place(ui, base, i - top, slot);
                    if row(ui, slot, i, pick == i, pal().ink, &it.title).clicked() {
                        pick = i;
                    }
                    let (label, color) = advice_look(it.advice);
                    let y = slot.center().y;
                    let p = ui.painter();
                    let c = if it.source == Source::Service { icon::SETTINGS } else { icon::APPS };
                    chip(p, Rect::from_center_size(pos2(slot.left() + 34.0, y), vec2(32.0, 32.0)), c, if it.on { pal().ink } else { pal().faint });
                    let w = slot.width() - 62.0 - 76.0;
                    line(p, slot.left() + 62.0, y - 10.0, &it.title, text(14.0), if it.on { pal().ink } else { pal().muted }, w);
                    line(p, slot.left() + 62.0, y + 11.0, label, text(12.5), color, w);
                    let knob = Rect::from_center_size(pos2(slot.right() - 38.0, y), vec2(40.0, 22.0));
                    if it.advice == Advice::Locked {
                        glyph(p, knob.center(), icon::LOCK, 13.0, pal().faint);
                    } else if switch(ui, knob, ("saklar", i), it.on, &f!("Saklar {}", "Switch for {}", it.title)).clicked() {
                        pick = i;
                        flip = Some(i);
                    }
                }
            });
        });
        self.perf.item = pick;

        let shown = list.get(pick).cloned();
        let open = detail(ui, side, ("rincian startup", services, pick), |ui, w| {
            let it = shown.as_ref()?;
            let (label, color) = advice_look(it.advice);
            say(ui, &it.title, bold(16.0), pal().ink);
            ui.add_space(8.0);
            say(ui, label, bold(13.5), color);
            ui.add_space(8.0);
            say(ui, &it.note, text(14.0), pal().ink);
            let from = match it.source {
                Source::Run { machine: false, .. } => t!("Pengaturan akun Anda", "Your account settings"),
                Source::Run { .. } => t!("Pengaturan untuk semua pengguna", "Settings for all users"),
                Source::Folder { machine: false } => t!("Folder Startup Anda", "Your Startup folder"),
                Source::Folder { .. } => t!("Folder Startup semua pengguna", "Startup folder for all users"),
                Source::Store => t!("Aplikasi Microsoft Store", "Microsoft Store app"),
                Source::Service => t!("Layanan latar belakang", "Background service"),
            };
            ui.add_space(6.0);
            facts(ui, &[(t!("Pembuat", "Publisher"), it.company.clone()), (t!("Asal", "Source"), from.into()), (t!("Nama entri", "Entry name"), it.id.clone()), (t!("Program", "Programs"), it.program.clone())]);
            if it.program.contains('\\') {
                ui.add_space(18.0);
                let (b, _) = ui.allocate_exact_size(vec2(w.min(230.0), 36.0), egui::Sense::hover());
                if button(ui, b, "lokasi startup", Some(icon::OPEN), t!("Buka lokasi file", "Open file location"), Look::Ghost, true).clicked() {
                    return Some(it.program.clone());
                }
            }
            None
        });
        if let Some(path) = open {
            if !pages::reveal(&path) {
                self.dialog = Some(Dialog::notice(t!("File tidak ditemukan", "File not found"), t!("Programnya sudah dihapus atau dipindahkan.", "The program was deleted or moved.").into(), pal().coral));
            }
        }
        if let Some(i) = flip {
            self.ask_flip(i);
        }
    }

    fn ask_flip(&mut self, i: usize) {
        let list = self.perf.startup.value.as_ref().map(|l| &l[self.perf.services as usize]);
        let Some(it) = list.and_then(|l| l.get(i)).cloned() else { return };
        if it.needs_admin && !self.admin {
            let body = f!("{} diatur untuk semua pengguna, jadi Windows meminta izin administrator. SalDisk akan ditutup lalu dibuka lagi di halaman ini.", "{} is set for all users, so Windows asks for administrator permission. SalDisk will close and reopen on this page.", it.title);
            self.dialog = Some(Dialog { title: t!("Perlu izin administrator", "Administrator permission needed").into(), body, ok: t!("Buka ulang", "Reopen"), color: pal().ink, action: Some(Action::Elevate), ..Dialog::blank() });
        } else if it.on && it.advice != Advice::Optional {
            let body = f!("{}\n\nBisa dinyalakan lagi kapan saja dari halaman ini.", "{}\n\nYou can turn it back on from this page at any time.", it.note);
            let title = f!("Matikan {} saat startup?", "Turn off {} at startup?", it.title);
            self.dialog = Some(Dialog { title, body, ok: t!("Matikan", "Turn off"), color: pal().amber, action: Some(Action::Flip(Box::new(it))), ..Dialog::blank() });
        } else {
            self.flip(&it);
        }
    }

    pub(super) fn flip(&mut self, it: &Item) {
        let done = startup::set(&self.perf.hives, it, !it.on);
        let now = self.perf.startup.value.iter_mut().flatten().flatten().find(|x| x.id == it.id && x.source == it.source);
        if let Some(x) = now.filter(|_| done) {
            x.on = !it.on;
        }
        if !done {
            let body = f!("Windows menolak perubahan pada {}. Tidak ada yang berubah.", "Windows refused to change {}. Nothing was changed.", it.title);
            self.dialog = Some(Dialog::notice(t!("Tidak bisa diubah", "Could not be changed"), body, pal().coral));
        }
    }

    // ------------------------------------------------------------ monitor beban

    pub(super) fn page_monitor(&mut self, ui: &mut Ui) {
        let mut r = ui.max_rect();
        self.header(ui, &mut r, icon::SCAN, pal().ink, t!("Monitor beban", "Load monitor"), t!("Diperbarui tiap dua detik. Proses dari program yang sama digabung menjadi satu baris.", "Updates every two seconds. Processes of the same program are combined into one row."));
        let f = &mut self.perf;
        let Some(s) = &f.load else { return loading(ui, r, t!("Mengukur…", "Measuring…")) };
        let (base, show) = (ui.opacity(), Reveal::new(ui.ctx(), self.filled));
        let beat = since(ui.ctx(), f.beat, PULSE);

        let tiles = cut_top(&mut r, 96.0);
        cut_top(&mut r, 14.0);
        let w = (tiles.width() - 28.0) / 3.0;
        let used = s.ram as f32 / s.ram_total.max(1) as f32;
        let hot = |v: f32| if v > 0.9 { pal().coral } else if v > 0.75 { pal().amber } else { pal().steel };
        let top = f.trail.iter().map(|t| t[2]).fold(1.0e6, f32::max);
        let [top] = glide(ui.ctx(), ui.id().with("skala"), [top], PULSE);
        let cards = [
            ("CPU", percent(s.cpu), fmt::processes(s.processes as u64), 100.0, hot(s.cpu / 100.0)),
            ("RAM", fmt::size(s.ram), f!("dari {}", "of {}", fmt::size(s.ram_total)), 100.0, hot(used)),
            (t!("Baca dan tulis", "Disk activity"), f!("{}/dtk", "{}/s", fmt::size(s.io)), t!("semua program", "all programs").into(), top, pal().steel),
        ];
        for (i, (name, value, note, max, color)) in cards.into_iter().enumerate() {
            let t = Rect::from_min_size(tiles.min + vec2(i as f32 * (w + 14.0), 0.0), vec2(w, tiles.height()));
            let t = show.place(ui, base, 2 * i, t);
            let p = ui.painter();
            panel(p, t);
            line(p, t.left() + 18.0, t.top() + 21.0, name, text(13.0), pal().muted, w - 36.0);
            line(p, t.left() + 18.0, t.top() + 47.0, &value, display(22.0), pal().ink, w * 0.5);
            line(p, t.left() + 18.0, t.top() + 74.0, &note, text(12.5), pal().muted, w * 0.45);
            let chart = Rect::from_min_max(pos2(t.left() + w * 0.52, t.top() + 20.0), pos2(t.right() - 16.0, t.bottom() - 16.0));
            let values: Vec<f32> = f.trail.iter().map(|t| t[i] / max).collect();
            spark(p, chart, &values, 60, beat, color);
        }
        ui.set_opacity(base);

        let mut bar = cut_top(&mut r, 36.0);
        cut_top(&mut r, 12.0);
        let label = line(ui.painter(), bar.left(), bar.center().y, t!("Urutkan menurut", "Sort by"), text(13.0), pal().muted, 120.0);
        cut_left(&mut bar, label + 12.0);
        let mut by = f.load_sort;
        segments(ui, bar.min, 36.0, "urut beban", &[(LoadSort::Ram, "RAM"), (LoadSort::Cpu, "CPU"), (LoadSort::Io, t!("Baca dan tulis", "Disk activity"))], &mut by, pal().ink);

        panel(ui.painter(), r);
        // Urutan ditahan selama mouse berada di daftar, supaya baris tidak bergeser tepat saat diklik.
        let held = ui.rect_contains_pointer(r) && by == f.load_sort && !f.order.is_empty();
        f.load_sort = by;
        let mut apps: Vec<&AppLoad> = s.apps.iter().collect();
        let weight = |a: &AppLoad| match by {
            LoadSort::Ram => a.ram as f64,
            LoadSort::Cpu => a.cpu as f64,
            LoadSort::Io => a.io as f64,
        };
        apps.sort_by(|a, b| weight(b).total_cmp(&weight(a)).then(b.ram.cmp(&a.ram)));
        if held {
            let at: HashMap<&str, usize> = f.order.iter().enumerate().map(|(i, k)| (k.as_str(), i)).collect();
            apps.sort_by_key(|a| at.get(a.key.as_str()).copied().unwrap_or(usize::MAX));
        }
        f.order = apps.iter().map(|a| a.key.clone()).collect();

        let head = cut_top(&mut r, 34.0);
        let right = head.right() - 24.0;
        let (close_x, io_x, cpu_x, ram_x) = (right - 84.0, right - 104.0, right - 214.0, right - 300.0);
        let p = ui.painter();
        line(p, head.left() + 24.0, head.center().y, t!("Program", "Programs"), text(12.5), pal().muted, 200.0);
        for (x, name) in [(ram_x, "RAM"), (cpu_x, "CPU"), (io_x, t!("Baca dan tulis", "Disk activity"))] {
            line_right(p, x, head.center().y, name, text(12.5), pal().muted);
        }
        p.hline(head.x_range(), head.bottom(), Stroke::new(1.0_f32, pal().line));
        let mut ask = None;
        let total = s.ram_total.max(1) as f32;
        ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink2(vec2(1.0, 6.0))).id_salt("beban"), |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 44.0, apps.len(), |ui, range| {
                let top = range.start;
                for (i, a) in apps[range].iter().enumerate() {
                    let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), egui::Sense::hover());
                    let slot = show.place(ui, base, 3 + i, slot);
                    // Baris yang berganti urutan bergeser ke tempat barunya, jadi mudah diikuti mata.
                    let now = (top + i) as f32;
                    let [from, part] = glide(ui.ctx(), egui::Id::new(("beban", &a.key)), [now, a.ram as f32 / total], PULSE);
                    let slot = slot.translate(vec2(0.0, snap(ui.ctx(), (from - now).clamp(-1.0, 1.0) * 44.0)));
                    let y = slot.center().y;
                    let p = ui.painter();
                    let name_w = ram_x - 96.0 - slot.left() - 24.0;
                    let many = fmt::processes(a.pids.len() as u64);
                    line(p, slot.left() + 24.0, y - 9.0, &a.title, text(14.0), pal().ink, name_w);
                    line(p, slot.left() + 24.0, y + 10.0, &many, text(12.0), pal().muted, name_w);
                    line_right(p, ram_x, y - 5.0, &fmt::size(a.ram), display(14.0), pal().ink);
                    meter(p, Rect::from_min_size(pos2(ram_x - 76.0, y + 9.0), vec2(76.0, 4.0)), part * show.grow(), pal().steel);
                    line_right(p, cpu_x, y, &percent(a.cpu), text(13.5), if a.cpu >= 10.0 { pal().amber } else if a.cpu < 0.05 { pal().muted } else { pal().ink });
                    let io = if a.io < 1024 { "0".into() } else { f!("{}/dtk", "{}/s", fmt::size(a.io)) };
                    line_right(p, io_x, y, &io, text(13.5), if a.io < 1024 { pal().muted } else { pal().ink });
                    let b = Rect::from_min_size(pos2(close_x, y - 15.0), vec2(84.0, 30.0));
                    if a.system {
                        glyph(p, b.center(), icon::LOCK, 13.0, pal().faint);
                    } else {
                        ui.push_id(&a.key, |ui| {
                            let resp = button(ui, b, "tutup", None, t!("Tutup", "Close"), Look::Ghost, true);
                            let name = f!("Tutup {}", "Close {}", a.title);
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
                            if resp.clicked() {
                                ask = Some((*a).clone());
                            }
                        });
                    }
                    ui.painter().hline(slot.x_range().shrink(14.0), slot.bottom(), Stroke::new(1.0_f32, pal().line.gamma_multiply(0.5)));
                }
            });
        });
        if let Some(a) = ask {
            self.dialog = Some(if a.windowed {
                let body = t!("SalDisk meminta program menutup, sama seperti menekan tombol X. Simpan dulu pekerjaan Anda di sana.", "SalDisk asks the program to close, just like pressing the X button. Save your work there first.");
                let title = f!("Tutup {}?", "Close {}?", a.title);
                let list = vec![format!("{}, {} RAM", fmt::processes(a.pids.len() as u64), fmt::size(a.ram))];
                Dialog { title, list, body: body.into(), ok: t!("Tutup program", "Close program"), color: pal().amber, action: Some(Action::Close(Box::new(a))), ..Dialog::blank() }
            } else {
                kill_dialog(&a, t!("Program ini berjalan tanpa jendela, jadi hanya bisa dihentikan paksa.", "This program runs without a window, so it can only be forced to stop."))
            });
        }
    }

    pub(super) fn close_app(&mut self, a: AppLoad) {
        sys::ask_close(&a.pids);
        self.perf.closing = Some((a, Instant::now()));
    }

    pub(super) fn kill_app(&mut self, a: &AppLoad) {
        // Sebagian proses bisa ikut berhenti bersama induknya, jadi yang dinilai adalah siapa yang masih tersisa.
        a.pids.iter().for_each(|p| {
            sys::kill(p.0, p.1);
        });
        std::thread::sleep(Duration::from_millis(150));
        let left = sys::processes().iter().filter(|p| a.pids.contains(&(p.pid, p.born))).count();
        if left > 0 {
            let body = f!("{left} proses {} tidak bisa dihentikan. Coba buka SalDisk sebagai administrator.", "{left} processes of {} could not be stopped. Try opening SalDisk as administrator.", a.title);
            self.dialog = Some(Dialog::notice(t!("Windows menolak", "Windows refused"), body, pal().coral));
        }
    }

    // ------------------------------------------------------------ copot program

    fn load_programs(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let (h, env, ctx) = (self.perf.hives.clone(), self.c.env.clone(), ctx.clone());
        std::thread::spawn(move || {
            let list = programs::list(&h);
            let _ = tx.send(ProgramNews::List(list.clone()));
            ctx.request_repaint();
            for p in &list {
                if let Some(bytes) = programs::measured(p, &list, &env) {
                    if tx.send(ProgramNews::Size(p.key.clone(), bytes)).is_err() {
                        return;
                    }
                    ctx.request_repaint_after(Duration::from_millis(200));
                }
            }
            let _ = tx.send(ProgramNews::Done);
            ctx.request_repaint();
        });
        self.perf.news = Some(rx);
    }

    fn sort_programs(&mut self) {
        let f = &mut self.perf;
        let q = f.query.trim().to_lowercase();
        let all = &f.programs;
        f.rows = (0..all.len()).filter(|&i| q.is_empty() || format!("{} {}", all[i].title, all[i].company).to_lowercase().contains(&q)).collect();
        let name = |i: usize| all[i].title.to_lowercase();
        match f.program_sort {
            ProgramSort::Size => f.rows.sort_by_key(|&i| (std::cmp::Reverse(all[i].size), name(i))),
            ProgramSort::Opened => f.rows.sort_by_key(|&i| (all[i].opened.unwrap_or(i64::MAX), std::cmp::Reverse(all[i].size))),
            ProgramSort::Name => f.rows.sort_by_key(|&i| name(i)),
        }
        if !f.rows.iter().any(|&i| Some(&all[i].key) == f.program.as_ref()) {
            f.program = f.rows.first().map(|&i| all[i].key.clone());
        }
    }

    pub(super) fn page_programs(&mut self, ui: &mut Ui) {
        let mut r = ui.max_rect();
        let top = self.header(ui, &mut r, icon::PACKAGE, pal().ink, t!("Copot program", "Uninstall programs"), t!("Copot dengan uninstaller resminya, atau pindahkan foldernya ke drive lain.", "Remove programs with their own uninstaller, or move their folder to another drive."));
        let b = Rect::from_min_size(pos2(top.right() - 150.0, top.top() + 5.0), vec2(150.0, 36.0));
        let store = button(ui, b, "store", Some(icon::SETTINGS), t!("Aplikasi Store", "Store apps"), Look::Ghost, true);
        if store.on_hover_text(t!("Aplikasi dari Microsoft Store dicopot lewat Pengaturan Windows", "Microsoft Store apps are removed through Windows Settings")).clicked() {
            win::launch("ms-settings:appsfeatures", "", false);
        }
        if self.perf.programs.is_empty() {
            if self.perf.news.is_some() {
                return loading(ui, r, t!("Membaca daftar program…", "Reading the program list…"));
            }
            return wait_note(ui, r, t!("Tidak ada program yang tercatat.", "No programs are registered."));
        }
        let mut bar = cut_top(&mut r, 36.0);
        cut_top(&mut r, 12.0);
        let mut by = self.perf.program_sort;
        let sorts = [(ProgramSort::Size, t!("Terbesar", "Largest")), (ProgramSort::Opened, t!("Lama tak dibuka", "Not opened lately")), (ProgramSort::Name, t!("Nama", "Name"))];
        let used = segments(ui, bar.min, 36.0, "urut program", &sorts, &mut by, pal().ink);
        cut_left(&mut bar, used + 12.0);
        let typed = pages::search_box(ui, cut_left(&mut bar, 230.0), "cari program", t!("Cari program", "Search programs"), &mut self.perf.query);
        if typed || by != self.perf.program_sort {
            self.perf.program_sort = by;
            self.sort_programs();
        }
        let (base, show) = (ui.opacity(), Reveal::new(ui.ctx(), self.filled));
        let f = &self.perf;
        let total: u64 = f.rows.iter().map(|&i| f.programs[i].size).sum();
        let note = if f.news.is_some() { t!("Menghitung ukuran…", "Measuring sizes…").into() } else { f!("{} program, {}", "{} programs, {}", f.rows.len(), fmt::size(total)) };
        if bar.width() > 130.0 {
            line_right(ui.painter(), bar.right(), bar.center().y, &note, text(13.0), pal().muted);
        }

        let side = cut_right(&mut r, 310.0);
        cut_right(&mut r, 14.0);
        panel(ui.painter(), r);
        let mut pick = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink2(vec2(1.0, 13.0))).id_salt("program"), |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 52.0, f.rows.len(), |ui, range| {
                for (n, &i) in f.rows[range].iter().enumerate() {
                    let x = &f.programs[i];
                    let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), egui::Sense::hover());
                    let slot = show.place(ui, base, n, slot);
                    if row(ui, slot, &x.key, f.program.as_ref() == Some(&x.key), pal().ink, &x.title).clicked() {
                        pick = Some(x.key.clone());
                    }
                    let p = ui.painter();
                    let y = slot.center().y;
                    let size = if x.size > 0 { fmt::size(x.size) } else { t!("tidak diketahui", "unknown").into() };
                    let size_w = line_right(p, slot.right() - 18.0, y - 10.0, &size, if x.size > 0 { display(14.5) } else { text(12.5) }, if x.size > 0 { pal().ink } else { pal().muted });
                    let ago = if x.opened.is_some() { opened(x) } else { String::new() };
                    let ago_w = line_right(p, slot.right() - 18.0, y + 11.0, &ago, text(12.5), pal().muted);
                    let w = slot.width() - 36.0 - 18.0 - size_w.max(ago_w);
                    line(p, slot.left() + 20.0, y - 10.0, &x.title, text(14.0), pal().ink, w);
                    line(p, slot.left() + 20.0, y + 11.0, &x.company, text(12.5), pal().muted, w);
                }
            });
        });
        if f.rows.is_empty() {
            wait_note(ui, r, t!("Tidak ada program yang cocok.", "No matching programs."));
        }

        let shown = f.programs.iter().find(|p| Some(&p.key) == f.program.as_ref()).cloned();
        let lives = |p: &Program| f.moved.iter().find(|m| p.folder.as_ref().is_some_and(|d| rules::norm(d) == rules::norm(&m.from))).cloned();
        let home = shown.as_ref().and_then(lives);
        let blocked = shown.as_ref().and_then(|p| self.fate(p).blocked);
        let f = &self.perf;
        let waiting = f.removing.as_ref().map(|x| x.0.title.clone());
        enum Do {
            Ask(Program),
            Stop,
            Open(String),
            Move(Program),
            Return(Program, Moved),
        }
        let act = detail(ui, side, ("rincian program", &f.program), |ui, w| {
            let x = shown.as_ref()?;
            say(ui, &x.title, bold(16.0), pal().ink);
            if let Some(c) = programs::caution(x) {
                ui.add_space(8.0);
                say(ui, c, text(14.0), pal().amber);
            }
            ui.add_space(4.0);
            let size = if x.size > 0 { fmt::size(x.size) } else { t!("Tidak dicatat oleh program ini", "Not recorded by this program").into() };
            let seen = x.opened.map_or(t!("Tidak tercatat oleh Windows", "Not recorded by Windows").into(), fmt::ago);
            facts(
                ui,
                &[(t!("Ukuran", "Size"), size), (t!("Terakhir dibuka", "Last opened"), seen), (t!("Versi", "Version"), x.version.clone()), (t!("Pembuat", "Publisher"), x.company.clone()), (t!("Folder", "Folder"), x.folder.clone().unwrap_or_default())],
            );
            ui.add_space(18.0);
            let mut act = None;
            if let Some(t) = &waiting {
                say(ui, &f!("Uninstaller {t} sedang terbuka. Selesaikan di jendelanya, lalu SalDisk memeriksa folder sisanya.", "The uninstaller for {t} is open. Finish it in its own window, then SalDisk checks for leftover folders."), text(14.0), pal().ink);
                ui.add_space(12.0);
                let (b, _) = ui.allocate_exact_size(vec2(w.min(230.0), 36.0), egui::Sense::hover());
                if button(ui, b, "berhenti", Some(icon::CLOSE), t!("Tidak jadi menunggu", "Stop waiting"), Look::Ghost, true).clicked() {
                    act = Some(Do::Stop);
                }
            } else if programs::uninstaller(x).is_err() {
                say(ui, t!("Uninstaller program ini sudah tidak ada. Kemungkinan programnya pernah dihapus manual dan hanya catatannya yang tersisa.", "The uninstaller of this program is gone. It was probably deleted by hand and only its entry remains."), text(14.0), pal().muted);
            } else {
                let (b, _) = ui.allocate_exact_size(vec2(w.min(230.0), 40.0), egui::Sense::hover());
                if button(ui, b, "copot", Some(icon::DELETE), t!("Copot program", "Uninstall"), Look::Solid(pal().coral), true).clicked() {
                    act = Some(Do::Ask(x.clone()));
                }
            }
            if let Some(dir) = x.folder.as_ref().filter(|d| win::exists(d)) {
                ui.add_space(8.0);
                let (b, _) = ui.allocate_exact_size(vec2(w.min(230.0), 36.0), egui::Sense::hover());
                if button(ui, b, "folder program", Some(icon::OPEN), t!("Buka folder", "Open folder"), Look::Ghost, true).clicked() {
                    act = Some(Do::Open(dir.clone()));
                }
                ui.add_space(8.0);
                let free = waiting.is_none();
                if let Some(m) = &home {
                    let (b, _) = ui.allocate_exact_size(vec2(w.min(230.0), 36.0), egui::Sense::hover());
                    if button(ui, b, "kembalikan", Some(icon::UNDO), &f!("Kembalikan ke {}", "Move back to {}", &m.from[..2]), Look::Ghost, free).clicked() {
                        act = Some(Do::Return(x.clone(), m.clone()));
                    }
                    ui.add_space(10.0);
                    say(ui, &f!("Sejak {} isinya tinggal di {}", "Since {} its files live in {}", fmt::date(m.at), m.to), text(13.0), pal().blue);
                } else if let Some(why) = blocked {
                    ui.add_space(4.0);
                    say(ui, &f!("Tidak bisa dipindah ke drive lain. {why}", "Cannot move to another drive. {why}"), text(13.0), pal().muted);
                } else {
                    let (b, _) = ui.allocate_exact_size(vec2(w.min(230.0), 36.0), egui::Sense::hover());
                    if button(ui, b, "pindah program", Some(icon::MOVE), t!("Pindah ke drive lain", "Move to another drive"), Look::Ghost, free).clicked() {
                        act = Some(Do::Move(x.clone()));
                    }
                }
            }
            act
        });
        if pick.is_some() {
            self.perf.program = pick;
        }
        match act {
            Some(Do::Open(dir)) => {
                win::launch(&dir, "", false);
            }
            Some(Do::Stop) => self.perf.removing = None,
            Some(Do::Move(x)) => self.ask_relocate(x),
            Some(Do::Return(x, m)) => self.ask_return(x, m),
            Some(Do::Ask(x)) => {
                let body = t!("SalDisk membuka uninstaller resmi program ini. Sebagian uninstaller langsung bekerja tanpa bertanya lagi. Setelah selesai, SalDisk menawarkan untuk membersihkan folder yang tertinggal.", "SalDisk opens this program's own uninstaller. Some uninstallers start right away without asking again. When it is done, SalDisk offers to clean up leftover folders.");
                self.dialog = Some(Dialog {
                    title: f!("Copot {}?", "Uninstall {}?", x.title),
                    body: body.into(),
                    warnings: programs::caution(&x).map(str::to_string).into_iter().collect(),
                    ok: t!("Copot program", "Uninstall"),
                    color: pal().coral,
                    action: Some(Action::Uninstall(Box::new(x))),
                    ..Dialog::blank()
                });
            }
            None => {}
        }
    }

    pub(super) fn uninstall(&mut self, p: Program) {
        let started = programs::uninstaller(&p).is_ok_and(|(exe, args)| win::launch(&exe, &args, false));
        if started {
            self.perf.removing = Some((p, None));
        } else {
            let body = f!("Uninstaller {} tidak bisa dibuka, atau izinnya ditolak. Tidak ada yang berubah.", "The uninstaller for {} could not be opened, or permission was denied. Nothing was changed.", p.title);
            self.dialog = Some(Dialog::notice(t!("Belum dicopot", "Not uninstalled"), body, pal().coral));
        }
    }

    /// Tunggu entri program hilang dari Windows, lalu cari folder sisanya.
    fn poll_removal(&mut self, ctx: &egui::Context) {
        if let Some((p, gone)) = &mut self.perf.removing {
            ctx.request_repaint_after(Duration::from_secs(1));
            if programs::still_there(&self.perf.hives, p) {
                *gone = None;
            } else if gone.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(if self.live { 4 } else { 0 }) {
                // Uninstaller sering masih menghapus file beberapa saat setelah entrinya hilang.
                let (p, h, env) = (p.clone(), self.perf.hives.clone(), self.c.env.clone());
                self.perf.removing = None;
                self.perf.programs.retain(|x| x.key != p.key);
                self.sort_programs();
                self.perf.leftovers.start(ctx, move || {
                    let left = programs::leftovers(&p, &programs::list(&h), &env);
                    (p, left)
                });
            }
        }
        self.perf.leftovers.arrived();
        if self.dialog.is_some() || self.busy() {
            return;
        }
        let Some((p, left)) = self.perf.leftovers.value.take() else { return };
        let title = f!("{} sudah dicopot", "{} was uninstalled", p.title);
        if left.is_empty() {
            self.dialog = Some(Dialog::notice(&title, t!("Tidak ada folder yang tertinggal.", "No folders were left behind.").into(), pal().mint));
            return;
        }
        let choices = left.iter().map(|l| (format!("{}, {}{}", l.path, fmt::size(l.size), if l.data { t!(" (berisi data atau pengaturan)", " (contains data or settings)") } else { "" }), !l.data)).collect();
        self.dialog = Some(Dialog {
            title,
            choices,
            body: t!("Folder di atas tertinggal. Yang dicentang dipindahkan ke Recycle Bin dan masih bisa dikembalikan. Folder berisi data tidak dicentang, karena bisa memuat hasil kerja atau simpanan game Anda.", "The folders above were left behind. Ticked ones go to the Recycle Bin and can still be restored. Folders with data are not ticked, because they may hold your work or saved games.").into(),
            ok: t!("Pindahkan", "Move"),
            color: pal().amber,
            action: Some(Action::Leftovers(Box::new(p), left)),
            ..Dialog::blank()
        });
    }

    pub(super) fn sweep(&mut self, ctx: &egui::Context, p: Program, left: Vec<Leftover>) {
        let (h, env, log) = (self.perf.hives.clone(), self.c.env.clone(), self.log_path.clone());
        self.start_other(ctx, t!("Memindahkan folder sisa", "Moving leftover folders"), move || {
            let (mut done, mut bytes, mut warnings) = (0, 0, vec![]);
            for l in &left {
                match programs::recycle(l, &p, &h, &env, &log) {
                    Ok(()) => {
                        done += 1;
                        bytes += l.size;
                    }
                    Err(why) => warnings.push(f!("{} dilewati: {why}", "{} skipped: {why}", l.path)),
                }
            }
            let title = if done == 0 { t!("Tidak ada folder yang dipindahkan", "No folders were moved").into() } else { f!("{} dipindahkan ke Recycle Bin", "{} moved to the Recycle Bin", fmt::many(done, "folder", "folder", "folders")) };
            let body = if done == 0 { String::new() } else { f!("Ruang {} kembali setelah Recycle Bin dikosongkan.", "You get {} back once the Recycle Bin is emptied.", fmt::size(bytes)) };
            Dialog { title, body, warnings, color: pal().mint, ..Dialog::blank() }
        });
    }

    // ------------------------------------------------------------ kesehatan

    fn load_health(&mut self, ctx: &egui::Context) {
        self.refresh_drives();
        let drives: Vec<_> = self.drives.iter().map(|d| (d.root.clone(), d.label.clone(), d.total, d.free)).collect();
        self.perf.health.start(ctx, move || health::run(&drives));
    }

    pub(super) fn page_health(&mut self, ui: &mut Ui) {
        let mut r = ui.max_rect();
        let list = self.perf.health.value.as_deref().unwrap_or_default();
        let odd = list.iter().filter(|c| matches!(c.state, State::Watch | State::Bad)).count();
        let note = match (list.is_empty(), odd) {
            (true, _) => t!("Membaca catatan dari SSD, baterai, dan Windows.", "Reading records from the SSD, battery and Windows.").into(),
            (_, 0) => t!("Tidak ada yang perlu dikhawatirkan.", "Nothing to worry about.").into(),
            (_, 1) => t!("1 hal perlu perhatian Anda.", "1 thing needs your attention.").into(),
            (_, n) => f!("{n} hal perlu perhatian Anda.", "{n} things need your attention."),
        };
        let top = self.header(ui, &mut r, icon::HEART, if odd > 0 { pal().amber } else { pal().mint }, t!("Kesehatan komputer", "Computer health"), &note);
        let b = Rect::from_min_size(pos2(top.right() - 150.0, top.top() + 5.0), vec2(150.0, 36.0));
        let again = button(ui, b, "periksa ulang", Some(icon::REFRESH), t!("Periksa ulang", "Check again"), Look::Ghost, !self.perf.health.waiting()).clicked();
        if list.is_empty() {
            loading(ui, r, t!("Memeriksa…", "Checking…"));
        } else if self.perf.health.waiting() && enabled(ui.ctx()) {
            comet(ui.painter(), pos2(b.left() - 20.0, b.center().y), 8.0, 2.0, turn(ui.ctx(), 0.9), 0.6, pal().muted);
        }
        let (base, show) = (ui.opacity(), Reveal::new(ui.ctx(), self.filled));
        ui.scope_builder(egui::UiBuilder::new().max_rect(r).id_salt("sehat"), |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let gap = 14.0;
                let columns = if ui.available_width() > 1020.0 { 3 } else { 2 };
                let w = (ui.available_width() - 4.0 - gap * (columns - 1) as f32) / columns as f32;
                for (n, pair) in list.chunks(columns).enumerate() {
                    let rows = pair.iter().map(|c| c.facts.len()).max().unwrap_or(0);
                    let h = 138.0 + if rows > 0 { 12.0 + 24.0 * rows as f32 } else { 0.0 };
                    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + gap), egui::Sense::hover());
                    for (i, c) in pair.iter().enumerate() {
                        let at = line.min + vec2(i as f32 * (w + gap), 0.0);
                        let card = show.place(ui, base, 2 * (n * columns + i), Rect::from_min_size(at, vec2(w, h)));
                        health_card(ui.painter(), card, c, show.grow());
                    }
                }
            });
        });
        if again {
            self.load_health(ui.ctx());
        }
    }

    // ------------------------------------------------------------ jadwal bersih

    pub(super) fn page_schedule(&mut self, ui: &mut Ui) {
        let mut r = ui.max_rect();
        self.header(ui, &mut r, icon::CALENDAR, pal().ink, t!("Jadwal bersih", "Cleanup schedule"), t!("Cache yang Anda pilih dibersihkan sendiri, dengan pemeriksaan yang sama seperti biasa.", "The caches you pick are cleaned automatically, with the same checks as usual."));
        let f = &mut self.perf;
        let foot = cut_bottom(&mut r, 46.0);
        cut_bottom(&mut r, 14.0);

        let card = cut_top(&mut r, 112.0);
        cut_top(&mut r, 14.0);
        panel(ui.painter(), card);
        let p = ui.painter();
        line(p, card.left() + 22.0, card.top() + 30.0, t!("Bersihkan otomatis", "Clean automatically"), bold(15.0), pal().ink, 300.0);
        let state = if f.plan.on {
            t!("Berjalan di latar belakang sekitar pukul 12.00, atau begitu komputer menyala bila saat itu mati.", "Runs in the background around 12:00, or as soon as the computer is on if it was off then.")
        } else {
            t!("Mati. Nyalakan, pilih isinya, lalu simpan.", "Off. Turn it on, pick what to clean, then save.")
        };
        line(p, card.left() + 22.0, card.top() + 53.0, state, text(13.0), pal().muted, card.width() - 110.0);
        let knob = Rect::from_center_size(pos2(card.right() - 44.0, card.top() + 36.0), vec2(44.0, 24.0));
        if switch(ui, knob, "jadwal", f.plan.on, t!("Bersihkan otomatis", "Clean automatically")).clicked() {
            f.plan.on = !f.plan.on;
        }
        let when = [(7, t!("Tiap minggu", "Every week")), (14, t!("Tiap dua minggu", "Every two weeks")), (30, t!("Tiap 30 hari", "Every 30 days"))];
        let used = segments(ui, pos2(card.left() + 20.0, card.top() + 70.0), 32.0, "jarak", &when, &mut f.plan.every_days, pal().ink);
        if let Some((t, bytes, n)) = f.last {
            let s = f!("Terakhir {}: {}, {}", "Last run {}: {}, {}", fmt::ago(t), fmt::size(bytes), fmt::files(n));
            line(ui.painter(), card.left() + 40.0 + used, card.top() + 86.0, &s, text(13.0), pal().muted, card.width() - used - 60.0);
        }

        panel(ui.painter(), r);
        let mut list = r.shrink2(vec2(8.0, 10.0));
        let (base, show) = (ui.opacity(), Reveal::new(ui.ctx(), self.filled));
        let rules: Vec<Rule> = schedule::choices().collect();
        let h = (list.height() / rules.len() as f32).clamp(40.0, 56.0);
        for (i, rule) in rules.iter().enumerate() {
            let slot = cut_top(&mut list, h);
            let slot = show.place(ui, base, i, slot);
            let info = rule.info();
            let on = f.plan.rules.contains(rule);
            if checkbox(ui, Rect::from_min_size(slot.min, vec2(44.0, h)), info.title, on, true, pal().mint, info.title).clicked() {
                let keep = |r: &Rule| if r == rule { !on } else { f.plan.rules.contains(r) };
                f.plan.rules = schedule::choices().filter(keep).collect();
            }
            let p = ui.painter();
            glyph(p, pos2(slot.left() + 58.0, slot.center().y), rule_icon(Some(*rule)), 16.0, if on { pal().mint } else { pal().faint });
            line(p, slot.left() + 82.0, slot.center().y - 9.0, info.title, text(14.0), pal().ink, slot.width() - 96.0);
            line(p, slot.left() + 82.0, slot.center().y + 10.0, info.effect, text(12.5), pal().muted, slot.width() - 96.0);
        }

        ui.set_opacity(base);
        let dirty = f.plan != f.saved;
        let ready = dirty && (!f.plan.on || !f.plan.rules.is_empty());
        let p = ui.painter();
        let hint = if f.plan.on && f.plan.rules.is_empty() {
            t!("Pilih minimal satu kelompok.", "Pick at least one group.")
        } else if dirty {
            t!("Perubahan belum disimpan.", "Changes are not saved yet.")
        } else if f.plan.on {
            t!("Jadwal aktif. File dihapus permanen dan tercatat di Riwayat hapus.", "The schedule is active. Files are deleted for good and listed in Deletion history.")
        } else {
            t!("Tidak ada jadwal yang aktif.", "No schedule is active.")
        };
        line(p, foot.left(), foot.center().y, hint, text(13.5), if dirty { pal().ink } else { pal().muted }, foot.width() - 190.0);
        let b = Rect::from_min_size(pos2(foot.right() - 170.0, foot.top()), vec2(170.0, 46.0));
        if button(ui, b, "simpan jadwal", Some(icon::SAVE), t!("Simpan jadwal", "Save schedule"), Look::Solid(pal().ink), ready).clicked() {
            let dir = f.dir.clone();
            let done = if self.live { schedule::apply(&mut f.plan, &dir) } else { f.plan.save(&dir) };
            if done {
                f.saved = f.plan.clone();
            } else {
                let body = t!("Task Scheduler Windows menolak perubahan. Jadwal sebelumnya tetap berlaku.", "Windows Task Scheduler refused the change. The previous schedule still applies.");
                self.dialog = Some(Dialog::notice(t!("Jadwal tidak tersimpan", "Schedule not saved"), body.into(), pal().coral));
            }
        }
    }
}

fn kill_dialog(a: &AppLoad, why: &str) -> Dialog {
    Dialog {
        title: f!("Hentikan paksa {}?", "Force {} to stop?", a.title),
        list: vec![format!("{}, {} RAM", fmt::processes(a.pids.len() as u64), fmt::size(a.ram))],
        body: why.into(),
        warnings: vec![t!("Pekerjaan yang belum disimpan di program ini akan hilang.", "Unsaved work in this program will be lost.").into()],
        ok: t!("Hentikan paksa", "Force stop"),
        color: pal().coral,
        action: Some(Action::Kill(Box::new(a.clone()))),
        ..Dialog::blank()
    }
}

fn health_card(p: &egui::Painter, r: Rect, c: &Check, grow: f32) {
    panel(p, r);
    let (state, color, mark) = state_look(c.state);
    let what = match c.part {
        Part::Disk => icon::DRIVE,
        Part::Space => icon::MAP,
        Part::Battery => icon::BATTERY,
        Part::Memory => icon::CHIP,
        Part::Heat => icon::HEAT,
        Part::Uptime => icon::CLOCK,
    };
    let x = r.left() + 20.0;
    let w = r.width() - 40.0;
    chip(p, Rect::from_min_size(pos2(x, r.top() + 18.0), vec2(34.0, 34.0)), what, pal().ink);
    let used = line_right(p, r.right() - 20.0, r.top() + 27.0, state, bold(13.0), color);
    glyph(p, pos2(r.right() - 20.0 - used - 12.0, r.top() + 27.5), mark, 12.0, color);
    line(p, x + 46.0, r.top() + 26.0, &c.title, text(13.0), pal().muted, w - 46.0 - used - 28.0);
    line(p, x + 46.0, r.top() + 46.0, &c.value, display(17.0), pal().ink, w - 46.0);
    if let Some(f) = c.fraction {
        meter(p, Rect::from_min_size(pos2(x, r.top() + 66.0), vec2(w, 5.0)), f * grow, if c.state == State::Good { pal().steel } else { color });
    }
    para(p, pos2(x, r.top() + 82.0), &c.verdict, text(13.5), pal().ink, w);
    let mut y = r.top() + 146.0;
    for (name, value) in &c.facts {
        line(p, x, y, name, text(13.0), pal().muted, w * 0.5);
        line_right(p, r.right() - 20.0, y, value, text(13.0), pal().ink);
        y += 24.0;
    }
}
