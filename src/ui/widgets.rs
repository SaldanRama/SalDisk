//! Komponen tampilan. Semua bisa dipakai dengan keyboard dan terbaca pembaca layar.

use super::motion::*;
use super::theme::*;
use eframe::egui::{
    self, pos2, text::LayoutJob, text::TextWrapping, vec2, Align2, Color32, FontId, Galley, Id, Painter, Pos2, Rect, Response, Sense,
    Shape, Stroke, TextFormat, Ui, WidgetInfo, WidgetType,
};
use std::f32::consts::TAU;
use std::sync::Arc;

// ---------------------------------------------------------------- membagi ruang

pub fn cut_top(r: &mut Rect, h: f32) -> Rect {
    let out = Rect::from_min_max(r.min, pos2(r.max.x, r.min.y + h));
    r.min.y += h;
    out
}
pub fn cut_bottom(r: &mut Rect, h: f32) -> Rect {
    let out = Rect::from_min_max(pos2(r.min.x, r.max.y - h), r.max);
    r.max.y -= h;
    out
}
pub fn cut_left(r: &mut Rect, w: f32) -> Rect {
    let out = Rect::from_min_max(r.min, pos2(r.min.x + w, r.max.y));
    r.min.x += w;
    out
}
pub fn cut_right(r: &mut Rect, w: f32) -> Rect {
    let out = Rect::from_min_max(pos2(r.max.x - w, r.min.y), r.max);
    r.max.x -= w;
    out
}

// ---------------------------------------------------------------- menggambar

pub fn rounded(p: &Painter, r: Rect, radius: f32, fill: Color32, stroke: Stroke) {
    p.rect(r, radius, fill, stroke, egui::StrokeKind::Inside);
}

pub fn panel(p: &Painter, r: Rect) {
    rounded(p, r, 12.0, PANEL, Stroke::new(1.0_f32, LINE));
}

/// Teks satu baris yang dipotong dengan elipsis bila tidak muat.
pub fn elide(p: &Painter, s: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(s.to_owned(), TextFormat::simple(font, color));
    job.wrap = TextWrapping { max_width: width.max(0.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    p.layout_job(job)
}

/// Teks satu baris, rata kiri, di tengah secara vertikal pada `y`. Mengembalikan lebarnya.
pub fn line(p: &Painter, x: f32, y: f32, s: &str, font: FontId, color: Color32, width: f32) -> f32 {
    let g = elide(p, s, font, color, width);
    let size = g.size();
    p.galley(pos2(x, y - size.y / 2.0), g, color);
    size.x
}

pub fn line_right(p: &Painter, x: f32, y: f32, s: &str, font: FontId, color: Color32) -> f32 {
    p.text(pos2(x, y), Align2::RIGHT_CENTER, s, font, color).width()
}

pub fn center(p: &Painter, at: Pos2, s: &str, font: FontId, color: Color32) {
    p.text(at, Align2::CENTER_CENTER, s, font, color);
}

/// Paragraf yang boleh turun baris. Mengembalikan tingginya.
pub fn para(p: &Painter, at: Pos2, s: &str, font: FontId, color: Color32, width: f32) -> f32 {
    let g = p.layout(s.to_owned(), font, color, width);
    let h = g.size().y;
    p.galley(at, g, color);
    h
}

pub fn glyph(p: &Painter, at: Pos2, c: char, size: f32, color: Color32) {
    p.text(at, Align2::CENTER_CENTER, c, icons(size), color);
}

/// Ikon di dalam bidang kecil berwarna senada.
pub fn chip(p: &Painter, r: Rect, c: char, color: Color32) {
    rounded(p, r, r.width() * 0.26, color.gamma_multiply(0.09), Stroke::NONE);
    glyph(p, r.center(), c, r.width() * 0.46, color);
}

/// Batang perbandingan.
pub fn meter(p: &Painter, r: Rect, fraction: f32, color: Color32) {
    let round = r.height() / 2.0;
    p.rect_filled(r, round, TRACK);
    if fraction > 0.0 {
        let w = (r.width() * fraction.min(1.0)).max(r.height());
        p.rect_filled(Rect::from_min_size(r.min, vec2(w, r.height())), round, color);
    }
}

/// Busur lingkaran. `from` dan `to` adalah bagian putaran, dimulai dari atas searah jarum jam.
pub fn arc(p: &Painter, c: Pos2, radius: f32, width: f32, from: f32, to: f32, color: Color32) {
    if to <= from {
        return;
    }
    let n = ((to - from) * 160.0).ceil().max(2.0) as usize;
    let at = |i: usize| c + egui::Vec2::angled((from + (to - from) * i as f32 / n as f32) * TAU - TAU / 4.0) * radius;
    p.add(Shape::line((0..=n).map(at).collect(), Stroke::new(width, color)));
}

/// Busur berputar dengan ekor yang memudar.
pub fn comet(p: &Painter, c: Pos2, radius: f32, width: f32, head: f32, length: f32, color: Color32) {
    const N: usize = 14;
    for i in 0..N {
        let from = head - length * (1.0 - i as f32 / N as f32);
        arc(p, c, radius, width, from, from + length / N as f32 + 0.002, color.gamma_multiply((i + 1) as f32 / N as f32));
    }
}

/// Cincin berisi bagian-bagian berwarna dengan sela tipis. Yang belum terisi tampak sebagai jalur abu-abu.
pub fn ring(p: &Painter, c: Pos2, radius: f32, width: f32, upto: f32, parts: &[(f32, Color32)]) {
    arc(p, c, radius, width, 0.0, 1.0, TRACK);
    let gap = 1.25 / (radius * TAU);
    let mut at = 0.0;
    for (size, color) in parts {
        arc(p, c, radius, width, at + gap, (at + size - gap).min(upto), *color);
        at += size;
    }
}

/// Lambang SalDisk: huruf S dari dua busur cakram. Bentuknya sama dengan ikon aplikasi. `t` adalah bagian yang sudah tergambar.
pub fn logo(p: &Painter, r: Rect, t: f32) {
    let u = r.width();
    rounded(p, r, u * 0.25, INK, Stroke::NONE);
    let (radius, width) = (u * 0.145, u * 0.115);
    let c = r.center();
    arc(p, c + vec2(0.0, radius), radius, width, 0.70 * (1.0 - t), 0.70, Color32::WHITE);
    arc(p, c - vec2(0.0, radius), radius, width, -0.50, -0.50 + 0.70 * t, Color32::from_rgb(0x4C, 0xD9, 0x9A));
}

// ---------------------------------------------------------------- kontrol

/// Cincin fokus hanya muncul saat aplikasi dipakai dengan keyboard.
pub fn show_focus(ui: &Ui, resp: &Response) -> bool {
    resp.has_focus() && ui.data(|d| d.get_temp(Id::new("keyboard")).unwrap_or(false))
}

fn focus_ring(ui: &Ui, resp: &Response, r: Rect) {
    if show_focus(ui, resp) {
        ui.painter().rect_stroke(r.expand(2.0), 10, Stroke::new(1.5_f32, INK), egui::StrokeKind::Outside);
    }
}

fn clickable(ui: &Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug, enabled: bool, name: &str) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let resp = ui.interact(r, ui.id().with(Id::new(id)), sense);
    let label = name.to_owned();
    resp.widget_info(move || WidgetInfo::labeled(WidgetType::Button, enabled, &label));
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    /// Tindakan utama halaman, berwarna sesuai artinya.
    Solid(Color32),
    Ghost,
}

/// Lebar tombol yang pas untuk isinya.
pub fn button_width(ui: &Ui, c: Option<char>, s: &str, look: Look) -> f32 {
    let font = if look == Look::Ghost { text(13.5) } else { bold(14.0) };
    ui.painter().layout_no_wrap(s.to_owned(), font, INK).size().x + if c.is_some() { 24.0 } else { 0.0 } + 32.0
}

/// Tombol persegi berisi ikon saja; `name` untuk petunjuk dan pembaca layar.
pub fn icon_button(ui: &Ui, r: Rect, c: char, name: &str, enabled: bool) -> Response {
    let resp = clickable(ui, r, name, enabled, name);
    let t = flow(ui, resp.id, resp.hovered() && enabled);
    rounded(ui.painter(), r, 7.0, PANEL.lerp_to_gamma(SOFT, t), Stroke::new(1.0_f32, LINE));
    glyph(ui.painter(), r.center(), c, 14.0, if enabled { INK } else { FAINT });
    focus_ring(ui, &resp, r);
    resp.on_hover_text(name)
}

pub fn button(ui: &Ui, r: Rect, id: &str, c: Option<char>, s: &str, look: Look, enabled: bool) -> Response {
    let resp = clickable(ui, r, id, enabled, s);
    let t = flow(ui, resp.id, resp.hovered() && enabled);
    // Tombol sedikit mengecil selama ditekan.
    let down = flow(ui, resp.id.with("tekan"), resp.is_pointer_button_down_on() && enabled);
    let r = r.shrink(1.5 * down);
    let alpha = if enabled { 1.0 } else { 0.35 };
    let p = ui.painter();
    let (ink, font) = match look {
        Look::Solid(color) => {
            if enabled {
                rounded(p, r, 9.0, color.lerp_to_gamma(if color == INK { Color32::WHITE } else { Color32::BLACK }, t * 0.14 + down * 0.08), Stroke::NONE);
                (ON_COLOR, bold(14.0))
            } else {
                rounded(p, r, 9.0, SOFT, Stroke::NONE);
                (MUTED.gamma_multiply(0.7), bold(14.0))
            }
        }
        Look::Ghost => {
            rounded(p, r, 9.0, PANEL.lerp_to_gamma(SOFT, t), Stroke::new(1.0_f32, LINE.lerp_to_gamma(FAINT, 0.4 + 0.4 * t)));
            (INK.gamma_multiply(alpha), text(13.5))
        }
    };
    let g = p.layout_no_wrap(s.to_owned(), font, ink);
    let w = g.size().x + if c.is_some() { 24.0 } else { 0.0 };
    let mut x = r.center().x - w / 2.0;
    if let Some(c) = c {
        glyph(p, pos2(x + 8.0, r.center().y), c, 15.0, ink);
        x += 24.0;
    }
    p.galley(pos2(x, r.center().y - g.size().y / 2.0), g, ink);
    focus_ring(ui, &resp, r);
    resp
}

pub fn link(ui: &Ui, at: Pos2, id: &str, s: &str, color: Color32) -> Response {
    let g = ui.painter().layout_no_wrap(s.to_owned(), text(13.0), color);
    let r = Rect::from_min_size(at, g.size());
    let resp = clickable(ui, r.expand2(vec2(4.0, 5.0)), id, true, s);
    ui.painter().galley(at, g, color);
    let t = flow(ui, resp.id, resp.hovered());
    if t > 0.0 {
        ui.painter().hline(r.left()..=r.left() + r.width() * t, r.bottom() - 1.0, Stroke::new(1.0_f32, color));
    }
    focus_ring(ui, &resp, r);
    resp
}

/// Kotak centang. `r` adalah area kliknya; kotaknya digambar di tengah.
pub fn checkbox(ui: &Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug, on: bool, enabled: bool, color: Color32, name: &str) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let resp = ui.interact(r, ui.id().with(("cek", Id::new(id))), sense);
    let label = name.to_owned();
    resp.widget_info(move || WidgetInfo::selected(WidgetType::Checkbox, enabled, on, &label));
    let b = Rect::from_center_size(r.center(), vec2(18.0, 18.0));
    let t = flow(ui, resp.id, on);
    let edge = if on || resp.hovered() && enabled { color } else { FAINT };
    let a = if enabled { 1.0 } else { 0.4 };
    let p = ui.painter();
    rounded(p, b, 5.0, BG.lerp_to_gamma(color, t).gamma_multiply(a), Stroke::new(1.5_f32, edge.gamma_multiply(a)));
    if on {
        tick(p, b.center(), 11.0, 1.75, t, ON_COLOR);
    }
    focus_ring(ui, &resp, b);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Saklar nyala atau mati.
pub fn switch(ui: &Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug, on: bool, name: &str) -> Response {
    let resp = ui.interact(r.expand(5.0), ui.id().with(("saklar", Id::new(id))), Sense::click());
    let label = name.to_owned();
    resp.widget_info(move || WidgetInfo::selected(WidgetType::Checkbox, true, on, &label));
    let t = flow(ui, resp.id, on);
    let p = ui.painter();
    let off = if resp.hovered() { MUTED } else { FAINT };
    rounded(p, r, r.height() / 2.0, off.lerp_to_gamma(MINT, t), Stroke::NONE);
    let radius = r.height() / 2.0 - 3.0;
    let x = egui::lerp(r.left() + radius + 3.0..=r.right() - radius - 3.0, t);
    p.circle_filled(pos2(x, r.center().y), radius, ON_COLOR);
    focus_ring(ui, &resp, r);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Garis kecil dari nilai 0 sampai 1. Nilai terbaru berada di kanan; `room` adalah jumlah titik bila penuh.
/// `t` adalah bagian pergeseran ke kiri yang sudah dijalani sejak nilai terakhir masuk.
pub fn spark(p: &Painter, r: Rect, values: &[f32], room: usize, t: f32, color: Color32) {
    p.hline(r.x_range(), r.bottom(), Stroke::new(1.0_f32, LINE));
    let step = r.width() / (room - 1) as f32;
    let at = |i: usize| pos2(r.right() - ((values.len() - i) as f32 - 2.0 + t) * step, r.bottom() - values[i].clamp(0.0, 1.0) * r.height());
    if values.len() > 1 {
        let p = p.with_clip_rect(r.expand(2.0).intersect(p.clip_rect()));
        p.add(Shape::line((0..values.len()).map(at).collect(), Stroke::new(1.75_f32, color)));
    }
}

/// Pilihan berderet, hanya satu yang aktif.
pub fn segments<T: Copy + PartialEq>(ui: &Ui, at: Pos2, h: f32, id: &str, options: &[(T, &str)], value: &mut T, color: Color32) -> f32 {
    let p = ui.painter();
    let widths: Vec<f32> = options.iter().map(|o| p.layout_no_wrap(o.1.to_owned(), text(13.0), INK).size().x + 24.0).collect();
    let total: f32 = widths.iter().sum();
    rounded(p, Rect::from_min_size(at, vec2(total, h)), 9.0, SOFT, Stroke::NONE);
    // Latar pilihan digambar di bawah tulisan dan bergeser ke pilihan baru.
    let pill = p.add(Shape::Noop);
    let mut x = at.x;
    for ((v, label), w) in options.iter().zip(widths) {
        let r = Rect::from_min_size(pos2(x, at.y), vec2(w, h));
        let on = *v == *value;
        let resp = ui.interact(r, ui.id().with((id, *label)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let name = label.to_string();
        resp.widget_info(move || WidgetInfo::selected(WidgetType::RadioButton, true, on, &name));
        if resp.clicked() {
            *value = *v;
        }
        if on {
            let [left, wide] = glide(ui.ctx(), ui.id().with((id, "pilihan")), [x - at.x, w], 0.2);
            let spot = Rect::from_min_size(pos2(at.x + left, at.y), vec2(wide, h)).shrink(3.0);
            p.set(pill, egui::epaint::RectShape::new(spot, 7.0, PANEL, Stroke::new(1.0_f32, LINE), egui::StrokeKind::Inside));
        }
        let ink = if on { color } else if resp.hovered() { INK } else { MUTED };
        center(p, r.center(), label, text(13.0), ink);
        focus_ring(ui, &resp, r.shrink(3.0));
        x += w;
    }
    total
}

/// Baris yang bisa dipilih. Mengembalikan tanggapan; latar sudah digambar.
pub fn row(ui: &Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug, on: bool, color: Color32, name: &str) -> Response {
    let resp = ui.interact(r, ui.id().with(("baris", Id::new(id))), Sense::click());
    let label = name.to_owned();
    resp.widget_info(move || WidgetInfo::selected(WidgetType::SelectableLabel, true, on, &label));
    let p = ui.painter();
    let (h, t) = (flow(ui, resp.id.with("sorot"), resp.hovered() && !on), flow(ui, resp.id, on));
    if h > 0.0 {
        p.rect_filled(r.shrink2(vec2(6.0, 1.0)), 8, SIDE.gamma_multiply(h));
    }
    if t > 0.0 {
        p.rect_filled(r.shrink2(vec2(6.0, 1.0)), 8, color.gamma_multiply(0.08 * t));
    }
    if show_focus(ui, &resp) {
        p.rect_stroke(r.shrink2(vec2(6.0, 1.0)), 8, Stroke::new(1.5_f32, INK), egui::StrokeKind::Inside);
    }
    resp
}

// ---------------------------------------------------------------- peta ukuran

/// Susun nilai (sudah terurut menurun) menjadi kotak-kotak yang luasnya sebanding dan sedekat mungkin dengan persegi.
pub fn treemap(values: &[u64], mut area: Rect) -> Vec<Rect> {
    let total: f64 = values.iter().map(|&v| v as f64).sum();
    let mut out = Vec::with_capacity(values.len());
    if total <= 0.0 || area.width() < 1.0 || area.height() < 1.0 {
        return out;
    }
    let scale = (area.width() * area.height()) as f64 / total;
    let mut i = 0;
    while i < values.len() {
        let side = area.width().min(area.height()) as f64;
        if side < 1.0 {
            break;
        }
        // Tambahkan kotak ke jalur ini selama bentuk terburuknya masih membaik.
        let (mut sum, mut worst, mut end) = (0.0, f64::MAX, i);
        while end < values.len() {
            let v = values[end] as f64 * scale;
            let s = sum + v;
            let thick = s / side;
            let first = values[i] as f64 * scale / thick;
            let last = v / thick;
            let w = (first / thick).max(thick / first).max(last / thick).max(thick / last);
            if w > worst {
                break;
            }
            (sum, worst) = (s, w);
            end += 1;
        }
        let thick = (sum / side) as f32;
        let wide = area.width() >= area.height();
        let strip = if wide { cut_left(&mut area, thick) } else { cut_top(&mut area, thick) };
        let mut at = if wide { strip.top() } else { strip.left() };
        for v in &values[i..end] {
            let len = (*v as f64 * scale) as f32 / thick;
            out.push(if wide {
                Rect::from_min_size(pos2(strip.left(), at), vec2(thick, len))
            } else {
                Rect::from_min_size(pos2(at, strip.top()), vec2(len, thick))
            });
            at += len;
        }
        i = end;
    }
    out
}

#[test]
fn luas_peta_sebanding() {
    let area = Rect::from_min_size(pos2(10.0, 20.0), vec2(600.0, 400.0));
    let values = [500, 300, 120, 60, 15, 5];
    let boxes = treemap(&values, area);
    assert_eq!(boxes.len(), values.len());
    for (b, v) in boxes.iter().zip(values) {
        assert!((b.area() - 240.0 * v as f32).abs() < 30.0, "{b:?}");
        assert!(area.expand(0.5).contains_rect(*b));
    }
}
