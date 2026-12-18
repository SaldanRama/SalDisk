//! Gerak tampilan. Semua animasi singkat, hanya berjalan saat ada yang berubah, dan tidak menunda klik.
//! Bila "Efek animasi" dimatikan di Windows, `animation_time` bernilai nol dan semuanya langsung di posisi akhir.

use eframe::egui::{vec2, Color32, Context, Id, Painter, Pos2, Rect, Shape, Stroke, Ui};
use std::time::{Duration, Instant};

/// Cepat di awal, melambat di akhir.
pub fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

pub fn enabled(ctx: &Context) -> bool {
    ctx.style().animation_time > 0.0
}

/// Berapa bagian perpindahan yang sudah lewat, sejak `at` selama `secs`.
pub fn since(ctx: &Context, at: Instant, secs: f32) -> f32 {
    let t = at.elapsed().as_secs_f32() / secs;
    if t >= 1.0 || !enabled(ctx) {
        return 1.0;
    }
    ctx.request_repaint();
    ease(t)
}

/// 0 sampai 1 mengikuti keadaan nyala atau mati.
pub fn flow(ui: &Ui, id: Id, on: bool) -> f32 {
    ui.ctx().animate_bool_responsive(id, on)
}

/// Nilai yang bergerak halus ke tujuan barunya. Saat pertama kali tampil, langsung di tujuan.
pub fn glide<const N: usize>(ctx: &Context, id: Id, to: [f32; N], secs: f32) -> [f32; N] {
    if !enabled(ctx) {
        return to;
    }
    let id = id.with("gerak");
    let now = ctx.input(|i| i.time);
    let old: Option<([f32; N], [f32; N], f64)> = ctx.data(|d| d.get_temp(id));
    let (mut from, mut goal, mut at) = old.unwrap_or((to, to, f64::MIN));
    let mix = |from: [f32; N], goal: [f32; N], at: f64| -> [f32; N] {
        let t = ease(((now - at) / secs as f64) as f32);
        std::array::from_fn(|i| if t >= 1.0 { goal[i] } else { from[i] + (goal[i] - from[i]) * t })
    };
    if goal != to {
        from = mix(from, goal, at);
        (goal, at) = (to, now);
    }
    if old != Some((from, goal, at)) {
        ctx.data_mut(|d| d.insert_temp(id, (from, goal, at)));
    }
    if now - at < secs as f64 {
        ctx.request_repaint();
    }
    mix(from, goal, at)
}

pub fn glide_color(ctx: &Context, id: Id, to: Color32, secs: f32) -> Color32 {
    let [r, g, b] = glide(ctx, id, [to.r() as f32, to.g() as f32, to.b() as f32], secs);
    Color32::from_rgb(r as u8, g as u8, b as u8)
}

/// Kemunculan isi halaman: baris masuk berurutan dan batang tumbuh dari nol.
#[derive(Clone, Copy)]
pub struct Reveal(f32);

impl Reveal {
    const LAST: f32 = 0.75;

    pub fn new(ctx: &Context, at: Instant) -> Reveal {
        let age = at.elapsed().as_secs_f32();
        if age >= Self::LAST || !enabled(ctx) {
            return Reveal(f32::INFINITY);
        }
        ctx.request_repaint();
        Reveal(age)
    }

    /// Untuk batang, cincin, dan angka.
    pub fn grow(self) -> f32 {
        ease(self.0 / Self::LAST)
    }

    /// Untuk unsur ke-`i`. Setelah beberapa unsur pertama, sisanya masuk bersamaan supaya tidak perlu ditunggu.
    pub fn part(self, i: usize) -> f32 {
        ease((self.0 - i.min(10) as f32 * 0.03) / 0.26)
    }

    /// Siapkan tempat untuk unsur ke-`i`: sedikit di bawah dan masih samar, lalu naik ke posisinya.
    /// `base` adalah kepekatan halaman; kembalikan dengan `ui.set_opacity(base)` setelah unsur terakhir.
    pub fn place(self, ui: &mut Ui, base: f32, i: usize, r: Rect) -> Rect {
        let t = self.part(i);
        ui.set_opacity(base * t);
        r.translate(vec2(0.0, snap(ui.ctx(), (1.0 - t) * 10.0)))
    }
}

/// Bulatkan jarak ke titik layar, supaya huruf tidak bergetar saat bergeser.
pub fn snap(ctx: &Context, v: f32) -> f32 {
    let scale = ctx.pixels_per_point();
    (v * scale).round() / scale
}

/// Tanda centang yang digambar dari kiri ke kanan. `t` adalah bagian yang sudah tergambar.
pub fn tick(p: &Painter, c: Pos2, size: f32, width: f32, t: f32, color: Color32) {
    if t <= 0.0 {
        return;
    }
    const BEND: f32 = 0.36;
    let [a, b, d] = [vec2(-0.42, 0.02), vec2(-0.12, 0.32), vec2(0.44, -0.30)].map(|v| c + v * size);
    let mut line = vec![a, a + (b - a) * (t / BEND).min(1.0)];
    if t > BEND {
        line.push(b + (d - b) * ((t - BEND) / (1.0 - BEND)));
    }
    p.add(Shape::line(line, Stroke::new(width, color)));
}

/// Putaran penanda menunggu. Cukup 30 gambar per detik.
pub fn turn(ctx: &Context, speed: f32) -> f32 {
    ctx.request_repaint_after(Duration::from_millis(33));
    (ctx.input(|i| i.time) * speed as f64).fract() as f32
}
