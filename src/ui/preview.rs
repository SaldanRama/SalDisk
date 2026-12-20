//! Pratinjau foto, video, dan dokumen. Gambarnya dibuat oleh Windows di latar belakang, jadi jenis file yang didukung
//! sama dengan di Explorer, dan daftar file tetap lancar.

use super::motion::*;
use super::theme::*;
use super::widgets::*;
use super::*;
use eframe::egui::{epaint::RectShape, ColorImage, TextureHandle, TextureOptions};

type Key = (String, i32);

/// Sisi terpanjang gambar di panel rincian dan di tampilan besar.
const SMALL: i32 = 512;
const LARGE: i32 = 1280;
/// Sebagian pembuka file video bisa macet; setelah ini dianggap tidak tersedia.
const PATIENCE: Duration = Duration::from_secs(8);

#[derive(Default)]
pub struct Previews {
    ready: HashMap<Key, (Option<TextureHandle>, Instant)>,
    flying: Vec<(Key, Receiver<Option<ColorImage>>, Instant)>,
    /// File yang sedang dilihat, dan sejak kapan.
    looking: Option<(Key, Instant)>,
    /// Tampilan besar sedang dibuka, dan sejak kapan.
    pub open: Option<Instant>,
}

pub enum View {
    Loading,
    Nothing,
    Ready(TextureHandle, Instant),
}

/// Jenis file yang biasanya punya gambar kecil.
fn pictured(k: Kind) -> bool {
    matches!(k, Kind::Image | Kind::Video | Kind::Document | Kind::Project | Kind::Audio)
}

/// Jenis file yang aman dibuka langsung dengan program bawaannya.
fn playable(k: Kind) -> bool {
    matches!(k, Kind::Image | Kind::Video | Kind::Audio | Kind::Document)
}

impl Previews {
    fn get(&mut self, ctx: &egui::Context, path: &str, side: i32) -> View {
        self.flying.retain(|(key, rx, at)| {
            let image = match rx.try_recv() {
                Ok(image) => image,
                Err(TryRecvError::Empty) if at.elapsed() < PATIENCE => return true,
                Err(_) => None,
            };
            let texture = image.map(|i| ctx.load_texture(&key.0, i, TextureOptions::LINEAR));
            if self.ready.len() > 40 {
                self.ready.clear();
            }
            self.ready.insert(key.clone(), (texture, Instant::now()));
            false
        });
        let key = (path.to_string(), side);
        if let Some((texture, at)) = self.ready.get(&key) {
            return texture.clone().map_or(View::Nothing, |t| View::Ready(t, *at));
        }
        if self.looking.as_ref().is_none_or(|l| l.0 != key) {
            self.looking = Some((key.clone(), Instant::now()));
        }
        // Tunggu sebentar, supaya melewati banyak file dengan tombol panah tidak membuat pratinjau semuanya.
        let settled = self.looking.as_ref().is_some_and(|l| l.1.elapsed() > Duration::from_millis(90));
        if settled && self.flying.len() < 3 && !self.flying.iter().any(|f| f.0 == key) {
            let (tx, rx) = channel();
            let (path, ctx) = (key.0.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _com = win::Com::new();
                let image = win::thumbnail(&path, side).map(|(w, h, px)| ColorImage::from_rgba_premultiplied([w, h], &px));
                let _ = tx.send(image);
                ctx.request_repaint();
            });
            self.flying.push((key, rx, Instant::now()));
        }
        ctx.request_repaint_after(Duration::from_millis(if settled { 250 } else { 40 }));
        View::Loading
    }
}

/// Letak gambar di dalam `room` tanpa mengubah bentuknya.
fn fit(size: egui::Vec2, room: Rect, enlarge: bool) -> Rect {
    let scale = (room.width() / size.x).min(room.height() / size.y);
    Rect::from_center_size(room.center(), size * scale.min(if enlarge { 2.0 } else { 1.0 }))
}

fn picture(p: &egui::Painter, r: Rect, round: f32, t: &TextureHandle, alpha: f32) {
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    p.add(RectShape::filled(r, round, Color32::WHITE.gamma_multiply(alpha)).with_texture(t.id(), uv));
}

/// Gambar kecil di atas rincian file. Tidak memakan tempat bila jenis filenya memang tidak punya gambar.
pub(super) fn show(previews: &mut Previews, ui: &mut Ui, path: &str, w: f32) {
    let kind = rules::kind(path);
    if !pictured(kind) {
        return;
    }
    let view = previews.get(ui.ctx(), path, SMALL);
    // Selain foto dan video, banyak file yang tidak punya gambar; tempatnya baru dibuka setelah gambarnya ada.
    if matches!(view, View::Nothing) || matches!(view, View::Loading) && !matches!(kind, Kind::Image | Kind::Video) {
        return;
    }
    let (r, _) = ui.allocate_exact_size(vec2(w, w * 0.62), egui::Sense::hover());
    ui.add_space(14.0);
    rounded(ui.painter(), r, 10.0, pal().soft, Stroke::NONE);
    let View::Ready(t, at) = view else {
        let turn = turn(ui.ctx(), 0.8);
        comet(ui.painter(), r.center(), 12.0, 2.5, turn, 0.5, pal().muted);
        return;
    };
    let shown = since(ui.ctx(), at, 0.25);
    let b = fit(t.size_vec2(), r, false);
    let resp = ui.interact(r, ui.id().with("pratinjau"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let name = t!("Perbesar pratinjau", "Enlarge preview");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    let h = flow(ui, resp.id, resp.hovered() || show_focus(ui, &resp));
    let p = ui.painter();
    picture(p, b, if b.width() > r.width() - 2.0 { 10.0 } else { 4.0 }, &t, shown);
    if kind == Kind::Video {
        badge(p, b.center(), 22.0 + 2.0 * h, icon::PLAY, shown);
    }
    badge(p, r.right_bottom() - vec2(20.0, 20.0), 13.0, icon::ZOOM, h);
    if show_focus(ui, &resp) {
        p.rect_stroke(r, 10, Stroke::new(1.5_f32, pal().ink), egui::StrokeKind::Outside);
    }
    if resp.on_hover_text(name).clicked() {
        previews.open = Some(Instant::now());
    }
}

impl App {
    /// Tampilan besar di atas jendela. Panah atas dan bawah tetap memindahkan pilihan di daftar.
    pub(super) fn show_viewer(&mut self, ctx: &egui::Context) {
        let Some(opened) = self.previews.open else { return };
        let file = match (&self.result, self.table.selected, self.page) {
            (Some(r), Some(i), Page::Files(_)) if !self.busy() => r.large.get(i as usize).map(|f| (r.tree.file_path(f), f.name.to_string(), f.size)),
            _ => None,
        };
        let Some((path, name, size)) = file else {
            self.previews.open = None;
            return;
        };
        let kind = rules::kind(&name);
        let view = self.previews.get(ctx, &path, LARGE);
        let t = since(ctx, opened, 0.2);
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::new("pratinjau besar")).frame(egui::Frame::new()).backdrop_color(Color32::from_black_alpha((190.0 * t) as u8));
        let out = modal.show(ctx, |ui| {
            ui.set_opacity(t);
            let screen = ctx.content_rect();
            let (mut r, _) = ui.allocate_exact_size(vec2((screen.width() * 0.84).min(1180.0), screen.height() - 64.0), egui::Sense::hover());
            rounded(ui.painter(), r, 16.0, pal().panel, Stroke::new(1.0_f32, pal().line));
            let mut bar = cut_bottom(&mut r, 66.0).shrink2(vec2(20.0, 13.0));
            if button(ui, cut_right(&mut bar, 92.0), "tutup pratinjau", None, t!("Tutup", "Close"), Look::Ghost, true).clicked() {
                close = true;
            }
            cut_right(&mut bar, 10.0);
            if playable(kind) {
                let (c, label) = if matches!(kind, Kind::Video | Kind::Audio) { (icon::PLAY, t!("Putar", "Play")) } else { (icon::OPEN, t!("Buka", "Open")) };
                if button(ui, cut_right(&mut bar, 112.0), "putar", Some(c), label, Look::Solid(pal().ink), true).clicked() {
                    win::launch(&path, "", false);
                }
                cut_right(&mut bar, 14.0);
            }
            let (c, color) = kind_look(kind);
            glyph(ui.painter(), pos2(bar.left() + 10.0, bar.center().y), c, 18.0, color);
            line(ui.painter(), bar.left() + 32.0, bar.center().y - 9.0, &name, bold(14.5), pal().ink, bar.width() - 32.0);
            let mut note = fmt::size(size);
            if kind == Kind::Video {
                note += t!(". Cuplikan satu gambar; tekan Putar untuk menontonnya.", ". A single frame; press Play to watch it.");
            }
            line(ui.painter(), bar.left() + 32.0, bar.center().y + 11.0, &note, text(13.0), pal().muted, bar.width() - 32.0);

            let room = r.shrink(18.0);
            let p = ui.painter();
            match view {
                View::Ready(t, at) => {
                    let b = fit(t.size_vec2(), room, true);
                    picture(p, b, 8.0, &t, since(ctx, at, 0.25));
                }
                View::Loading => {
                    // Sambil menunggu, gambar kecilnya sudah bisa dilihat.
                    if let Some((Some(t), _)) = self.previews.ready.get(&(path.clone(), SMALL)) {
                        picture(p, fit(t.size_vec2(), room, true), 8.0, t, 0.6);
                    }
                    let turn = turn(ctx, 0.8);
                    comet(p, room.center(), 20.0, 3.0, turn, 0.5, pal().muted);
                }
                View::Nothing => {
                    glyph(p, room.center() - vec2(0.0, 22.0), c, 44.0, pal().faint);
                    center(p, room.center() + vec2(0.0, 28.0), t!("Windows tidak punya pratinjau untuk file ini.", "Windows has no preview for this file."), text(14.5), pal().muted);
                }
            }
        });
        if close || out.should_close() {
            self.previews.open = None;
        }
    }
}

/// Ikon putih di atas lingkaran gelap, terbaca di atas gambar apa pun.
fn badge(p: &egui::Painter, c: egui::Pos2, radius: f32, icon: char, alpha: f32) {
    if alpha > 0.0 {
        p.circle_filled(c, radius, Color32::from_black_alpha((165.0 * alpha) as u8));
        glyph(p, c, icon, radius * 0.9, Color32::WHITE.gamma_multiply(alpha));
    }
}
