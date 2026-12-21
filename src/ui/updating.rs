//! Tombol Update: memeriksa rilis di GitHub, mengunduh, lalu membuka ulang SalDisk yang baru.

use super::*;
use crate::update::{self, Release};

pub enum Status {
    /// Versi Microsoft Store: pembaruannya lewat Store.
    Store,
    Idle,
    Checking,
    Latest,
    Found(Release),
    Failed(String),
}

pub struct Updater {
    pub status: Status,
    pub(super) rx: Option<Receiver<Result<Option<Release>, String>>>,
    /// Versi yang dianggap terpasang. Uji memakai versi lama supaya ada yang lebih baru.
    pub have: [u32; 3],
    /// .exe yang diganti.
    pub target: String,
    /// False pada uji: SalDisk baru tidak dibuka.
    pub relaunch: bool,
}

impl Updater {
    pub fn new(store: bool) -> Updater {
        let target = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        Updater { status: if store { Status::Store } else { Status::Idle }, rx: None, have: update::current(), target, relaunch: true }
    }

    pub fn found(&self) -> Option<&Release> {
        match &self.status {
            Status::Found(r) => Some(r),
            _ => None,
        }
    }
}

impl App {
    pub fn check_updates(&mut self, ctx: &egui::Context) {
        if matches!(self.updater.status, Status::Store | Status::Checking) {
            return;
        }
        let (tx, rx) = channel();
        let (have, ctx) = (self.updater.have, ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(update::check(have));
            ctx.request_repaint();
        });
        self.updater.rx = Some(rx);
        self.updater.status = Status::Checking;
    }

    pub(super) fn poll_updates(&mut self) {
        let Some(rx) = &self.updater.rx else { return };
        let status = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Status::Failed(t!("Pemeriksaan berhenti tanpa hasil.", "The check stopped without a result.").into()),
            Ok(Ok(Some(r))) => Status::Found(r),
            Ok(Ok(None)) => Status::Latest,
            Ok(Err(e)) => Status::Failed(e),
        };
        self.updater.rx = None;
        self.updater.status = status;
    }

    pub(super) fn ask_update(&mut self) {
        let Some(r) = self.updater.found().cloned() else { return };
        let mut body = String::new();
        if !r.changes.is_empty() {
            body += t!("Yang berubah:\n", "What changed:\n");
            for c in &r.changes {
                body += &format!("•  {c}\n");
            }
            body += "\n";
        }
        body += &f!(
            "SalDisk {} ({}) diunduh dari GitHub dan diperiksa keasliannya, lalu dibuka ulang. Pengaturan dan riwayat tetap ada.",
            "SalDisk {} ({}) is downloaded from GitHub and verified, then reopened. Your settings and history are kept.",
            r.name(),
            fmt::size(r.size)
        );
        self.dialog = Some(Dialog {
            title: f!("Perbarui ke versi {}?", "Update to version {}?", r.name()),
            body,
            ok: t!("Update sekarang", "Update now"),
            no: t!("Nanti", "Later"),
            color: pal().mint,
            action: Some(Action::Update(Box::new(r))),
            ..Dialog::blank()
        });
    }

    pub(super) fn start_update(&mut self, ctx: &egui::Context, r: Release) {
        let progress = Arc::new(update::Progress::default());
        progress.total.store(r.size, Relaxed);
        let (tx, rx) = channel();
        let (p, ctx2, target, name) = (progress.clone(), ctx.clone(), self.updater.target.clone(), r.name());
        std::thread::spawn(move || {
            let _ = tx.send(update::install(&r, &p, &target));
            ctx2.request_repaint();
        });
        self.started = Instant::now();
        self.seen = 0.0;
        self.job = Some(Job::Update { progress, rx, version: name });
    }

    /// Hasil pemasangan: buka SalDisk yang baru lalu tutup yang ini.
    pub(super) fn finish_update(&mut self, ctx: &egui::Context, done: Result<(), String>, version: String, cancelled: bool) {
        match done {
            Ok(()) => {
                self.updater.status = Status::Latest;
                if self.updater.relaunch && win::launch(&self.updater.target, update::DONE, false) {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return;
                }
                let body = f!("Versi {version} sudah terpasang. Tutup SalDisk lalu buka lagi untuk memakainya.", "Version {version} is installed. Close SalDisk and open it again to use it.");
                self.dialog = Some(Dialog::notice(t!("SalDisk sudah diperbarui", "SalDisk was updated"), body, pal().mint));
            }
            Err(e) => {
                self.dialog = Some(if cancelled {
                    Dialog::notice(t!("Pembaruan dibatalkan", "Update cancelled"), t!("SalDisk yang sekarang tidak diubah.", "Your current SalDisk was not changed.").into(), pal().ink)
                } else {
                    Dialog {
                        title: t!("Pembaruan gagal", "The update failed").into(),
                        body: e + t!("\n\nSalDisk yang sekarang tidak diubah.", "\n\nYour current SalDisk was not changed."),
                        ok: t!("Buka GitHub", "Open GitHub"),
                        no: t!("Tutup", "Close"),
                        color: pal().coral,
                        action: Some(Action::Visit(update::PAGE.into())),
                        ..Dialog::blank()
                    }
                });
            }
        }
    }

    /// Dialog pertama setelah dibuka ulang oleh pembaruan.
    pub fn updated(&mut self) {
        let body = t!("Pengaturan dan riwayat Anda tetap ada.", "Your settings and history are kept.").into();
        self.dialog = Some(Dialog::notice(&f!("SalDisk sudah versi {}", "SalDisk is now version {}", env!("CARGO_PKG_VERSION")), body, pal().mint));
    }

    /// Kartu kecil di menu samping selama ada versi baru.
    pub(super) fn update_card(&mut self, ui: &Ui, r: Rect) {
        let Some(rel) = self.updater.found() else { return };
        let name = rel.name();
        let p = ui.painter();
        rounded(p, r, 10.0, pal().mint.gamma_multiply(pal().tint), Stroke::NONE);
        glyph(p, pos2(r.left() + 22.0, r.center().y), icon::DOWNLOAD, 17.0, pal().mint);
        let b = Rect::from_center_size(pos2(r.right() - 46.0, r.center().y), vec2(80.0, 32.0));
        let room = b.left() - r.left() - 50.0;
        line(p, r.left() + 42.0, r.center().y - 9.0, t!("Versi baru", "New version"), bold(13.0), pal().ink, room);
        line(p, r.left() + 42.0, r.center().y + 9.0, &name, text(12.5), pal().muted, room);
        if button(ui, b, "update", None, "Update", Look::Solid(pal().mint), !self.busy()).on_hover_text(f!("Perbarui ke SalDisk {name}", "Update to SalDisk {name}")).clicked() {
            self.ask_update();
        }
    }

    /// Kartu versi di Pengaturan: keadaan pembaruan dan tombolnya.
    pub(super) fn update_settings(&mut self, ui: &Ui, a: Rect) {
        let p = ui.painter();
        logo(p, Rect::from_center_size(pos2(a.left() + 20.0, a.center().y), vec2(40.0, 40.0)), 1.0);
        let (note, color) = match &self.updater.status {
            Status::Store => (t!("Diperbarui otomatis lewat Microsoft Store.", "Updated automatically by the Microsoft Store.").to_string(), pal().muted),
            Status::Idle => (t!("Belum diperiksa.", "Not checked yet.").into(), pal().muted),
            Status::Checking => (t!("Memeriksa pembaruan di GitHub…", "Checking GitHub for updates…").into(), pal().muted),
            Status::Latest => (t!("Ini versi terbaru.", "This is the latest version.").into(), pal().muted),
            Status::Found(r) => (f!("Versi {} tersedia.", "Version {} is available.", r.name()), pal().mint),
            Status::Failed(e) => (e.clone(), pal().coral),
        };
        let store = matches!(self.updater.status, Status::Store);
        let found = self.updater.found().is_some();
        let label = if found { "Update" } else { t!("Periksa sekarang", "Check now") };
        let look = if found { Look::Solid(pal().mint) } else { Look::Ghost };
        let w = if store { 0.0 } else { button_width(ui, None, label, look).max(130.0) };
        let room = a.width() - 58.0 - w - 18.0;
        line(p, a.left() + 58.0, a.center().y - 11.0, &f!("SalDisk versi {}", "SalDisk version {}", env!("CARGO_PKG_VERSION")), bold(14.5), pal().ink, room);
        line(p, a.left() + 58.0, a.center().y + 11.0, &note, text(13.0), color, room);
        if store {
            return;
        }
        let b = Rect::from_center_size(pos2(a.right() - w / 2.0, a.center().y), vec2(w, 36.0));
        let free = !self.busy() && !matches!(self.updater.status, Status::Checking);
        if button(ui, b, "periksa pembaruan", None, label, look, free).clicked() {
            if found {
                self.ask_update();
            } else {
                self.check_updates(ui.ctx());
            }
        }
    }

    /// Saklar pemeriksaan otomatis.
    pub(super) fn update_switch(&mut self, ui: &Ui, a: Rect) {
        let p = ui.painter();
        chip(p, Rect::from_center_size(pos2(a.left() + 20.0, a.center().y), vec2(40.0, 40.0)), icon::SYNC, pal().ink);
        let room = a.width() - 58.0 - 60.0;
        let name = t!("Periksa pembaruan saat dibuka", "Check for updates on start");
        line(p, a.left() + 58.0, a.center().y - 11.0, name, bold(14.5), pal().ink, room);
        let what = t!("Hanya menghubungi GitHub. Selain untuk pembaruan, SalDisk tidak memakai internet.", "Only contacts GitHub. Apart from updates, SalDisk does not use the internet.");
        line(p, a.left() + 58.0, a.center().y + 11.0, what, text(13.0), pal().muted, room);
        let s = Rect::from_center_size(pos2(a.right() - 22.0, a.center().y), vec2(44.0, 24.0));
        if switch(ui, s, "pembaruan otomatis", self.settings.updates, name).clicked() {
            self.settings.updates = !self.settings.updates;
            self.save_settings();
        }
    }
}
