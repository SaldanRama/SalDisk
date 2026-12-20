//! Perkenalan saat pertama dibuka, dan halaman Pengaturan.

use super::motion::*;
use super::theme::*;
use super::widgets::*;
use super::*;
use crate::growth;
use crate::lang::Lang;
use crate::settings::Theme;

const STEPS: usize = 5;

/// (ikon, nama, keterangan) tiga contoh file untuk satu status.
type Samples = [(char, &'static str, &'static str); 3];

fn samples(level: Level) -> Samples {
    match level {
        Level::Safe => [
            (icon::GLOBE, t!("Cache browser", "Browser cache"), t!("Dibuat ulang saat situs dibuka", "Rebuilt when you open sites")),
            (icon::CLOCK, t!("File sementara", "Temporary files"), t!("Sisa kerja program", "Leftovers from programs")),
            (icon::DOWNLOAD, t!("Sisa installer pembaruan", "Update installer leftovers"), t!("Diunduh lagi bila perlu", "Downloaded again if needed")),
        ],
        Level::Unused => [
            (icon::PACKAGE, "Setup_2023.exe", t!("Installer lama", "Old installer")),
            (icon::ARCHIVE, t!("Tugas akhir.zip", "Final project.zip"), t!("Sudah pernah diekstrak", "Already extracted")),
            (icon::VIDEO, t!("liburan (1).mp4", "holiday (1).mp4"), t!("Duplikat", "Duplicate")),
        ],
        Level::Review => [
            (icon::VIDEO, t!("Pernikahan.mp4", "Wedding.mp4"), t!("Video pribadi", "Personal video")),
            (icon::BRUSH, "Logo.psd", t!("Hasil kerja Anda", "Your own work")),
            (icon::SAVE, t!("Cadangan ponsel.bak", "Phone backup.bak"), t!("Bisa jadi satu-satunya salinan", "May be the only copy")),
        ],
        Level::Protected => [
            (icon::CHIP, "Windows", t!("Komputer membutuhkannya", "Your computer needs it")),
            (icon::APPS, t!("Program terpasang", "Installed programs"), t!("Dicopot lewat Copot program", "Removed through Uninstall programs")),
            (icon::DATABASE, t!("Data aplikasi", "App data"), t!("Berisi pengaturan dan login", "Holds settings and sign-ins")),
        ],
    }
}

/// (arti singkat, butir penjelasan) sebuah status.
fn meaning(level: Level) -> (&'static str, [&'static str; 3]) {
    match level {
        Level::Safe => (
            t!("Boleh dihapus kapan saja, tanpa efek samping.", "You can delete it any time, with no side effects."),
            [
                t!("Isinya cache dan file sementara. Program membuatnya lagi sendiri saat dibutuhkan.", "These are caches and temporary files. Programs make them again when needed."),
                t!("Dokumen, foto, password, dan pengaturan Anda tidak pernah masuk ke kelompok ini.", "Your documents, photos, passwords and settings are never in this group."),
                t!("Dihapus permanen, jadi ruangnya langsung kembali.", "Deleted for good, so you get the space back right away."),
            ],
        ),
        Level::Unused => (
            t!("Dugaan SalDisk, bukan kepastian. Lihat dulu.", "A guess by SalDisk, not a certainty. Take a look first."),
            [
                t!("Installer lama, arsip yang sudah diekstrak, dan file yang ada salinannya.", "Old installers, archives you already extracted, and files that have another copy."),
                t!("Alasannya tertulis di setiap file, jadi Anda bisa menilai sendiri.", "Every file shows the reason, so you can judge for yourself."),
                t!("Masuk ke Recycle Bin, jadi masih bisa dikembalikan.", "It goes to the Recycle Bin, so you can still restore it."),
            ],
        ),
        Level::Review => (
            t!("File pribadi yang besar. Hanya Anda yang tahu nilainya.", "Large personal files. Only you know what they are worth."),
            [
                t!("Video, foto, proyek, dan cadangan yang Anda buat atau simpan sendiri.", "Videos, photos, projects and backups you made or saved yourself."),
                t!("Besar bukan berarti tidak berguna. SalDisk hanya menunjukkan letaknya.", "Large does not mean useless. SalDisk only shows you where they are."),
                t!("Ingin tetap menyimpannya? Pindahkan ke drive lain.", "Want to keep them? Move them to another drive."),
            ],
        ),
        Level::Protected => (
            t!("Dikunci. Tidak bisa dihapus dari SalDisk.", "Locked. It cannot be deleted from SalDisk."),
            [
                t!("Windows, program, dan data aplikasi. Menghapus satu filenya bisa merusak yang lain.", "Windows, programs and app data. Deleting one file can break the rest."),
                t!("Setiap file disertai petunjuk cara yang benar bila Anda ingin mengecilkannya.", "Each file explains the right way to make it smaller."),
                t!("File lain yang tidak dikenali SalDisk di area ini juga ikut dikunci.", "Anything SalDisk does not recognize in these areas is locked too."),
            ],
        ),
    }
}

impl App {
    /// Langkah pertama adalah sambutan, lalu satu langkah untuk tiap status.
    pub(super) fn show_intro(&mut self, ctx: &egui::Context) {
        let Some(step) = self.intro else { return };
        let mut go = step as i64;
        if !self.opening() {
            ctx.input(|i| {
                go += i.key_pressed(Key::ArrowRight) as i64 - i.key_pressed(Key::ArrowLeft) as i64;
                if i.key_pressed(Key::Escape) {
                    go = STEPS as i64;
                }
            });
        }
        let mut scan = false;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(pal().bg)).show(ctx, |ui| {
            let full = ui.max_rect();
            let mut r = Rect::from_center_size(full.center(), vec2((full.width() - 120.0).min(980.0), (full.height() - 110.0).min(590.0)));
            let mut foot = cut_bottom(&mut r, 46.0);
            cut_bottom(&mut r, 22.0);
            let (base, show) = (ui.opacity(), Reveal::new(ctx, self.filled));
            let half = r.width() * 0.45;
            let left = cut_left(&mut r, half);
            cut_left(&mut r, 44.0);

            let levels = [Level::Safe, Level::Unused, Level::Review, Level::Protected];
            let level = step.checked_sub(1).map(|i| levels[i.min(3)]);
            let color = level.map_or(pal().ink, level_color);
            // Bidang kiri berganti warna dengan halus mengikuti artinya.
            let tone = glide_color(ctx, egui::Id::new("perkenalan"), level.map_or(pal().steel, level_color), 0.35);
            rounded(ui.painter(), left, 24.0, pal().panel.lerp_to_gamma(tone, if pal().dark { 0.13 } else { 0.10 }), Stroke::NONE);

            match level {
                None => {
                    self.welcome_picture(ui, left);
                    self.welcome_text(ui, r, show, base);
                }
                Some(level) => {
                    level_picture(ui, left, level, show, base);
                    let (short, points) = meaning(level);
                    let mut y = r.top() + (r.height() - 400.0).max(0.0) / 2.0;
                    let a = show.place(ui, base, 0, Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 46.0)));
                    line(ui.painter(), a.left(), a.center().y, level_name(level), display(32.0), color, a.width());
                    y += 62.0;
                    let a = show.place(ui, base, 2, Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 60.0)));
                    y += para(ui.painter(), a.min, short, bold(17.0), pal().ink, a.width()) + 26.0;
                    for (i, s) in points.into_iter().enumerate() {
                        let a = show.place(ui, base, 4 + 2 * i, Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 60.0)));
                        ui.painter().circle_filled(a.min + vec2(4.0, 11.0), 3.5, color);
                        y += para(ui.painter(), a.min + vec2(22.0, 0.0), s, text(15.0), pal().ink, a.width() - 22.0) + 16.0;
                    }
                    ui.set_opacity(base);
                }
            }

            // Bawah: titik langkah di kiri, tombol di kanan.
            let last = step + 1 == STEPS;
            for i in 0..STEPS {
                let [w] = glide(ctx, egui::Id::new(("titik", i)), [if i == step { 26.0 } else { 8.0 }], 0.25);
                let x = foot.left() + 4.0 + i as f32 * 18.0 + if i > step { 18.0 } else { 0.0 };
                let dot = Rect::from_min_size(pos2(x, foot.center().y - 4.0), vec2(w, 8.0));
                rounded(ui.painter(), dot, 4.0, if i == step { color } else { pal().track }, Stroke::NONE);
            }
            let next = if last { t!("Pindai sekarang", "Scan now") } else { t!("Lanjut", "Next") };
            let look = Look::Solid(color);
            let icon = last.then_some(icon::SCAN);
            let w = button_width(ui, icon, next, look).max(130.0);
            if button(ui, cut_right(&mut foot, w), "lanjut", icon, next, look, true).clicked() {
                if last {
                    scan = true;
                }
                go += 1;
            }
            cut_right(&mut foot, 10.0);
            if step > 0 {
                let w = button_width(ui, None, t!("Kembali", "Back"), Look::Ghost);
                if button(ui, cut_right(&mut foot, w), "kembali", None, t!("Kembali", "Back"), Look::Ghost, true).clicked() {
                    go -= 1;
                }
                cut_right(&mut foot, 10.0);
            }
            let skip = if last { t!("Nanti saja", "Later") } else { t!("Lewati", "Skip") };
            let w = button_width(ui, None, skip, Look::Ghost);
            if button(ui, cut_right(&mut foot, w), "lewati", None, skip, Look::Ghost, true).clicked() {
                go = STEPS as i64;
            }
        });
        if go != step as i64 {
            self.filled = Instant::now();
            self.intro = Some(go.max(0) as usize).filter(|&s| s < STEPS);
            ctx.request_repaint();
            if self.intro.is_none() {
                self.settings.welcomed = true;
                self.save_settings();
                self.turned = Instant::now();
                if scan {
                    self.start_scan(ctx);
                }
            }
        }
    }

    fn welcome_picture(&self, ui: &mut Ui, left: Rect) {
        let p = ui.painter().with_clip_rect(left);
        let c = left.center();
        let looks = stage::looks(u32::MAX);
        let still = !enabled(ui.ctx());
        let time = if still { 4.0 } else { 3.0 + self.born.elapsed().as_secs_f32() };
        let outer = left.width() * 0.44;
        stage::Swarm { center: c, inner: 70.0, outer, time, looks: &looks, count: 16, color: pal().mint, alpha: 1.0, quiet: Rect::NOTHING }.draw(&p);
        ring(&p, c, 70.0, 7.0, 1.0, &[(0.30, pal().mint), (0.24, pal().amber), (0.26, pal().blue), (0.20, pal().steel)]);
        logo(&p, Rect::from_center_size(c, vec2(78.0, 78.0)), 1.0);
        if !still {
            ui.ctx().request_repaint_after(FRAME);
        }
    }

    fn welcome_text(&mut self, ui: &mut Ui, r: Rect, show: Reveal, base: f32) {
        let mut y = r.top() + (r.height() - 360.0).max(0.0) / 2.0;
        let a = show.place(ui, base, 0, Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 46.0)));
        line(ui.painter(), a.left(), a.center().y, t!("Selamat datang di SalDisk", "Welcome to SalDisk"), display(32.0), pal().ink, a.width());
        y += 62.0;
        let a = show.place(ui, base, 2, Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 60.0)));
        let what = t!(
            "SalDisk mencari apa yang memenuhi disk, lalu membaginya menjadi empat kelompok. Kenali artinya dulu, supaya Anda tahu mana yang boleh dihapus.",
            "SalDisk finds what fills your disk and sorts it into four groups. Learn what they mean first, so you know what is fine to delete."
        );
        y += para(ui.painter(), a.min, what, text(15.5), pal().ink, a.width()) + 30.0;
        let a = show.place(ui, base, 4, Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 62.0)));
        self.pick_lang(ui, a);
        let a = show.place(ui, base, 6, Rect::from_min_size(pos2(r.left(), y + 80.0), vec2(r.width(), 62.0)));
        self.pick_theme(ui, a);
        let a = show.place(ui, base, 8, Rect::from_min_size(pos2(r.left(), y + 162.0), vec2(r.width(), 40.0)));
        para(ui.painter(), a.min, t!("Keduanya bisa diganti kapan saja di Pengaturan.", "You can change both at any time in Settings."), text(13.5), pal().muted, a.width());
        ui.set_opacity(base);
    }

    fn pick_lang(&mut self, ui: &mut Ui, r: Rect) {
        // Nama bahasa selalu ditulis dalam bahasanya sendiri, supaya tetap bisa ditemukan bila salah pilih.
        line(ui.painter(), r.left(), r.top() + 9.0, t!("Bahasa", "Language"), text(13.0), pal().muted, r.width());
        let mut v = self.settings.lang;
        segments(ui, pos2(r.left(), r.top() + 24.0), 36.0, "bahasa", &[(Lang::Id, "Bahasa Indonesia"), (Lang::En, "English")], &mut v, pal().ink);
        if v != self.settings.lang {
            self.settings.lang = v;
            self.change_language(ui.ctx());
        }
    }

    fn pick_theme(&mut self, ui: &mut Ui, r: Rect) {
        line(ui.painter(), r.left(), r.top() + 9.0, t!("Tampilan", "Appearance"), text(13.0), pal().muted, r.width());
        let mut v = self.settings.look;
        let options = [(Theme::System, t!("Ikuti Windows", "Follow Windows")), (Theme::Light, t!("Terang", "Light")), (Theme::Dark, t!("Gelap", "Dark"))];
        segments(ui, pos2(r.left(), r.top() + 24.0), 36.0, "tampilan", &options, &mut v, pal().ink);
        if v != self.settings.look {
            self.settings.look = v;
            self.save_settings();
            self.apply_look(ui.ctx());
        }
    }

    // ------------------------------------------------------------ halaman Pengaturan

    pub(super) fn page_settings(&mut self, ui: &mut Ui) {
        let mut r = ui.max_rect();
        self.header(ui, &mut r, icon::SETTINGS, pal().ink, t!("Pengaturan", "Settings"), t!("Tersimpan di komputer ini saja.", "Stored on this computer only."));
        let (base, show) = (ui.opacity(), Reveal::new(ui.ctx(), self.filled));
        let mut n = 0;
        let mut card = |ui: &mut Ui, h: f32| {
            let slot = cut_top(&mut r, h);
            cut_top(&mut r, 12.0);
            let slot = show.place(ui, base, n, slot);
            n += 2;
            panel(ui.painter(), slot);
            slot.shrink2(vec2(24.0, 18.0))
        };

        let a = card(ui, 104.0);
        let half = a.width() / 2.0;
        self.pick_lang(ui, Rect::from_min_size(a.min, vec2(half, a.height())));
        self.pick_theme(ui, Rect::from_min_size(a.min + vec2(half, 0.0), vec2(half, a.height())));

        let mut act = None;
        let rows = [
            (icon::INFO, t!("Perkenalan", "Introduction"), t!("Penjelasan arti Aman dihapus, Mungkin tak terpakai, Periksa dulu, dan Dilindungi.", "Explains Safe to delete, Possibly unused, Review first and Protected.").to_string(), t!("Lihat lagi", "Show again"), true),
            (icon::GROWTH, t!("Catatan pindaian", "Scan records"), {
                let (n, bytes) = self.growth.stored();
                if n == 0 {
                    t!("Belum ada. Dibuat setiap kali selesai memindai, untuk halaman Apa yang bertambah.", "None yet. Made after every scan, for the What grew page.").to_string()
                } else {
                    f!("{} tersimpan, {}. Berisi nama dan ukuran folder, tanpa isi file.", "{} stored, {}. They hold folder names and sizes, never file contents.", fmt::count(n as u64), fmt::size(bytes))
                }
            }, t!("Hapus catatan", "Delete records"), self.growth.stored().0 > 0),
        ];
        for (i, (c, name, what, label, on)) in rows.into_iter().enumerate() {
            let a = card(ui, 80.0);
            chip(ui.painter(), Rect::from_center_size(pos2(a.left() + 20.0, a.center().y), vec2(40.0, 40.0)), c, pal().ink);
            let w = button_width(ui, None, label, Look::Ghost).max(130.0);
            let room = a.width() - 58.0 - w - 18.0;
            line(ui.painter(), a.left() + 58.0, a.center().y - 11.0, name, bold(14.5), pal().ink, room);
            line(ui.painter(), a.left() + 58.0, a.center().y + 11.0, &what, text(13.0), pal().muted, room);
            let b = Rect::from_center_size(pos2(a.right() - w / 2.0, a.center().y), vec2(w, 36.0));
            if button(ui, b, name, None, label, Look::Ghost, on).clicked() {
                act = Some(i);
            }
        }

        let a = card(ui, 80.0);
        logo(ui.painter(), Rect::from_center_size(pos2(a.left() + 20.0, a.center().y), vec2(40.0, 40.0)), 1.0);
        line(ui.painter(), a.left() + 58.0, a.center().y - 11.0, &f!("SalDisk versi {}", "SalDisk version {}", env!("CARGO_PKG_VERSION")), bold(14.5), pal().ink, 400.0);
        line(ui.painter(), a.left() + 58.0, a.center().y + 11.0, t!("Tidak mengirim data apa pun ke internet.", "Sends nothing to the internet."), text(13.0), pal().muted, 500.0);
        ui.set_opacity(base);
        match act {
            Some(0) => {
                self.intro = Some(0);
                self.filled = Instant::now();
            }
            Some(_) => {
                growth::clear(&self.data_dir());
                self.growth = growth::State::load(&self.data_dir());
                self.growth.compare(self.result.as_ref());
            }
            None => {}
        }
    }
}

/// Contoh file yang termasuk sebuah status.
fn level_picture(ui: &mut Ui, left: Rect, level: Level, show: Reveal, base: f32) {
    let color = level_color(level);
    let w = (left.width() - 64.0).min(330.0);
    let x = left.center().x - w / 2.0;
    let mut y = left.center().y - 190.0;
    let a = show.place(ui, base, 0, Rect::from_min_size(pos2(left.center().x - 42.0, y), vec2(84.0, 84.0)));
    rounded(ui.painter(), a, 24.0, color, Stroke::NONE);
    glyph(ui.painter(), a.center(), level_icon(level), 38.0, pal().on_color);
    y += 112.0;
    center(ui.painter(), pos2(left.center().x, y), t!("Contohnya", "For example"), text(13.0), pal().muted);
    y += 18.0;
    for (i, (c, name, what)) in samples(level).into_iter().enumerate() {
        let a = show.place(ui, base, 3 + 2 * i, Rect::from_min_size(pos2(x, y), vec2(w, 70.0)));
        panel(ui.painter(), a);
        chip(ui.painter(), Rect::from_center_size(pos2(a.left() + 36.0, a.center().y), vec2(40.0, 40.0)), c, color);
        line(ui.painter(), a.left() + 68.0, a.center().y - 11.0, name, bold(14.0), pal().ink, w - 84.0);
        line(ui.painter(), a.left() + 68.0, a.center().y + 11.0, what, text(13.0), pal().muted, w - 84.0);
        y += 80.0;
    }
    ui.set_opacity(base);
}
