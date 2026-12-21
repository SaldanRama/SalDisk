//! Isi tiap halaman.

use super::motion::*;
use super::theme::*;
use super::widgets::*;
use super::*;
use crate::rules::Place;
use crate::scan::Dir;

/// Perpindahan di peta folder: kotak yang diklik membesar mengisi peta, atau sebaliknya saat naik.
pub enum Zoom {
    In(Rect),
    Out(u32),
}

/// Letak `b` bila `area` dipindahkan dan diregangkan menjadi `to`.
fn carry(b: Rect, area: Rect, to: Rect) -> Rect {
    let scale = to.size() / area.size();
    Rect::from_min_max(to.min + (b.min - area.min) * scale, to.min + (b.max - area.min) * scale)
}

impl App {
    /// Kepala halaman: ikon, judul, penjelasan. Mengembalikan area tempat angka di sisi kanan.
    pub(super) fn header(&self, ui: &Ui, r: &mut Rect, c: char, color: Color32, title: &str, note: &str) -> Rect {
        let top = cut_top(r, 48.0);
        cut_top(r, 18.0);
        chip(ui.painter(), Rect::from_min_size(top.min, vec2(48.0, 48.0)), c, color);
        line(ui.painter(), top.left() + 64.0, top.top() + 14.0, title, display(24.0), pal().ink, top.width() - 260.0);
        line(ui.painter(), top.left() + 64.0, top.top() + 38.0, note, text(13.5), pal().muted, top.width() - 250.0);
        top
    }

    // ------------------------------------------------------------ sebelum pindai

    pub(super) fn page_start(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        let w = 620.0f32.min(full.width());
        let c = pos2(full.center().x, full.top() + (full.height() * 0.27).max(130.0));
        let (base, show) = (ui.opacity(), Reveal::new(ui.ctx(), self.filled));
        let p = ui.painter();
        ring(p, c, 84.0, 16.0, show.grow(), &[(0.12, pal().mint), (0.12, pal().amber), (0.20, pal().blue), (0.32, pal().faint)]);
        glyph(p, c, icon::DRIVE, 44.0, pal().ink);

        let x = full.center().x - w / 2.0;
        let mut y = c.y + 136.0;
        center(p, pos2(full.center().x, y), t!("Cari tahu apa yang memenuhi disk Anda", "Find out what is filling your disk"), display(28.0), pal().ink);
        y += 30.0;
        center(p, pos2(full.center().x, y), t!("Pemindaian hanya membaca. Tidak ada yang dihapus sebelum Anda menyetujuinya.", "Scanning only reads. Nothing is deleted until you approve it."), text(14.5), pal().muted);
        y += 36.0;
        let rows = [
            (Level::Safe, t!("Temp, cache, dan sisa installer yang dibuat ulang otomatis", "Temp files, caches and installer leftovers that come back on their own")),
            (Level::Unused, t!("Installer lama, duplikat, dan arsip yang sudah diekstrak", "Old installers, duplicates and archives you already extracted")),
            (Level::Review, t!("File pribadi yang besar, keputusan ada di Anda", "Large personal files, the decision is yours")),
            (Level::Protected, t!("Windows, program, dan data aplikasi. Tidak bisa dihapus dari sini", "Windows, programs and app data. Cannot be deleted from here")),
        ];
        for (i, (l, what)) in rows.into_iter().enumerate() {
            let r = show.place(ui, base, 2 + 2 * i, Rect::from_min_size(pos2(x, y), vec2(w, 40.0)));
            let p = ui.painter();
            glyph(p, pos2(x + 16.0, r.center().y), level_icon(l), 18.0, level_color(l));
            line(p, x + 42.0, r.center().y, level_name(l), bold(14.0), level_color(l), 160.0);
            line(p, x + 206.0, r.center().y, what, text(14.0), pal().ink, w - 206.0);
            y += 38.0;
        }
        ui.set_opacity(base);
        y += 20.0;
        let names: Vec<&str> = self.drives.iter().filter(|d| d.on).map(|d| d.root.trim_end_matches('\\')).collect();
        let label = if names.is_empty() { t!("Pilih drive di kiri bawah", "Pick a drive at the bottom left").to_string() } else { f!("Pindai {}", "Scan {}", names.join(t!(" dan ", " and "))) };
        let b = Rect::from_center_size(pos2(full.center().x, y + 24.0), vec2(220.0, 48.0));
        if button(ui, b, "mulai", Some(icon::SCAN), &label, Look::Solid(pal().ink), !names.is_empty()).clicked() {
            self.start_scan(ui.ctx());
        }
    }

    // ------------------------------------------------------------ sedang bekerja

    pub(super) fn page_busy(&mut self, ui: &mut Ui) {
        if matches!(self.job, Some(Job::Carry { .. } | Job::Clean { how: How::Move(_), .. })) {
            return self.page_moving(ui);
        }
        let full = ui.max_rect();
        let mut looks = vec![];
        let (title, fraction, counts, at, color) = match &self.job {
            Some(Job::Scan { progress, expected, .. }) => {
                let bytes = progress.bytes.load(Relaxed);
                let counts = f!("{} diperiksa, {}", "{} checked, {}", fmt::files(progress.files.load(Relaxed)), fmt::size(bytes));
                let at = progress.current.lock().map(|c| c.clone()).unwrap_or_default();
                looks.extend(stage::looks(progress.kinds.load(Relaxed)));
                (t!("Memindai", "Scanning"), (bytes as f32 / (*expected).max(1) as f32).min(0.99), counts, at, pal().ink)
            }
            Some(Job::Clean { progress, how, .. }) => {
                let recycle = matches!(how, How::Bin);
                let (done, total) = (progress.done.load(Relaxed), progress.total.load(Relaxed));
                let counts = f!("{} dari {}", "{} of {}", fmt::count(done), fmt::files(total));
                looks.extend(stage::looks(0));
                let title = if recycle { t!("Memindahkan ke Recycle Bin", "Moving to the Recycle Bin") } else { t!("Membersihkan", "Cleaning up") };
                (title, done as f32 / total.max(1) as f32, counts, String::new(), if recycle { pal().amber } else { pal().mint })
            }
            Some(Job::Update { progress, version, .. }) => {
                let (done, total) = (progress.done.load(Relaxed), progress.total.load(Relaxed));
                let counts = f!("{} dari {}", "{} of {}", fmt::size(done), fmt::size(total));
                looks.extend(stage::looks(0));
                let at = f!("SalDisk {version} dari GitHub", "SalDisk {version} from GitHub");
                (t!("Mengunduh pembaruan", "Downloading the update"), done as f32 / total.max(1) as f32, counts, at, pal().mint)
            }
            Some(Job::Other { title, .. }) => {
                let p = ui.painter();
                let turn = self.started.elapsed().as_secs_f32() * 0.6;
                let c = pos2(full.center().x, full.top() + full.height() * 0.40);
                arc(p, c, 60.0, 8.0, 0.0, 1.0, pal().track);
                comet(p, c, 60.0, 8.0, turn, 0.45, pal().ink);
                center(p, c + vec2(0.0, 104.0), title, display(22.0), pal().ink);
                return;
            }
            Some(Job::Carry { .. }) | None => return,
        };
        self.seen = if self.animate { self.seen + (fraction - self.seen) * 0.10 } else { fraction };
        let fraction = self.seen;
        let p = ui.painter().with_clip_rect(full.expand2(vec2(28.0, 24.0)));
        let c = pos2(full.center().x, full.top() + (full.height() * 0.37).max(214.0));
        const RADIUS: f32 = 88.0;
        // Tanpa animasi, file-filenya tetap digambar, hanya diam di tempat.
        let time = if self.animate { self.started.elapsed().as_secs_f32() } else { 4.0 };
        let enter = if self.animate { ease(time / 0.6) } else { 1.0 };
        let outer = (full.width() * 0.36).min(330.0);
        let mut y = (c.y + 232.0).min(full.bottom() - 128.0);
        let quiet = Rect::from_center_size(pos2(c.x, y + 28.0), vec2(440.0, 84.0));
        stage::Swarm { center: c, inner: RADIUS + 4.0, outer, time, looks: &looks, count: 26, color, alpha: enter, quiet }.draw(&p);
        p.circle_filled(c, RADIUS - 4.0, pal().bg);
        ring(&p, c, RADIUS - 6.0, 12.0, 1.0, &[(fraction, color)]);
        if self.animate {
            // Kilau kecil yang berlari di cincin menandakan pekerjaan masih berjalan.
            comet(&p, c, RADIUS - 20.0, 2.0, time * 0.45, 0.45, color.gamma_multiply(0.6));
        }
        center(&p, c, &format!("{}%", (fraction * 100.0) as u32), display(34.0), pal().ink);

        center(&p, pos2(c.x, y), title, display(24.0), pal().ink);
        y += 32.0;
        center(&p, pos2(c.x, y), &counts, text(15.0), pal().ink);
        y += 25.0;
        let g = elide(&p, &at, text(12.5), pal().muted, 620.0);
        p.galley(pos2(c.x - g.size().x / 2.0, y - g.size().y / 2.0), g, pal().muted);
        let b = Rect::from_center_size(pos2(c.x, y + 44.0), vec2(126.0, 38.0));
        if button(ui, b, "batalkan", Some(icon::CLOSE), t!("Batalkan", "Cancel"), Look::Ghost, true).clicked() {
            self.cancel();
        }
    }

    // ------------------------------------------------------------ ringkasan

    pub(super) fn page_overview(&mut self, ui: &mut Ui) {
        let Some(res) = &self.result else { return };
        let mut r = ui.max_rect();
        let secs = res.elapsed.as_secs_f32();
        let took = if secs < 90.0 { f!("{secs:.0} detik", "{secs:.0} seconds") } else { fmt::decimal(f!("{:.1} menit", "{:.1} minutes", secs / 60.0)) };
        let mut note = f!("{} diperiksa dalam {took}", "{} checked in {took}", fmt::files(res.files));
        if res.denied > 0 {
            note += &f!(", {} folder terkunci", ", {} locked folders", fmt::count(res.denied));
        }
        let top = self.header(ui, &mut r, icon::HOME, pal().ink, t!("Ringkasan", "Overview"), &note);
        let mut go = self.growth_button(ui, top).then_some(Page::Growth);

        let t = &self.totals;
        let scanned = self.drives.iter().filter(|d| res.roots.contains(&d.root));
        let (total, free) = scanned.fold((0, 0), |(a, b), d| (a + d.total, b + d.free));
        let other = (total - free).saturating_sub(t.safe + t.unused + t.review);
        let parts = [
            (level_color(Level::Safe), t!("Aman dihapus", "Safe to delete"), t.safe),
            (level_color(Level::Unused), t!("Mungkin tak terpakai", "Possibly unused"), t.unused),
            (level_color(Level::Review), t!("Periksa dulu", "Review first"), t.review),
            (pal().faint, t!("Dilindungi dan file kecil", "Protected and small files"), other),
            (pal().track, t!("Ruang kosong", "Free space"), free),
        ];

        // Kiri: cincin isi disk.
        let w = (r.width() * 0.46).clamp(340.0, 520.0);
        let left = cut_left(&mut r, w);
        cut_left(&mut r, 18.0);
        let p = ui.painter();
        panel(p, left);
        let (base, show) = (ui.opacity(), Reveal::new(ui.ctx(), self.filled));
        let grow = show.grow();
        let legend = 5.0 * 28.0 + 22.0;
        let radius = ((left.height() - legend - 48.0) / 2.0).min(left.width() / 2.0 - 34.0).clamp(90.0, 210.0);
        let c = pos2(left.center().x, left.top() + (left.height() - legend + 10.0) / 2.0);
        let width = radius * 0.17;
        let shares: Vec<(f32, Color32)> = parts[..4].iter().map(|x| (x.2 as f32 / total.max(1) as f32, x.0)).collect();
        ring(p, c, radius - width / 2.0, width, grow, &shares);
        center(p, c - vec2(0.0, radius * 0.09), &fmt::size(((t.safe + t.unused) as f64 * grow as f64) as u64), display(radius * 0.27), pal().ink);
        center(p, c + vec2(0.0, radius * 0.15), t!("bisa dibebaskan", "can be freed"), text(14.0), pal().muted);
        let mut y = left.bottom() - legend + 10.0;
        for (color, name, bytes) in parts {
            let mid = y + 14.0;
            p.circle_filled(pos2(left.left() + 29.0, mid), 4.5, color);
            line(p, left.left() + 44.0, mid, name, text(13.5), pal().ink, left.width() - 160.0);
            line_right(p, left.right() - 24.0, mid, &fmt::size(bytes), display(14.0), pal().ink);
            y += 28.0;
        }

        // Kanan atas: tiga langkah, dari yang paling aman.
        let cards = [
            (Level::Safe, Page::Safe, t.safe, t!("Cache, dibuat ulang otomatis", "Caches, rebuilt automatically")),
            (Level::Unused, Page::Files(Level::Unused), t.unused, t!("Installer lama, duplikat, arsip", "Old installers, duplicates, archives")),
            (Level::Review, Page::Files(Level::Review), t.review, t!("File pribadi yang besar", "Large personal files")),
        ];
        for (i, (level, page, bytes, what)) in cards.into_iter().enumerate() {
            let card = cut_top(&mut r, 84.0);
            let card = show.place(ui, base, 1 + 2 * i, card);
            cut_top(&mut r, 10.0);
            let color = level_color(level);
            let name = level_name(level);
            let resp = ui.interact(card, ui.id().with(("kartu", name)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, f!("Buka {name}", "Open {name}")));
            let h = flow(ui, resp.id, resp.hovered() || show_focus(ui, &resp));
            let p = ui.painter();
            rounded(p, card, 12.0, pal().panel.lerp_to_gamma(pal().hover, h), Stroke::new(1.0_f32, pal().line.lerp_to_gamma(pal().faint, h)));
            chip(p, Rect::from_center_size(pos2(card.left() + 42.0, card.center().y), vec2(46.0, 46.0)), level_icon(level), color);
            let size = fmt::size(bytes);
            let w = line_right(p, card.right() - 42.0, card.center().y, &size, display(22.0), color);
            glyph(p, pos2(card.right() - 22.0 + 3.0 * h, card.center().y), icon::RIGHT, 13.0, pal().muted.lerp_to_gamma(color, h));
            let room = card.width() - 82.0 - 54.0 - w;
            line(p, card.left() + 80.0, card.center().y - 12.0, name, bold(15.0), pal().ink, room);
            line(p, card.left() + 80.0, card.center().y + 12.0, what, text(13.0), pal().muted, room);
            if resp.clicked() {
                go = Some(page);
            }
        }

        // Kanan bawah: jenis file pribadi.
        ui.set_opacity(base);
        cut_top(&mut r, 8.0);
        let p = ui.painter();
        panel(p, r);
        let mut inner = r.shrink2(vec2(22.0, 16.0));
        let head = cut_top(&mut inner, 24.0);
        line(p, head.left(), head.center().y, t!("File besar Anda menurut jenisnya", "Your large files by type"), bold(14.0), pal().ink, head.width());
        cut_top(&mut inner, 6.0);
        let top = t.kinds.first().map_or(1, |k| k.1);
        let n = ((inner.height() / 30.0) as usize).min(t.kinds.len());
        for (k, bytes, _) in &t.kinds[..n] {
            let row = cut_top(&mut inner, 30.0);
            let (c, color) = kind_look(*k);
            glyph(p, pos2(row.left() + 9.0, row.center().y), c, 15.0, color);
            line(p, row.left() + 30.0, row.center().y, k.label(), text(13.5), pal().ink, 110.0);
            line_right(p, row.right(), row.center().y, &fmt::size(*bytes), display(13.5), pal().ink);
            let bar = Rect::from_min_max(pos2(row.left() + 146.0, row.center().y - 4.0), pos2(row.right() - 74.0, row.center().y + 4.0));
            meter(p, bar, *bytes as f32 / top as f32 * grow, color);
        }
        if let Some(page) = go {
            self.go(page);
        }
    }

    // ------------------------------------------------------------ aman dihapus

    pub(super) fn page_safe(&mut self, ui: &mut Ui) {
        let mut r = ui.max_rect();
        let note = t!("Cache dan file sementara yang dikenal. Menghapusnya tidak mengganggu Windows maupun data Anda.", "Known caches and temporary files. Deleting them does not affect Windows or your data.");
        self.header(ui, &mut r, level_icon(Level::Safe), pal().mint, t!("Aman dihapus", "Safe to delete"), note);
        let foot = cut_bottom(&mut r, 46.0);
        cut_bottom(&mut r, 16.0);
        if self.groups.is_empty() {
            panel(ui.painter(), r);
            glyph(ui.painter(), r.center() - vec2(0.0, 26.0), icon::CHECK, 34.0, pal().mint);
            center(ui.painter(), r.center() + vec2(0.0, 18.0), t!("Sudah bersih. Tidak ada cache yang perlu dihapus.", "All clean. There is no cache to delete."), text(15.0), pal().muted);
            return;
        }
        let side = cut_right(&mut r, 300.0);
        cut_right(&mut r, 14.0);
        panel(ui.painter(), r);

        let (base, show) = (ui.opacity(), Reveal::new(ui.ctx(), self.filled));
        let top = self.groups.iter().map(|g| g.bytes).max().unwrap_or(1).max(1);
        ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink2(vec2(1.0, 13.0))).id_salt("kelompok"), |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for (i, g) in self.groups.iter_mut().enumerate() {
                    let h = if g.warning.is_some() { 92.0 } else { 74.0 };
                    let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::hover());
                    let slot = show.place(ui, base, i, slot);
                    let color = if g.rule.is_none() { pal().coral } else { pal().mint };
                    let resp = row(ui, slot, i, i == self.group, color, g.title());
                    if resp.clicked() {
                        self.group = i;
                    }
                    let mark = Rect::from_min_size(slot.min, vec2(52.0, h));
                    if checkbox(ui, mark, i, g.on, true, color, &f!("Pilih {}", "Select {}", g.title())).clicked() {
                        g.on = !g.on;
                        self.group = i;
                    }
                    let p = ui.painter();
                    chip(p, Rect::from_center_size(pos2(slot.left() + 72.0, slot.center().y), vec2(40.0, 40.0)), rule_icon(g.rule), color);
                    let size = fmt::size(g.bytes);
                    line_right(p, slot.right() - 18.0, slot.center().y - 11.0, &size, display(18.0), pal().ink);
                    let bar = Rect::from_min_size(pos2(slot.right() - 18.0 - 103.0, slot.center().y + 8.0), vec2(103.0, 6.0));
                    meter(p, bar, g.bytes as f32 / top as f32 * show.grow(), color);
                    let (x, w) = (slot.left() + 106.0, slot.width() - 106.0 - 140.0);
                    let y = slot.center().y - if g.warning.is_some() { 22.0 } else { 11.0 };
                    line(p, x, y, g.title(), bold(14.5), pal().ink, w);
                    line(p, x, y + 22.0, g.what(), text(13.0), pal().muted, w);
                    if let Some(warn) = &g.warning {
                        glyph(p, pos2(x + 7.0, y + 44.0), icon::WARNING, 13.0, pal().amber);
                        line(p, x + 20.0, y + 44.0, warn, text(13.0), pal().amber, w - 20.0);
                    }
                    p.hline(slot.x_range().shrink(16.0), slot.bottom(), Stroke::new(1.0_f32, pal().line.gamma_multiply(0.6)));
                }
            });
        });

        // Rincian kelompok yang dipilih.
        panel(ui.painter(), side);
        let g = &self.groups[self.group];
        let mut d = side.shrink2(vec2(20.0, 18.0));
        let p = ui.painter();
        let h = para(p, d.min, g.title(), display(18.0), pal().ink, d.width());
        cut_top(&mut d, h + 4.0);
        let n = if g.rule.is_none() { fmt::many(g.items, "item", "item", "items") } else { fmt::files(g.items) };
        let head = cut_top(&mut d, 20.0);
        line(p, head.left(), head.center().y, &n, text(13.0), pal().muted, head.width());
        cut_top(&mut d, 12.0);
        let h = para(p, d.min, g.what(), text(14.0), pal().ink, d.width());
        cut_top(&mut d, h + 14.0);
        let l = cut_top(&mut d, 20.0);
        line(p, l.left(), l.center().y, t!("Setelah dihapus", "After deleting"), text(12.5), pal().muted, l.width());
        let h = para(p, d.min, g.effect(), text(14.0), pal().ink, d.width());
        cut_top(&mut d, h + 16.0);
        let l = cut_top(&mut d, 24.0);
        line(p, l.left(), l.center().y, t!("Lokasi terbesar", "Largest locations"), text(12.5), pal().muted, l.width());
        ui.scope_builder(egui::UiBuilder::new().max_rect(d).id_salt(("lokasi", self.group)), |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 30.0, g.folders.len(), |ui, range| {
                for (path, short, bytes) in &g.folders[range] {
                    let (slot, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), egui::Sense::hover());
                    let w = line_right(ui.painter(), slot.right() - 4.0, slot.center().y, &fmt::size(*bytes), display(13.0), pal().ink);
                    line(ui.painter(), slot.left(), slot.center().y, short, text(13.0), pal().ink, slot.width() - w - 16.0);
                    resp.on_hover_text(path);
                }
            });
        });

        // Tindakan.
        let on = self.groups.iter().filter(|g| g.on);
        let (n, files, bytes) = on.fold((0, 0, 0), |(a, b, c), g| (a + 1, b + g.items, c + g.bytes));
        let note = if n == 0 { t!("Centang kelompok yang ingin dibersihkan.", "Tick the groups you want to clean.").into() } else { f!("{} dipilih, {}", "{} selected, {}", fmt::many(n, "kelompok", "group", "groups"), fmt::files(files)) };
        line(ui.painter(), foot.left(), foot.center().y, &note, text(14.0), pal().muted, foot.width() - 280.0);
        let label = if n == 0 { t!("Bersihkan", "Clean up").into() } else { f!("Bersihkan {}", "Clean up {}", fmt::size(bytes)) };
        let mut f = foot;
        let w = button_width(ui, Some(icon::BROOM), &label, Look::Solid(pal().mint)).max(200.0);
        if button(ui, cut_right(&mut f, w), "bersihkan", Some(icon::BROOM), &label, Look::Solid(pal().mint), n > 0).clicked() {
            self.ask(Action::Clean);
        }
    }

    // ------------------------------------------------------------ daftar file

    pub(super) fn page_files(&mut self, ui: &mut Ui, level: Level) {
        let color = level_color(level);
        let locked = level == Level::Protected;
        let mut r = ui.max_rect();
        let note = match level {
            Level::Unused => t!("Dugaan berdasarkan jenis, umur, dan duplikat. Lihat dulu sebelum menyetujui.", "A guess based on type, age and duplicates. Take a look before you approve."),
            Level::Review => t!("File pribadi yang besar. Hanya Anda yang tahu mana yang masih diperlukan.", "Large personal files. Only you know which ones you still need."),
            _ => t!("Milik Windows, program, dan aplikasi. Tidak bisa dihapus dari sini, tetapi ada petunjuk cara yang benar.", "Owned by Windows, programs and apps. Cannot be deleted from here, but each one explains the right way."),
        };
        self.header(ui, &mut r, level_icon(level), color, level_name(level), note);

        // Penyaring.
        let tools = cut_top(&mut r, 36.0);
        cut_top(&mut r, 12.0);
        let sizes = [(scan::LARGE_FROM, t!("10 MB ke atas", "10 MB and up")), (100 << 20, t!("100 MB ke atas", "100 MB and up")), (1 << 30, t!("1 GB ke atas", "1 GB and up"))];
        let before = self.table.min;
        segments(ui, tools.min, 36.0, "min", &sizes, &mut self.table.min, color);
        self.table.stale |= before != self.table.min;
        let mut t = tools;
        let search = cut_right(&mut t, 250.0);
        self.table.stale |= search_box(ui, search, "cari", t!("Cari nama atau folder", "Search name or folder"), &mut self.table.query);
        self.refresh_table(level);
        let sum: u64 = self.result.iter().flat_map(|r| self.table.rows.iter().map(|&i| r.large[i as usize].size)).sum();
        let shown = format!("{}, {}", fmt::files(self.table.rows.len() as u64), fmt::size(sum));
        line_right(ui.painter(), search.left() - 16.0, tools.center().y, &shown, text(13.0), pal().muted);

        if !locked {
            let mut foot = cut_bottom(&mut r, 46.0);
            cut_bottom(&mut r, 16.0);
            let (n, bytes) = self.chosen(level);
            let go = cut_right(&mut foot, 246.0);
            if button(ui, go, "recycle", Some(icon::DELETE), t!("Pindahkan ke Recycle Bin", "Move to Recycle Bin"), Look::Solid(color), n > 0).clicked() {
                self.ask(Action::Recycle(level));
            }
            cut_right(&mut foot, 10.0);
            let label = t!("Ke drive lain", "To another drive");
            let go = cut_right(&mut foot, button_width(ui, Some(icon::MOVE), label, Look::Ghost));
            if button(ui, go, "drive lain", Some(icon::MOVE), label, Look::Ghost, n > 0).clicked() {
                self.ask_move(level);
            }
            cut_right(&mut foot, 10.0);
            if n > 0 {
                if button(ui, cut_right(&mut foot, 160.0), "kosongkan", None, t!("Kosongkan pilihan", "Clear selection"), Look::Ghost, true).clicked() {
                    let r = self.result.as_ref();
                    self.checked.retain(|&i| r.is_some_and(|r| r.large[i as usize].level != level));
                }
            } else if level == Level::Unused
                && button(ui, cut_right(&mut foot, 160.0), "semua", None, t!("Pilih semua", "Select all"), Look::Ghost, !self.table.rows.is_empty()).clicked()
            {
                self.checked.extend(self.table.rows.iter().copied());
            }
            let note = if n == 0 { t!("Centang file yang ingin dibuang atau dipindahkan.", "Tick the files to delete or move.").into() } else { f!("{} dipilih, {}", "{} selected, {}", fmt::files(n), fmt::size(bytes)) };
            line(ui.painter(), foot.left(), foot.center().y, &note, text(14.0), pal().muted, foot.width() - 12.0);
        }

        let w = (r.width() * 0.28).clamp(240.0, 286.0);
        let side = cut_right(&mut r, w);
        cut_right(&mut r, 14.0);
        panel(ui.painter(), r);
        panel(ui.painter(), side);
        self.file_table(ui, Rect::from_min_max(r.min + vec2(1.0, 4.0), r.max - vec2(1.0, 13.0)), level);
        self.file_detail(ui, side, level);
    }

    fn file_table(&mut self, ui: &mut Ui, mut r: Rect, level: Level) {
        let locked = level == Level::Protected;
        let color = level_color(level);
        let head = cut_top(&mut r, 36.0);
        // Kolom dihitung dari kanan; nama mengisi sisanya.
        let right = head.right() - 22.0;
        // Saat jendela sempit, tanggal dilepas lebih dulu; nilainya tetap ada di panel rincian.
        let wide = head.width() > 640.0;
        let (why_w, age_w, size_w) = (158.0, if wide { 112.0 } else { 0.0 }, 80.0);
        let why_x = right - why_w;
        let age_x = why_x - age_w;
        let size_x = age_x - size_w;
        let name_x = head.left() + 94.0;
        let columns =
            [(Sort::Name, t!("Nama", "Name"), name_x, 200.0), (Sort::Size, t!("Ukuran", "Size"), size_x, size_w), (Sort::Touched, t!("Terakhir diakses", "Last accessed"), age_x, age_w), (Sort::Reason, t!("Keterangan", "Description"), why_x, why_w)];
        for (sort, label, x, w) in columns.into_iter().filter(|c| c.3 > 0.0) {
            let cell = Rect::from_min_size(pos2(x, head.top()), vec2(w, head.height()));
            let resp = ui.interact(cell, ui.id().with(("kolom", label)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, f!("Urutkan menurut {label}", "Sort by {label}")));
            let on = self.table.sort == sort;
            let ink = if on || resp.hovered() || show_focus(ui, &resp) { pal().ink } else { pal().muted };
            let used = line(ui.painter(), x, head.center().y, label, text(12.5), ink, w);
            if on {
                let c = if self.table.down { icon::SORT_DOWN } else { icon::SORT_UP };
                glyph(ui.painter(), pos2(x + used + 10.0, head.center().y + 0.5), c, 8.0, color);
            }
            if resp.clicked() {
                self.table.down = if on { !self.table.down } else { sort == Sort::Size };
                self.table.sort = sort;
                self.table.stale = true;
            }
        }
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0_f32, pal().line));

        let Some(res) = &self.result else { return };
        if self.table.rows.is_empty() {
            glyph(ui.painter(), r.center() - vec2(0.0, 20.0), icon::SEARCH, 26.0, pal().faint);
            center(ui.painter(), r.center() + vec2(0.0, 16.0), t!("Tidak ada file yang cocok.", "No matching files."), text(14.0), pal().muted);
            return;
        }

        // Panah atas/bawah memindahkan pilihan, spasi mencentang.
        let h = 52.0;
        let mut scroll_to = None;
        if ui.memory(|m| m.focused().is_none()) && self.dialog.is_none() {
            let step = ui.input(|i| i.num_presses(Key::ArrowDown) as i64 - i.num_presses(Key::ArrowUp) as i64);
            let at = self.table.selected.and_then(|s| self.table.rows.iter().position(|&x| x == s)).unwrap_or(0) as i64;
            if step != 0 {
                let to = (at + step).clamp(0, self.table.rows.len() as i64 - 1);
                self.table.selected = Some(self.table.rows[to as usize]);
                scroll_to = Some(to as f32);
            }
            if let Some(s) = self.table.selected.filter(|_| !locked && ui.input(|i| i.key_pressed(Key::Space))) {
                toggle(&mut self.checked, s);
            }
        }

        let (base, show) = (ui.opacity(), Reveal::new(ui.ctx(), self.filled));
        let table = &mut self.table;
        let checked = &mut self.checked;
        ui.scope_builder(egui::UiBuilder::new().max_rect(r).id_salt("tabel"), |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, h, table.rows.len(), |ui, range| {
                if let Some(to) = scroll_to {
                    let y = ui.min_rect().top() + (to - range.start as f32) * h;
                    ui.scroll_to_rect(Rect::from_min_size(pos2(ui.min_rect().left(), y), vec2(10.0, h)), None);
                }
                for (n, &i) in table.rows[range].iter().enumerate() {
                    let f = &res.large[i as usize];
                    let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::hover());
                    let slot = show.place(ui, base, n, slot);
                    let on = table.selected == Some(i);
                    let resp = row(ui, slot, i, on, color, &f.name);
                    if resp.clicked() {
                        table.selected = Some(i);
                        resp.surrender_focus();
                    }
                    if resp.double_clicked() {
                        reveal(&res.tree.file_path(f));
                    }
                    let mark = Rect::from_min_size(slot.min, vec2(48.0, h));
                    if locked {
                        glyph(ui.painter(), mark.center(), icon::LOCK, 13.0, pal().faint);
                    } else if checkbox(ui, mark, i, checked.contains(&i), true, color, &f!("Pilih {}", "Select {}", f.name)).clicked() {
                        toggle(checked, i);
                        table.selected = Some(i);
                    }
                    let p = ui.painter();
                    let y = slot.center().y;
                    let (c, tint) = kind_look(rules::kind(&f.name));
                    chip(p, Rect::from_center_size(pos2(slot.left() + 66.0, y), vec2(32.0, 32.0)), c, if locked { pal().steel } else { tint });
                    let w = size_x - name_x - 14.0;
                    line(p, name_x, y - 10.0, &f.name, text(14.0), pal().ink, w);
                    line(p, name_x, y + 11.0, &res.tree.path(f.dir), text(12.5), pal().muted, w);
                    line(p, size_x, y, &fmt::size(f.size), display(14.5), pal().ink, size_w);
                    if wide {
                        line(p, age_x, y, &fmt::ago(f.touched), text(13.0), pal().muted, age_w - 8.0);
                    }
                    line(p, why_x, y, rules::reason(f, &res.tree), text(13.0), color, why_w);
                    p.hline(slot.x_range().shrink(14.0), slot.bottom(), Stroke::new(1.0_f32, pal().line.gamma_multiply(0.5)));
                }
            });
        });
    }

    fn file_detail(&mut self, ui: &mut Ui, side: Rect, level: Level) {
        let Some(res) = &self.result else { return };
        let Some(f) = self.table.selected.map(|i| &res.large[i as usize]) else {
            para(ui.painter(), side.min + vec2(20.0, 20.0), t!("Pilih sebuah file untuk melihat penjelasannya.", "Select a file to see its explanation."), text(14.0), pal().muted, side.width() - 40.0);
            return;
        };
        let color = level_color(level);
        let dir = res.tree.path(f.dir);
        let place = f.place.info();
        let path = res.tree.file_path(f);
        let mut previews = std::mem::take(&mut self.previews);
        let open = ui.scope_builder(egui::UiBuilder::new().max_rect(side.shrink2(vec2(20.0, 18.0))).id_salt("rincian"), |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let w = ui.available_width() - 6.0;
                ui.set_max_width(w);
                let say = |ui: &mut Ui, s: &str, font: egui::FontId, ink: Color32| {
                    ui.add(egui::Label::new(egui::RichText::new(s).font(font).color(ink)).wrap_mode(egui::TextWrapMode::Wrap));
                };
                preview::show(&mut previews, ui, &path, w);
                say(ui, &f.name, bold(16.0), pal().ink);
                ui.add_space(8.0);
                let (tag, _) = ui.allocate_exact_size(vec2(w, 22.0), egui::Sense::hover());
                glyph(ui.painter(), pos2(tag.left() + 8.0, tag.center().y), level_icon(level), 14.0, color);
                line(ui.painter(), tag.left() + 24.0, tag.center().y, rules::reason(f, &res.tree), bold(13.5), color, w - 24.0);
                ui.add_space(8.0);
                say(ui, &rules::explain(f, &res.tree, &res.large, &self.c), text(14.0), pal().ink);
                ui.add_space(8.0);
                let facts = [
                    (t!("Ukuran", "Size"), format!("{}, {}", fmt::size(f.size), rules::kind(&f.name).label())),
                    (t!("Terakhir diakses", "Last accessed"), fmt::ago(f.touched)),
                    (t!("Terakhir diubah", "Last modified"), fmt::date(f.written)),
                    (t!("Folder", "Folder"), dir.clone()),
                ];
                for (name, value) in facts {
                    ui.add_space(10.0);
                    say(ui, name, text(12.5), pal().muted);
                    ui.add_space(2.0);
                    say(ui, &value, text(14.0), pal().ink);
                }
                ui.add_space(18.0);
                let (b, _) = ui.allocate_exact_size(vec2(w.min(230.0), 36.0), egui::Sense::hover());
                let mut open = None;
                if button(ui, b, "lokasi", Some(icon::OPEN), t!("Buka lokasi file", "Open file location"), Look::Ghost, true).clicked() {
                    open = Some((res.tree.file_path(f), false));
                }
                if let (Level::Protected, Some((label, target))) = (level, place.2) {
                    ui.add_space(8.0);
                    let (b, _) = ui.allocate_exact_size(vec2(w.min(230.0), 36.0), egui::Sense::hover());
                    if button(ui, b, "petunjuk", Some(icon::SETTINGS), label, Look::Ghost, true).clicked() {
                        open = Some((target.to_string(), true));
                    }
                }
                open
            })
        });
        self.previews = previews;
        match open.inner.inner {
            Some((target, true)) => {
                win::launch(&target, "", false);
            }
            Some((path, false)) if !reveal(&path) => {
                let body = t!("File ini dipindahkan atau dihapus sejak pemindaian. Pindai ulang untuk memperbarui daftar.", "This file was moved or deleted since the scan. Scan again to refresh the list.");
                self.dialog = Some(Dialog::notice(t!("File sudah tidak ada", "The file is gone"), body.into(), pal().coral));
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ peta folder

    pub(super) fn page_map(&mut self, ui: &mut Ui) {
        let mut r = ui.max_rect();
        self.header(ui, &mut r, icon::MAP, pal().ink, t!("Peta folder", "Folder map"), t!("Luas kotak menunjukkan ukuran, warna menunjukkan jenis isinya. Klik folder untuk masuk.", "Box area shows size, color shows what is inside. Click a folder to open it."));
        let Some(res) = &self.result else { return };
        let tree = &res.tree;
        let mut go: Option<Option<u32>> = None;

        // Jalur folder.
        let mut bar = cut_top(&mut r, 36.0);
        cut_top(&mut r, 12.0);
        if icon_button(ui, cut_left(&mut bar, 36.0), icon::UP, t!("Naik satu folder", "Up one folder"), self.folder.is_some()).clicked() {
            go = Some(self.folder.and_then(|f| Some(tree.dirs[f as usize].parent).filter(|&p| p != scan::NONE)));
        }
        if let Some(f) = self.folder {
            if button(ui, cut_right(&mut bar, 168.0), "explorer", Some(icon::OPEN), t!("Buka di Explorer", "Open in Explorer"), Look::Ghost, true).clicked() {
                win::launch(&tree.path(f), "", false);
            }
        }
        let mut chain = vec![];
        let mut at = self.folder;
        while let Some(f) = at {
            chain.push(f);
            at = Some(tree.dirs[f as usize].parent).filter(|&p| p != scan::NONE);
        }
        chain.reverse();
        let mut x = bar.left() + 14.0;
        let y = bar.center().y - 9.0;
        if link(ui, pos2(x, y), "semua drive", t!("Semua drive", "All drives"), if self.folder.is_none() { pal().ink } else { pal().ink }).clicked() {
            go = Some(None);
        }
        x += 78.0;
        // Bila jalurnya panjang, tampilkan bagian akhirnya saja.
        let hidden = chain.len().saturating_sub(4);
        for (n, &f) in chain.iter().enumerate().skip(hidden) {
            glyph(ui.painter(), pos2(x + 8.0, bar.center().y + 1.0), icon::RIGHT, 9.0, pal().faint);
            x += 20.0;
            if n == hidden && hidden > 0 {
                x += line(ui.painter(), x, bar.center().y, "…", text(13.0), pal().muted, 20.0) + 4.0;
            }
            let mut name: String = tree.dirs[f as usize].name.to_string();
            if name.chars().count() > 24 {
                name = name.chars().take(23).collect::<String>() + "…";
            }
            let last = n + 1 == chain.len();
            let resp = link(ui, pos2(x, y), &format!("jalur {n}"), &name, if last { pal().ink } else { pal().ink });
            x = resp.rect.right();
            if resp.clicked() && !last {
                go = Some(Some(f));
            }
        }

        let total: u64 = match self.folder {
            Some(f) => tree.dirs[f as usize].size,
            None => tree.roots.iter().map(|&i| tree.dirs[i as usize].size).sum(),
        };
        let inside: u64 = self.folder_rows.iter().map(|&i| tree.dirs[i as usize].size).sum();
        let loose = total.saturating_sub(inside);
        // (folder, ukuran); None berarti file yang langsung berada di folder ini.
        let mut items: Vec<(Option<u32>, u64)> = self.folder_rows.iter().map(|&i| (Some(i), tree.dirs[i as usize].size)).collect();
        if loose > 0 {
            let pos = items.partition_point(|i| i.1 >= loose);
            items.insert(pos, (None, loose));
        }

        let w = (r.width() * 0.42).clamp(340.0, 520.0);
        let list = cut_left(&mut r, w);
        cut_left(&mut r, 14.0);
        panel(ui.painter(), list);
        panel(ui.painter(), r);
        let mut hover = None;
        let (base, show) = (ui.opacity(), Reveal::new(ui.ctx(), self.filled));

        ui.scope_builder(egui::UiBuilder::new().max_rect(list.shrink2(vec2(1.0, 13.0))).id_salt(("daftar", self.folder)), |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 46.0, items.len(), |ui, range| {
                for (n, &(id, bytes)) in items[range].iter().enumerate() {
                    let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), egui::Sense::hover());
                    let slot = show.place(ui, base, n, slot);
                    let (name, kind, place) = describe(tree, &self.media, id);
                    let color = kind.color();
                    let on = id.is_some() && self.hover == id;
                    let resp = row(ui, slot, id, on, color, &name);
                    if resp.hovered() {
                        hover = id;
                    }
                    let p = ui.painter();
                    let mark = Rect::from_center_size(pos2(slot.left() + 28.0, slot.center().y), vec2(28.0, 28.0));
                    rounded(p, mark, 8.0, color, Stroke::NONE);
                    let c = if id.is_none() { icon::FILE } else if self.folder.is_none() { icon::DRIVE } else { icon::FOLDER };
                    glyph(p, mark.center(), c, 14.0, kind.ink());
                    let w = slot.width() - 54.0 - 110.0;
                    line(p, slot.left() + 54.0, slot.center().y - 9.0, &name, text(13.5), pal().ink, w);
                    line(p, slot.left() + 54.0, slot.center().y + 10.0, place, text(12.0), pal().muted, w);
                    line_right(p, slot.right() - 16.0, slot.center().y - 8.0, &fmt::size(bytes), display(14.0), pal().ink);
                    let cell = Rect::from_min_size(pos2(slot.right() - 16.0 - 82.0, slot.center().y + 8.0), vec2(82.0, 5.0));
                    meter(p, cell, bytes as f32 / total.max(1) as f32 * show.grow(), color);
                    if resp.clicked() && id.is_some_and(|i| !tree.child_ids(i).is_empty()) {
                        go = Some(id);
                    }
                }
            });
        });

        let sizes: Vec<u64> = items.iter().map(|i| i.1).collect();
        // Keterangan warna, hanya untuk jenis yang tampak di peta.
        let mut map = r.shrink(12.0);
        let mut seen: HashSet<Area> = HashSet::new();
        for &(id, bytes) in &items {
            if id.is_none_or(|i| tree.dirs[i as usize].parent != scan::NONE) {
                seen.insert(area_of(tree, &self.media, id));
            }
            let Some(id) = id else { continue };
            let mut loose = bytes;
            for i in tree.child_ids(id) {
                let size = tree.dirs[i as usize].size;
                loose = loose.saturating_sub(size);
                if size > total / 2000 {
                    seen.insert(area_of(tree, &self.media, Some(i)));
                }
            }
            if loose > total / 2000 {
                seen.insert(Area::Rest);
            }
        }
        let mut keys: Vec<(Area, egui::Vec2)> = vec![];
        let mut pen = egui::Vec2::ZERO;
        for a in Area::ALL.into_iter().filter(|a| seen.contains(a)) {
            let w = ui.painter().layout_no_wrap(a.name().to_owned(), text(12.5), pal().ink).size().x + 34.0;
            if pen.x > 0.0 && pen.x + w - 16.0 > map.width() {
                pen = vec2(0.0, pen.y + 22.0);
            }
            keys.push((a, pen));
            pen.x += w;
        }
        let foot = cut_bottom(&mut map, pen.y + 22.0);
        cut_bottom(&mut map, 8.0);
        for (a, at) in keys {
            let at = foot.min + at + vec2(2.0, 11.0);
            ui.painter().rect_filled(Rect::from_center_size(at + vec2(5.0, 0.0), vec2(11.0, 11.0)), 3, a.color());
            line(ui.painter(), at.x + 17.0, at.y, a.name(), text(12.5), pal().ink, 160.0);
        }
        let boxes = treemap(&sizes, map);
        let at = |id: u32| items.iter().position(|x| x.0 == Some(id)).and_then(|i| boxes.get(i)).copied();
        // Selama berpindah, seluruh peta diregangkan dari letak kotak yang dimasuki atau ditinggalkan.
        let mut shape = map;
        if let Some((zoom, start)) = &self.zoom {
            let t = since(ui.ctx(), *start, 0.32);
            let from = match zoom {
                Zoom::In(b) => Some(*b),
                Zoom::Out(child) => at(*child).filter(|b| b.width() > 12.0 && b.height() > 12.0).map(|b| carry(map, b, map)),
            };
            if let Some(from) = from.filter(|_| t < 1.0) {
                shape = Rect::from_min_max(from.min.lerp(map.min, t), from.max.lerp(map.max, t));
            }
        }
        let frame = ui.painter().with_clip_rect(map);
        for ((id, bytes), still) in items.iter().zip(&boxes) {
            let b = carry(*still, map, shape);
            if !b.intersects(map) {
                continue;
            }
            if b.width() < 4.0 || b.height() < 4.0 {
                continue;
            }
            let b = b.shrink(1.5);
            let (name, kind, place) = describe(tree, &self.media, *id);
            let color = kind.color();
            let resp = ui.interact(b.intersect(map), ui.id().with(("kotak", id)), egui::Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, id.is_some(), &name));
            if resp.hovered() {
                hover = *id;
            }
            let on = resp.hovered() || id.is_some() && self.hover == *id;
            let p = frame.with_clip_rect(b.intersect(map));
            let lit = flow(ui, resp.id, on);
            let round = (b.width().min(b.height()) * 0.2).min(8.0);
            // Folder yang isinya terlihat berwarna muda, dan isinya berwarna penuh. Folder yang terlalu kecil langsung berwarna penuh.
            let opened = id.is_some_and(|i| still.width() > 63.0 && still.height() > 83.0 && !tree.child_ids(i).is_empty());
            let fill = if opened { pal().panel.lerp_to_gamma(color, 0.20 + 0.14 * lit) } else { color.lerp_to_gamma(pal().ink, 0.10 * lit) };
            rounded(&p, b, round, fill, Stroke::new(2.0_f32, pal().ink.gamma_multiply(0.75 * lit)));
            let ink = if opened { pal().ink } else { kind.ink() };
            let still = still.shrink(1.5);
            if let Some(i) = id.filter(|_| opened) {
                // Disusun menurut ukuran akhirnya lalu diregangkan, supaya susunannya tidak melompat di tengah gerakan.
                let area = Rect::from_min_max(still.min + vec2(6.0, 46.0), still.max - vec2(6.0, 8.0));
                inner_boxes(&p, tree, &self.media, i, area, |r| carry(r, still, b));
            }
            if b.width() > 52.0 && b.height() > 24.0 {
                line(&p, b.left() + 9.0, b.top() + 15.0, &name, bold(13.0), ink, b.width() - 18.0);
                if b.height() > 42.0 {
                    line(&p, b.left() + 9.0, b.top() + 33.0, &fmt::size(*bytes), display(13.0), ink, b.width() - 16.0);
                }
            }
            let resp = if shape != map { resp } else { resp.on_hover_text(format!("{name}\n{}, {place}", fmt::size(*bytes))) };
            if resp.clicked() && id.is_some_and(|i| !tree.child_ids(i).is_empty()) {
                go = Some(*id);
            }
        }
        if hover != self.hover {
            self.hover = hover;
            ui.ctx().request_repaint();
        }
        if let Some(to) = go {
            let zoom = if to.is_some_and(|t| !chain.contains(&t)) {
                to.and_then(at).map(Zoom::In)
            } else {
                // Folder di jalur ini yang berada tepat di bawah tujuan.
                let next = to.and_then(|t| chain.iter().position(|&f| f == t)).map_or(0, |i| i + 1);
                chain.get(next).map(|&f| Zoom::Out(f))
            };
            self.open_folder(to);
            self.zoom = zoom.map(|z| (z, Instant::now()));
        }
    }

    // ------------------------------------------------------------ riwayat

    pub(super) fn page_history(&mut self, ui: &mut Ui) {
        let mut r = ui.max_rect();
        let top = self.header(ui, &mut r, icon::HISTORY, pal().ink, t!("Riwayat hapus", "Deletion history"), t!("Semua file yang pernah dihapus lewat SalDisk, terbaru dulu.", "Every file deleted or moved with SalDisk, newest first."));
        if self.history.is_empty() {
            panel(ui.painter(), r);
            glyph(ui.painter(), r.center() - vec2(0.0, 24.0), icon::HISTORY, 30.0, pal().faint);
            center(ui.painter(), r.center() + vec2(0.0, 18.0), t!("Belum ada file yang dihapus.", "No files have been deleted yet."), text(14.5), pal().muted);
            return;
        }
        let b = Rect::from_min_size(pos2(top.right() - 170.0, top.top() + 5.0), vec2(170.0, 36.0));
        if button(ui, b, "catatan", Some(icon::FILE), t!("Buka file catatan", "Open log file"), Look::Ghost, true).clicked() {
            win::launch("notepad.exe", &format!("\"{}\"", self.log_path), false);
        }
        panel(ui.painter(), r);
        let (base, show) = (ui.opacity(), Reveal::new(ui.ctx(), self.filled));
        ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink2(vec2(1.0, 13.0))), |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 34.0, self.history.len(), |ui, range| {
                for (n, l) in self.history[range].iter().enumerate() {
                    let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), egui::Sense::hover());
                    let slot = show.place(ui, base, n, slot);
                    let p = ui.painter();
                    let y = slot.center().y;
                    let (c, color, how) = match l.how.as_str() {
                        "Recycle Bin" => (icon::DELETE, pal().amber, "Recycle Bin"),
                        clean::MOVED => (icon::MOVE, pal().blue, t!("Dipindah", "Moved")),
                        _ => (icon::BROOM, pal().mint, t!("Permanen", "For good")),
                    };
                    glyph(p, pos2(slot.left() + 24.0, y), c, 14.0, color);
                    line(p, slot.left() + 44.0, y, &l.date, text(13.0), pal().muted, 140.0);
                    line(p, slot.left() + 188.0, y, how, text(13.0), color, 90.0);
                    line(p, slot.left() + 282.0, y, &fmt::size(l.size), display(13.0), pal().ink, 70.0);
                    line(p, slot.left() + 358.0, y, &l.path, text(13.0), pal().ink, slot.width() - 376.0);
                }
            });
        });
    }
}

fn toggle(set: &mut HashSet<u32>, i: u32) {
    if !set.remove(&i) {
        set.insert(i);
    }
}

/// Tunjukkan file di Explorer. False bila filenya sudah tidak ada.
pub(super) fn reveal(path: &str) -> bool {
    win::exists(path) && win::launch("explorer.exe", &format!("/select,\"{path}\""), false)
}

pub(super) fn area_of(tree: &Tree, media: &HashSet<u32>, id: Option<u32>) -> Area {
    use Place::*;
    let Some(id) = id else { return Area::Rest };
    let d: &Dir = &tree.dirs[id as usize];
    if d.rule.is_some() {
        return Area::Safe;
    }
    if d.parent == scan::NONE {
        return Area::Rest;
    }
    match d.place {
        System | Installer | OldWindows | Hibernate | PageFile | SystemFile => Area::Windows,
        Program | PortableProgram => Area::Program,
        AppData | OwnCache | Git | NodeModules | DevPackages | AiModels | Emulator => Area::Data,
        // Folder induk semua profil, bukan milik pengguna tertentu.
        OtherUser if tree.dirs[d.parent as usize].parent == scan::NONE => Area::Yours,
        Other if tree.in_program_folder(id) => Area::Program,
        Personal | Other => {
            let named = ["pictures", "videos", "music", "dcim"].iter().any(|n| d.name.eq_ignore_ascii_case(n));
            if named || media.contains(&id) { Area::Media } else { Area::Yours }
        }
        OtherUser | Recycle | Fresh => Area::Rest,
    }
}

/// Nama, jenis isi, dan keterangan sebuah folder.
pub(super) fn describe(tree: &Tree, media: &HashSet<u32>, id: Option<u32>) -> (String, Area, &'static str) {
    let area = area_of(tree, media, id);
    let Some(id) = id else { return (t!("File di folder ini", "Files in this folder").into(), area, t!("Tidak berada di subfolder", "Not in a subfolder")) };
    let d: &Dir = &tree.dirs[id as usize];
    let name = if d.parent == scan::NONE { tree.path(id) } else { d.name.to_string() };
    let place = match d.rule {
        Some(rule) => rule.info().title,
        None if d.parent == scan::NONE => "Drive",
        None if area == Area::Program => Place::Program.title(),
        None if area == Area::Media => t!("Kebanyakan video, foto, atau musik", "Mostly videos, photos or music"),
        None if area == Area::Yours && d.place == Place::OtherUser => t!("Profil pengguna", "User profile"),
        None => d.place.title(),
    };
    (name, area, place)
}

/// Isi folder dalam ukuran kecil, berwarna menurut jenisnya.
fn inner_boxes(p: &egui::Painter, tree: &Tree, media: &HashSet<u32>, id: u32, area: Rect, place: impl Fn(Rect) -> Rect) {
    if area.width() < 24.0 || area.height() < 18.0 {
        return;
    }
    let mut parts: Vec<(u64, Option<u32>)> = tree.child_ids(id).map(|i| (tree.dirs[i as usize].size, Some(i))).filter(|p| p.0 > 0).collect();
    let rest = tree.dirs[id as usize].size.saturating_sub(parts.iter().map(|p| p.0).sum());
    parts.push((rest.max(1), None));
    parts.sort_unstable_by_key(|p| std::cmp::Reverse(p.0));
    let sizes: Vec<u64> = parts.iter().map(|p| p.0).collect();
    for (b, (_, id)) in treemap(&sizes, area).into_iter().zip(parts) {
        if b.width() < 5.0 || b.height() < 5.0 {
            break;
        }
        let (b, kind) = (place(b.shrink(1.0)), area_of(tree, media, id));
        p.rect_filled(b, 3, kind.color());
        if b.width() > 58.0 && b.height() > 22.0 {
            let name = id.map_or(t!("File", "Files"), |i| &*tree.dirs[i as usize].name);
            line(p, b.left() + 7.0, b.top() + 12.0, name, text(12.0), kind.ink(), b.width() - 12.0);
        }
    }
}

/// Kotak pencarian. True bila isinya berubah.
pub(super) fn search_box(ui: &mut Ui, r: Rect, id: &str, hint: &str, query: &mut String) -> bool {
    let id = egui::Id::new(id);
    let on = ui.memory(|m| m.has_focus(id));
    let t = flow(ui, id.with("fokus"), on);
    rounded(ui.painter(), r, 7.0, pal().panel, Stroke::new(1.0_f32, pal().line.lerp_to_gamma(pal().ink, t)));
    glyph(ui.painter(), pos2(r.left() + 18.0, r.center().y), icon::SEARCH, 13.0, if on { pal().ink } else { pal().muted });
    let inner = Rect::from_min_max(pos2(r.left() + 34.0, r.top() + 7.0), pos2(r.right() - 34.0, r.bottom() - 7.0));
    let hint = egui::RichText::new(hint).color(pal().muted);
    let edit = egui::TextEdit::singleline(query).id(id).frame(false).hint_text(hint).font(text(13.5)).margin(egui::Margin::ZERO);
    let mut changed = ui.put(inner, edit.desired_width(inner.width()).vertical_align(egui::Align::Center)).changed();
    if !query.is_empty() {
        let x = Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(24.0, 24.0));
        let resp = ui.interact(x, ui.id().with((id, "kosongkan")), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, t!("Kosongkan pencarian", "Clear search")));
        glyph(ui.painter(), x.center(), icon::CLOSE, 11.0, if resp.hovered() { pal().ink } else { pal().muted });
        if resp.clicked() {
            query.clear();
            changed = true;
        }
    }
    changed
}
