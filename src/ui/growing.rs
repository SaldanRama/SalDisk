//! Halaman "Apa yang bertambah?".

use super::motion::*;
use super::theme::*;
use super::widgets::*;
use super::*;
use crate::growth::{Change, STEP};

fn tone(delta: i64) -> Color32 {
    if delta > 0 { pal().amber } else if delta < 0 { pal().mint } else { pal().muted }
}

fn before_text(c: &Change) -> String {
    c.before.map_or(t!("kurang dari 20 MB", "less than 20 MB").into(), fmt::size)
}

impl App {
    /// Tombol ringkas di halaman Ringkasan.
    pub(super) fn growth_button(&self, ui: &Ui, top: Rect) -> bool {
        let (Some(g), Some(base)) = (&self.growth.growth, self.growth.base) else { return false };
        let since = fmt::moment(self.growth.marks[base].at);
        let label = f!("{} sejak {since}", "{} since {since}", fmt::change(g.net));
        let w = button_width(ui, Some(icon::GROWTH), &label, Look::Ghost);
        let b = Rect::from_min_size(pos2(top.right() - w, top.top() + 5.0), vec2(w, 36.0));
        button(ui, b, "pertumbuhan", Some(icon::GROWTH), &label, Look::Ghost, true).clicked()
    }

    pub(super) fn page_growth(&mut self, ui: &mut Ui) {
        let mut r = ui.max_rect();
        let note = t!("Membandingkan ukuran folder dengan pindaian sebelumnya.", "Compares folder sizes with an earlier scan.");
        self.header(ui, &mut r, icon::GROWTH, pal().ink, t!("Apa yang bertambah?", "What grew?"), note);
        let options = self.growth.comparable();
        let (Some(res), Some(g), Some(base)) = (&self.result, &self.growth.growth, self.growth.base) else {
            panel(ui.painter(), r);
            let c = r.center();
            glyph(ui.painter(), c - vec2(0.0, 62.0), icon::GROWTH, 38.0, pal().faint);
            center(ui.painter(), c - vec2(0.0, 10.0), t!("Ini pindaian pertama yang tercatat", "This is the first recorded scan"), display(20.0), pal().ink);
            let more = t!(
                "Ukuran folder Anda sudah dicatat. Pindai lagi besok atau minggu depan, dan halaman ini menunjukkan folder mana yang membengkak.",
                "Your folder sizes are now recorded. Scan again tomorrow or next week, and this page shows which folders swelled."
            );
            let g = ui.painter().layout(more.into(), text(14.5), pal().muted, 460.0);
            ui.painter().galley(pos2(c.x - 230.0, c.y + 14.0), g, pal().muted);
            return;
        };
        let (base_o, show) = (ui.opacity(), Reveal::new(ui.ctx(), self.filled));

        // Atas: selisihnya, lalu grafik ruang terpakai dari pindaian ke pindaian.
        let mut top = cut_top(&mut r, 138.0);
        cut_top(&mut r, 14.0);
        let a = show.place(ui, base_o, 0, cut_left(&mut top, 320.0));
        cut_left(&mut top, 14.0);
        let p = ui.painter();
        panel(p, a);
        let x = a.left() + 22.0;
        let since = self.growth.marks[base].at;
        line(p, x, a.top() + 26.0, &f!("Sejak {}, {}", "Since {}, {}", fmt::moment(since), fmt::ago(since)), text(13.0), pal().muted, a.width() - 44.0);
        line(p, x, a.top() + 62.0, &fmt::change((g.net as f64 * show.grow() as f64) as i64), display(32.0), tone(g.net), a.width() - 44.0);
        let w = line(p, x, a.top() + 104.0, t!("Bertambah ", "Grew "), text(13.0), pal().muted, 120.0);
        let w = w + line(p, x + w, a.top() + 104.0, &fmt::size(g.grew as u64), display(13.5), pal().amber, 90.0) + 18.0;
        let w = w + line(p, x + w, a.top() + 104.0, t!("Berkurang ", "Shrank "), text(13.0), pal().muted, 120.0);
        line(p, x + w, a.top() + 104.0, &fmt::size(g.shrank.unsigned_abs()), display(13.5), pal().mint, 90.0);

        let a = show.place(ui, base_o, 2, top);
        let chosen = self.chart(ui, a, &options, base, show.grow());
        ui.set_opacity(base_o);

        // Bawah: catatan, daftar perubahan, dan rinciannya.
        let mut notes: Vec<String> = vec![];
        if g.uneven {
            notes.push(t!("Salah satu pindaian memakai mode administrator, jadi sebagian selisih berasal dari folder yang dulu tidak terbaca.", "One of the scans used administrator mode, so part of the difference comes from folders that could not be read before.").into());
        }
        if g.unseen.abs() >= 4 * STEP {
            notes.push(f!("{} lagi berubah di luar yang bisa dipindai, misalnya titik pemulihan atau folder terkunci.", "Another {} changed outside what can be scanned, such as restore points or locked folders.", fmt::change(g.unseen)));
        }
        for s in notes {
            let slot = cut_bottom(&mut r, 24.0);
            glyph(ui.painter(), pos2(slot.left() + 9.0, slot.bottom() - 9.0), icon::INFO, 13.0, pal().muted);
            line(ui.painter(), slot.left() + 26.0, slot.bottom() - 9.0, &s, text(13.0), pal().muted, slot.width() - 30.0);
        }
        // Tanpa perubahan tidak ada yang perlu dirinci, jadi daftarnya memakai seluruh lebar.
        let mut side = Rect::NOTHING;
        if !g.changes.is_empty() {
            side = cut_right(&mut r, 310.0);
            cut_right(&mut r, 14.0);
            panel(ui.painter(), side);
        }
        panel(ui.painter(), r);
        let mut pick = None;
        if g.changes.is_empty() {
            glyph(ui.painter(), r.center() - vec2(0.0, 24.0), icon::CHECK, 28.0, pal().mint);
            center(ui.painter(), r.center() + vec2(0.0, 14.0), t!("Tidak ada folder yang berubah lebih dari 50 MB.", "No folder changed by more than 50 MB."), text(14.5), pal().muted);
        }
        let most = g.changes.iter().map(|c| c.delta.abs()).max().unwrap_or(1) as f32;
        let selected = self.growth.selected;
        let media = &self.media;
        ui.scope_builder(egui::UiBuilder::new().max_rect(r.shrink2(vec2(1.0, 13.0))).id_salt("perubahan"), |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 56.0, g.changes.len(), |ui, range| {
                for (n, i) in range.enumerate() {
                    let c = &g.changes[i];
                    let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), egui::Sense::hover());
                    let slot = show.place(ui, base_o, 3 + n, slot);
                    let (name, up) = split(&c.path);
                    if row(ui, slot, &c.path, selected == i, pal().ink, name).clicked() {
                        pick = Some(i);
                    }
                    let p = ui.painter();
                    let y = slot.center().y;
                    let mark = Rect::from_center_size(pos2(slot.left() + 34.0, y), vec2(32.0, 32.0));
                    match c.dir {
                        Some(id) => {
                            let area = pages::area_of(&res.tree, media, Some(id));
                            rounded(p, mark, 9.0, area.color(), Stroke::NONE);
                            glyph(p, mark.center(), if res.tree.dirs[id as usize].parent == scan::NONE { icon::DRIVE } else { icon::FOLDER }, 15.0, area.ink());
                        }
                        None => chip(p, mark, icon::DELETE, pal().steel),
                    }
                    let right = slot.right() - 18.0;
                    line_right(p, right, y - 10.0, &fmt::change(c.delta), display(15.0), tone(c.delta));
                    meter(p, Rect::from_min_size(pos2(right - 92.0, y + 8.0), vec2(92.0, 5.0)), c.delta.abs() as f32 / most * show.grow(), tone(c.delta));
                    let w = right - 112.0 - slot.left() - 64.0;
                    line(p, slot.left() + 64.0, y - 10.0, name, text(14.0), pal().ink, w);
                    line(p, slot.left() + 64.0, y + 11.0, up, text(12.5), pal().muted, w);
                    p.hline(slot.x_range().shrink(14.0), slot.bottom(), Stroke::new(1.0_f32, pal().line.gamma_multiply(0.5)));
                }
            });
        });

        // Rincian.
        enum Do {
            Map(u32),
            Safe,
            Open(String),
        }
        let act = g.changes.get(selected).and_then(|c| {
            perf::detail(ui, side, ("rincian perubahan", selected), |ui, w| {
                let mut act = None;
                perf::say(ui, split(&c.path).0, bold(16.0), pal().ink);
                ui.add_space(8.0);
                perf::say(ui, &fmt::change(c.delta), display(22.0), tone(c.delta));
                ui.add_space(6.0);
                let rule = c.dir.and_then(|id| res.tree.dirs[id as usize].rule);
                let why = match (c.dir, rule) {
                    (None, _) => t!("Folder ini sudah tidak ada.", "This folder no longer exists.").to_string(),
                    (_, Some(rule)) => rule.info().what.to_string(),
                    (Some(id), _) => pages::describe(&res.tree, media, Some(id)).2.to_string(),
                };
                perf::say(ui, &why, text(14.0), pal().ink);
                if c.rest {
                    ui.add_space(6.0);
                    perf::say(ui, t!("Tidak termasuk subfolder yang tercantum terpisah di daftar.", "Subfolders listed separately are not counted here."), text(13.0), pal().muted);
                }
                ui.add_space(2.0);
                perf::facts(ui, &[(t!("Dulu", "Before"), before_text(c)), (t!("Sekarang", "Now"), fmt::size(c.now)), (t!("Folder", "Folder"), c.path.clone())]);
                if !c.files.is_empty() {
                    ui.add_space(12.0);
                    perf::say(ui, t!("File besar yang baru", "New large files"), text(12.5), pal().muted);
                    for (path, size) in &c.files {
                        let (slot, _) = ui.allocate_exact_size(vec2(w, 26.0), egui::Sense::hover());
                        let name = split(path).0;
                        let (icon, color) = kind_look(rules::kind(name));
                        let p = ui.painter();
                        glyph(p, pos2(slot.left() + 8.0, slot.center().y), icon, 14.0, color);
                        let used = line_right(p, slot.right(), slot.center().y, &fmt::size(*size), display(13.0), pal().ink);
                        line(p, slot.left() + 24.0, slot.center().y, name, text(13.5), pal().ink, w - 34.0 - used);
                    }
                }
                ui.add_space(16.0);
                let add = |ui: &mut Ui, id: &str, c: char, label: &str| {
                    let (b, _) = ui.allocate_exact_size(vec2(w.min(230.0), 36.0), egui::Sense::hover());
                    ui.add_space(8.0);
                    button(ui, b, id, Some(c), label, Look::Ghost, true).clicked()
                };
                if let Some(id) = c.dir {
                    if rule.is_some() && add(ui, "ke aman", icon::BROOM, t!("Bersihkan di Aman dihapus", "Clean in Safe to delete")) {
                        act = Some(Do::Safe);
                    }
                    if add(ui, "ke peta", icon::MAP, t!("Lihat di peta", "Show on the map")) {
                        act = Some(Do::Map(id));
                    }
                    if add(ui, "ke explorer", icon::OPEN, t!("Buka di Explorer", "Open in Explorer")) {
                        act = Some(Do::Open(c.path.clone()));
                    }
                }
                act
            })
        });
        if let Some(i) = pick {
            self.growth.selected = i;
        }
        if let Some(i) = chosen {
            self.growth.choose(i, self.result.as_ref());
            self.filled = Instant::now();
        }
        match act {
            Some(Do::Safe) => self.go(Page::Safe),
            Some(Do::Map(id)) => {
                let tree = self.result.as_ref().map(|r| &r.tree);
                // Folder tanpa subfolder tidak punya peta sendiri; tunjukkan induknya.
                let to = tree.map(|t| if t.child_ids(id).is_empty() { t.dirs[id as usize].parent } else { id }).filter(|&i| i != scan::NONE);
                self.go(Page::Map);
                self.open_folder(to);
            }
            Some(Do::Open(path)) => {
                win::launch(&path, "", false);
            }
            None => {}
        }
    }

    /// Grafik ruang terpakai. Setiap titik adalah satu pindaian dan bisa diklik untuk dijadikan pembanding.
    fn chart(&self, ui: &mut Ui, r: Rect, options: &[usize], base: usize, grow: f32) -> Option<usize> {
        let marks = &self.growth.marks;
        let now = marks.last()?;
        let points: Vec<(usize, u64)> = options.iter().copied().chain([marks.len() - 1]).map(|i| (i, marks[i].used(now).unwrap_or(0))).collect();
        let p = ui.painter().clone();
        panel(&p, r);
        line(&p, r.left() + 22.0, r.top() + 24.0, t!("Ruang terpakai tiap pindaian", "Space used at each scan"), bold(13.5), pal().ink, r.width() * 0.5);
        let hint = t!("Klik titik untuk membandingkan", "Click a point to compare");
        if options.len() > 1 && r.width() > 460.0 {
            line_right(&p, r.right() - 22.0, r.top() + 24.0, hint, text(12.5), pal().muted);
        }
        let plot = Rect::from_min_max(pos2(r.left() + 44.0, r.top() + 62.0), pos2(r.right() - 44.0, r.bottom() - 34.0));
        let (low, high) = points.iter().fold((u64::MAX, 0), |(a, b), x| (a.min(x.1), b.max(x.1)));
        let span = (high - low).max(1) as f32;
        let at = |n: usize| {
            let x = plot.left() + plot.width() * n as f32 / (points.len() - 1).max(1) as f32;
            let y = if high == low { 0.5 } else { (points[n].1 - low) as f32 / span };
            pos2(x, plot.bottom() - plot.height() * y)
        };
        p.hline(plot.x_range().expand(22.0), r.bottom() - 32.0, Stroke::new(1.0_f32, pal().line));
        let clip = p.with_clip_rect(Rect::from_min_max(r.min, pos2(plot.left() - 10.0 + (plot.width() + 54.0) * grow, r.bottom())));
        clip.add(egui::Shape::line((0..points.len()).map(at).collect(), Stroke::new(2.0_f32, pal().steel)));
        let mut chosen = None;
        let step = plot.width() / (points.len() - 1).max(1) as f32;
        for (n, &(i, used)) in points.iter().enumerate() {
            let c = at(n);
            let newest = n + 1 == points.len();
            let hit = Rect::from_center_size(pos2(c.x, r.center().y + 14.0), vec2(step.min(88.0), r.height() - 34.0)).intersect(r);
            let when = fmt::moment(marks[i].at);
            let mut hot = false;
            if !newest {
                let resp = ui.interact(hit, ui.id().with(("titik", marks[i].at)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let name = f!("Bandingkan dengan {when}", "Compare with {when}");
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, i == base, &name));
                hot = resp.hovered() || show_focus(ui, &resp);
                if resp.on_hover_text(format!("{when}\n{}", fmt::size(used))).clicked() && i != base {
                    chosen = Some(i);
                }
            }
            let main = i == base || newest;
            let color = if newest { pal().ink } else if main { pal().blue } else { pal().steel };
            clip.circle(c, if main || hot { 6.0 } else { 4.5 }, if main { color } else { pal().panel }, Stroke::new(2.0_f32, color));
            if main || hot {
                // Angka di atas titik, tanggal di bawah sumbu. Di tepi, tulisannya digeser supaya tetap di dalam.
                let clear = !hot || main || (n as i64 - points.iter().position(|x| x.0 == base).unwrap_or(0) as i64).abs() as f32 * step > 90.0;
                if clear {
                    center(&clip, pos2(c.x, c.y - 15.0), &fmt::size(used), display(13.0), pal().ink);
                    let day = if newest { t!("Sekarang", "Now").to_string() } else { when };
                    center(&clip, pos2(c.x, r.bottom() - 17.0), &day, text(12.0), if main { color } else { pal().muted });
                }
            }
        }
        chosen
    }
}

/// (nama, folder induk) sebuah path.
fn split(path: &str) -> (&str, &str) {
    let p = path.trim_end_matches('\\');
    match p.rsplit_once('\\') {
        Some((up, name)) => (name, up),
        None => (path, t!("Perubahan kecil-kecil di drive ini", "Small changes across this drive")),
    }
}
