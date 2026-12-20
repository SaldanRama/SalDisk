//! Animasi besar: file yang tersedot ke dalam cincin, file yang terbang antar drive, dan layar pembuka.
//! Geraknya dihitung langsung dari waktu, jadi tidak ada keadaan yang perlu disimpan antar gambar.

use super::motion::*;
use super::theme::*;
use super::widgets::*;
use super::*;
use crate::rules::Kind;
use eframe::egui::{emath::TSTransform, epaint::Mesh, Painter, Pos2, Shape, Vec2};
use std::f32::consts::TAU;

type Look = (char, Color32);

/// Angka acak 0 sampai 1 yang selalu sama untuk masukan yang sama.
fn chance(i: u32, k: u32, salt: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B1) ^ k.wrapping_mul(0x85EB_CA77) ^ salt.wrapping_mul(0xC2B2_AE3D);
    for m in [0x2C1B_3C6D, 0x297A_2D39] {
        x = (x ^ (x >> 15)).wrapping_mul(m);
    }
    ((x ^ (x >> 15)) >> 8) as f32 / (1 << 24) as f32
}

/// Rupa file yang ditampilkan: jenis yang benar-benar sudah ditemukan, atau campuran umum bila belum ada.
pub fn looks(found: u32) -> Vec<Look> {
    let mut v: Vec<Look> = Kind::ALL.iter().filter(|k| found & k.bit() != 0).map(|k| kind_look(*k)).collect();
    v.push((icon::FOLDER, pal().amber));
    if v.len() < 4 {
        v.extend([Kind::Document, Kind::Image, Kind::Audio, Kind::Archive, Kind::Log].map(kind_look));
    }
    v
}

/// Kartu kecil berisi ikon file. Ukurannya diubah lewat skala, jadi setiap ikon cukup dibuat sekali di memori.
fn tile(p: &Painter, at: Pos2, size: f32, look: Look, alpha: f32) {
    if alpha <= 0.01 || size < 2.0 {
        return;
    }
    let (c, color) = look;
    let r = Rect::from_center_size(at, Vec2::splat(size));
    let back = pal().panel.lerp_to_gamma(color, 1.6 * pal().tint);
    rounded(p, r, size * 0.28, back.gamma_multiply(alpha), Stroke::new(1.0_f32, color.gamma_multiply(0.35 * alpha)));
    const DRAWN: f32 = 20.0;
    let g = p.layout_no_wrap(c.to_string(), icons(DRAWN), color.gamma_multiply(alpha));
    let scale = size * 0.5 / DRAWN;
    let corner = at - g.size() * scale / 2.0;
    let mut s: Shape = egui::epaint::TextShape::new(Pos2::ZERO, g, color).into();
    s.transform(TSTransform::new(corner.to_vec2(), scale));
    p.add(s);
}

/// Cahaya lembut berbentuk lingkaran.
fn glow(p: &Painter, c: Pos2, radius: f32, color: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(c, color);
    const N: u32 = 56;
    for i in 0..N {
        m.colored_vertex(c + Vec2::angled(i as f32 / N as f32 * TAU) * radius, Color32::TRANSPARENT);
        m.add_triangle(0, 1 + i, 1 + (i + 1) % N);
    }
    p.add(m);
}

pub struct Swarm<'a> {
    pub center: Pos2,
    /// Jari-jari cincin yang menyerap, dan jarak file mulai terlihat.
    pub inner: f32,
    pub outer: f32,
    /// Detik sejak animasi dimulai.
    pub time: f32,
    pub looks: &'a [Look],
    pub count: u32,
    pub color: Color32,
    pub alpha: f32,
    /// Tempat tulisan. File memudar di dekatnya supaya tulisannya tetap terbaca.
    pub quiet: Rect,
}

impl Swarm<'_> {
    /// Semakin jauh dari cincin, lintasannya semakin lebar dan pipih mengikuti bentuk jendela.
    fn at(&self, angle: f32, radius: f32) -> Pos2 {
        let far = ((radius - self.inner) / (self.outer - self.inner)).clamp(0.0, 1.0);
        let d = Vec2::angled(angle) * radius;
        self.center + vec2(d.x * (1.0 + 0.55 * far), d.y * (1.0 - 0.42 * far))
    }

    /// File-file berputar masuk: pelan di luar, makin cepat dan makin kecil mendekati cincin.
    pub fn draw(&self, p: &Painter) {
        let a = self.alpha;
        let breath = 1.0 + 0.06 * (self.time * 1.7).sin();
        glow(p, self.center, self.inner * 2.1 * breath, self.color.gamma_multiply(if pal().dark { 0.20 } else { 0.13 } * a));

        // Lengan spiral tipis yang menunjukkan arah tarikan.
        for arm in 0..3 {
            let turn = arm as f32 / 3.0 * TAU + self.time * 0.55;
            let point = |q: f32| self.at(turn + 2.5 * q * q, self.outer + (self.inner + 6.0 - self.outer) * q);
            const N: usize = 30;
            for j in 0..N {
                let (q, next) = (j as f32 / N as f32, (j + 1) as f32 / N as f32);
                let fade = (q * std::f32::consts::PI).sin() * 0.34 * a;
                p.line_segment([point(q), point(next)], Stroke::new(1.0 + q, pal().faint.gamma_multiply(fade)));
            }
        }

        for i in 0..self.count {
            let period = 2.3 + 1.7 * chance(i, 0, 1);
            let life = self.time / period + chance(i, 0, 2);
            let (k, u) = (life.floor() as u32, life.fract());
            let path = |k: u32| (chance(i, k, 3) * TAU, self.outer * (0.80 + 0.28 * chance(i, k, 4)));
            let look = |k: u32| self.looks[(chance(i, k, 5) * self.looks.len() as f32) as usize % self.looks.len()];
            const SWIRL: f32 = 2.7;

            // Riak di cincin, tepat di tempat file sebelumnya terserap.
            if u < 0.24 && k > 0 && self.time > u * period {
                let t = u / 0.24;
                let at = (path(k - 1).0 + SWIRL + TAU / 4.0) / TAU;
                let half = 0.018 + 0.07 * ease(t);
                arc(p, self.center, self.inner + 7.0 * ease(t), 3.0 * (1.0 - t) + 0.5, at - half, at + half, look(k - 1).1.gamma_multiply(0.75 * (1.0 - t) * a));
            }

            let (start, far) = path(k);
            let place = |u: f32| self.at(start + SWIRL * u.powf(2.5), far + (self.inner - far) * u.powf(2.1));
            let here = look(k);
            let near = (self.quiet.distance_to_pos(place(u)) / 46.0).clamp(0.0, 1.0);
            let alpha = a * near * near * (u / 0.16).min(1.0) * ((1.0 - u) / 0.07).min(1.0);
            // Ekor yang memanjang saat file semakin cepat.
            if u > 0.3 {
                const N: usize = 8;
                for j in 0..N {
                    let (from, to) = (u - (j + 1) as f32 * 0.013, u - j as f32 * 0.013);
                    let fade = (1.0 - j as f32 / N as f32) * 0.42 * alpha * ((u - 0.3) / 0.4).min(1.0);
                    p.line_segment([place(from), place(to)], Stroke::new(2.4 * (1.0 - 0.5 * u), here.1.gamma_multiply(fade)));
                }
            }
            let size = (30.0 + 12.0 * chance(i, k, 6)) * (1.0 - 0.70 * u.powf(2.4));
            tile(p, place(u), size, here, alpha);
        }
    }
}

/// File terbang melengkung dari drive kiri ke drive kanan.
pub fn fly(p: &Painter, from: Pos2, to: Pos2, time: f32, looks: &[Look], moving: bool) {
    let rise = -0.34 * (to.x - from.x);
    let at = |u: f32, lane: f32| {
        let x = u * u * (3.0 - 2.0 * u);
        pos2(egui::lerp(from.x..=to.x, x), egui::lerp(from.y..=to.y, x) + rise * (0.75 + 0.35 * lane) * (x * std::f32::consts::PI).sin())
    };
    const N: usize = 44;
    for j in 0..N {
        let (a, b) = (j as f32 / N as f32, (j + 1) as f32 / N as f32);
        if j % 2 == 0 {
            p.line_segment([at(a, 0.5), at(b, 0.5)], Stroke::new(1.5_f32, pal().line));
        }
    }
    let count = 9;
    for i in 0..count {
        let life = if moving { time / 2.6 } else { 0.35 } + i as f32 / count as f32;
        let (k, u) = (life.floor() as u32, life.fract());
        let look = looks[(chance(i, k, 5) * looks.len() as f32) as usize % looks.len()];
        let size = 34.0 * (0.45 + 0.55 * (u * std::f32::consts::PI).sin());
        tile(p, at(u, chance(i, k, 7)), size, look, (u / 0.12).min(1.0) * ((1.0 - u) / 0.12).min(1.0));
    }
}

/// Gambar drive dengan batang isinya, untuk halaman pemindahan.
pub fn drive_mark(p: &Painter, c: Pos2, name: &str, used: f32, color: Color32) {
    let r = Rect::from_center_size(c, vec2(112.0, 92.0));
    rounded(p, r, 16.0, pal().panel, Stroke::new(1.0_f32, pal().line));
    glyph(p, c - vec2(0.0, 18.0), icon::DRIVE, 30.0, color);
    center(p, c + vec2(0.0, 12.0), name, bold(14.0), pal().ink);
    meter(p, Rect::from_center_size(c + vec2(0.0, 31.0), vec2(80.0, 5.0)), used, color);
}

// ---------------------------------------------------------------- layar pembuka

/// Lama layar pembuka, dan kapan ia mulai membuka jalan ke jendela utama.
const SPLASH: f32 = 1.75;
const LEAVE: f32 = 1.30;

impl App {
    /// Layar pembuka masih menutupi jendela utama.
    pub(super) fn opening(&self) -> bool {
        self.splash.is_some()
    }

    pub(super) fn show_splash(&mut self, ctx: &egui::Context) {
        let Some(at) = self.splash else { return };
        let skip = ctx.input(|i| i.pointer.any_pressed() || i.keys_down.iter().next().is_some());
        let t = at.elapsed().as_secs_f32();
        if t >= SPLASH || skip || !enabled(ctx) {
            self.splash = None;
            self.turned = Instant::now();
            self.filled = self.turned;
            ctx.request_repaint();
            return;
        }
        ctx.request_repaint();
        let full = ctx.content_rect();
        let area = egui::Area::new(egui::Id::new("pembuka")).order(egui::Order::Foreground).fixed_pos(full.min);
        area.show(ctx, |ui| {
            ui.allocate_rect(full, egui::Sense::click());
            let p = ui.painter();
            let leave = ease((t - LEAVE) / (SPLASH - LEAVE));
            let stay = 1.0 - leave;
            p.rect_filled(full, 0.0, pal().bg.gamma_multiply(stay));
            let c = full.center() - vec2(0.0, 26.0);
            let enter = ease(t / 0.45);
            let looks = looks(u32::MAX);
            let swarm = Swarm { center: c, inner: 74.0, outer: 330.0, time: 3.0 + t * 1.25, looks: &looks, count: 24, color: pal().mint, alpha: enter * stay, quiet: Rect::from_center_size(c + vec2(0.0, 132.0), vec2(170.0, 48.0)) };
            swarm.draw(p);
            let load = ease(t / LEAVE);
            arc(p, c, 74.0, 5.0, 0.0, 1.0, pal().track.gamma_multiply(enter * stay));
            arc(p, c, 74.0, 5.0, 0.0, load, pal().mint.gamma_multiply(stay));
            let fade = (enter * stay).powi(2);
            center(p, c + vec2(0.0, 118.0), "SalDisk", display(30.0), pal().ink.gamma_multiply(fade));
            center(p, c + vec2(0.0, 150.0), t!("Menyiapkan aplikasi…", "Getting ready…"), text(14.0), pal().muted.gamma_multiply(fade));
            // Lambangnya lalu mengecil ke tempatnya di sudut kiri atas.
            let home = mark_place(full);
            let big = Rect::from_center_size(c, Vec2::splat(86.0 * (0.8 + 0.2 * enter)));
            logo(p, Rect::from_min_max(big.min.lerp(home.min, leave), big.max.lerp(home.max, leave)), ease(t / 0.9));
        });
    }
}

/// Tempat lambang di sudut kiri atas jendela.
pub fn mark_place(full: Rect) -> Rect {
    Rect::from_center_size(full.min + vec2(40.0, 33.0), vec2(32.0, 32.0))
}

#[test]
fn file_selalu_berakhir_di_cincin() {
    let s = Swarm { center: pos2(100.0, 50.0), inner: 60.0, outer: 300.0, time: 0.0, looks: &[], count: 0, color: Color32::WHITE, alpha: 1.0, quiet: Rect::NOTHING };
    for i in 0..40 {
        let a = i as f32 * 0.37;
        assert!((s.at(a, 60.0).distance(s.center) - 60.0).abs() < 0.01);
        assert!((0.0..1.0).contains(&chance(i, i * 7, 3)));
    }
}
