//! Warna, huruf, dan ikon. Huruf dan ikon diambil dari Windows saat aplikasi dibuka, jadi tidak menambah ukuran .exe.

use crate::rules::{Kind, Level, Rule};
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId};
use crate::win;
use std::sync::Arc;

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const BG: Color32 = Color32::WHITE;
pub const SIDE: Color32 = rgb(0xF6F7F9);
pub const PANEL: Color32 = Color32::WHITE;
/// Isian lembut untuk tombol biasa, baris yang disorot, dan ikon netral.
pub const SOFT: Color32 = rgb(0xEEF1F4);
pub const LINE: Color32 = rgb(0xE3E7EC);
pub const TRACK: Color32 = rgb(0xE9EDF1);
pub const INK: Color32 = rgb(0x1B2530);
pub const MUTED: Color32 = rgb(0x5C6976);
pub const FAINT: Color32 = rgb(0xA9B3BE);
/// Teks dan centang di atas bidang berwarna.
pub const ON_COLOR: Color32 = Color32::WHITE;

/// Di luar peta folder, warna hanya dipakai untuk status. Navigasi dan tindakan umum memakai warna tinta.
pub const ACCENT: Color32 = INK;
pub const MINT: Color32 = rgb(0x0B8457);
pub const AMBER: Color32 = rgb(0xB35C00);
pub const BLUE: Color32 = rgb(0x2F62CC);
pub const STEEL: Color32 = rgb(0x66727F);
/// Hanya untuk tindakan yang tidak bisa dibatalkan.
pub const CORAL: Color32 = rgb(0xC93A30);
const PINK: Color32 = rgb(0xB4347C);
const TEAL: Color32 = rgb(0x0C7C86);
const SAND: Color32 = rgb(0x8A6A10);
const SKY: Color32 = rgb(0x1878AA);

pub fn level_color(l: Level) -> Color32 {
    match l {
        Level::Safe => MINT,
        Level::Unused => AMBER,
        Level::Review => BLUE,
        Level::Protected => STEEL,
    }
}

pub fn level_name(l: Level) -> &'static str {
    match l {
        Level::Safe => "Aman dihapus",
        Level::Unused => "Mungkin tak terpakai",
        Level::Review => "Periksa dulu",
        Level::Protected => "Dilindungi",
    }
}

pub fn level_icon(l: Level) -> char {
    match l {
        Level::Safe => icon::BROOM,
        Level::Unused => icon::CLOCK,
        Level::Review => icon::SEARCH_FILE,
        Level::Protected => icon::LOCK,
    }
}

/// Kode dari Segoe Fluent Icons, sama dengan Segoe MDL2 Assets di Windows 10.
pub mod icon {
    pub const HOME: char = '\u{E80F}';
    pub const BROOM: char = '\u{EA99}';
    pub const CLOCK: char = '\u{E823}';
    pub const SEARCH_FILE: char = '\u{E8A5}';
    pub const LOCK: char = '\u{E72E}';
    pub const MAP: char = '\u{ECA5}';
    pub const HISTORY: char = '\u{E81C}';
    pub const SCAN: char = '\u{E9D9}';
    pub const REFRESH: char = '\u{E72C}';
    pub const ADMIN: char = '\u{E7EF}';
    pub const SEARCH: char = '\u{E721}';
    pub const CHECK: char = '\u{E73E}';
    pub const CLOSE: char = '\u{E711}';
    pub const DELETE: char = '\u{E74D}';
    pub const WARNING: char = '\u{E7BA}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const OPEN: char = '\u{E838}';
    pub const UP: char = '\u{E74A}';
    pub const RIGHT: char = '\u{E76C}';
    pub const SORT_UP: char = '\u{E70E}';
    pub const SORT_DOWN: char = '\u{E70D}';
    pub const DRIVE: char = '\u{EDA2}';
    pub const SETTINGS: char = '\u{E713}';
    pub const GLOBE: char = '\u{E774}';
    pub const APPS: char = '\u{E71D}';
    pub const CODE: char = '\u{E943}';
    pub const GAME: char = '\u{E7FC}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const BUG: char = '\u{EBE8}';
    pub const SYNC: char = '\u{E895}';
    pub const FILE: char = '\u{E7C3}';
    pub const VIDEO: char = '\u{E714}';
    pub const AUDIO: char = '\u{E8D6}';
    pub const PHOTO: char = '\u{E91B}';
    pub const ARCHIVE: char = '\u{F012}';
    pub const PACKAGE: char = '\u{E7B8}';
    pub const DISC: char = '\u{E958}';
    pub const SAVE: char = '\u{E74E}';
    pub const DATABASE: char = '\u{E8F1}';
    pub const BRUSH: char = '\u{E790}';
    pub const MAIL: char = '\u{E715}';
    pub const CHIP: char = '\u{E950}';
    pub const POWER: char = '\u{E7E8}';
    pub const HEART: char = '\u{E95E}';
    pub const CALENDAR: char = '\u{E787}';
    pub const INFO: char = '\u{E946}';
    pub const BATTERY: char = '\u{E83F}';
    pub const HEAT: char = '\u{E9CA}';
    pub const BROKEN: char = '\u{E8CD}';
}

pub fn rule_icon(r: Option<Rule>) -> char {
    match r {
        Some(Rule::Temp | Rule::WindowsTemp) => icon::CLOCK,
        Some(Rule::Browser | Rule::WebCache) => icon::GLOBE,
        Some(Rule::AppCache) => icon::APPS,
        Some(Rule::Dev) => icon::CODE,
        Some(Rule::Shader) => icon::GAME,
        Some(Rule::Updater) => icon::DOWNLOAD,
        Some(Rule::Crash) => icon::BUG,
        Some(Rule::WindowsUpdate) => icon::SYNC,
        None => icon::DELETE,
    }
}

pub fn kind_look(k: Kind) -> (char, Color32) {
    match k {
        Kind::Video => (icon::VIDEO, PINK),
        Kind::Audio => (icon::AUDIO, PINK),
        Kind::Image => (icon::PHOTO, TEAL),
        Kind::Archive => (icon::ARCHIVE, SAND),
        Kind::Installer => (icon::PACKAGE, SKY),
        Kind::DiskImage => (icon::DISC, SKY),
        Kind::VirtualDisk => (icon::DRIVE, STEEL),
        Kind::Backup => (icon::SAVE, SAND),
        Kind::Database => (icon::DATABASE, STEEL),
        Kind::Project => (icon::BRUSH, BLUE),
        Kind::Document => (icon::SEARCH_FILE, TEAL),
        Kind::Email => (icon::MAIL, TEAL),
        Kind::AiModel => (icon::CHIP, BLUE),
        Kind::Broken => (icon::BROKEN, CORAL),
        Kind::Log => (icon::FILE, STEEL),
        Kind::Other => (icon::FILE, STEEL),
    }
}

// ---------------------------------------------------------------- peta folder

/// Jenis isi folder di peta. Warnanya dipilih supaya setiap pasangan tetap bisa dibedakan, termasuk oleh mata buta warna,
/// dan teks di atasnya berkontras minimal 4,5 : 1.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Area {
    Yours,
    Media,
    Program,
    Data,
    Safe,
    Windows,
    Rest,
}

impl Area {
    pub const ALL: [Area; 7] = [Area::Yours, Area::Media, Area::Program, Area::Data, Area::Safe, Area::Windows, Area::Rest];

    pub fn color(self) -> Color32 {
        match self {
            Area::Yours => rgb(0x3B9DF0),
            Area::Media => rgb(0xE564A8),
            Area::Program => rgb(0x8B50D6),
            Area::Data => rgb(0xF2960F),
            Area::Safe => rgb(0x2FCA78),
            Area::Windows => rgb(0x566474),
            Area::Rest => rgb(0xBCC5CE),
        }
    }

    /// Warna teks dan ikon di atas bidang berwarna penuh.
    pub fn ink(self) -> Color32 {
        if matches!(self, Area::Program | Area::Windows) { ON_COLOR } else { INK }
    }

    pub fn name(self) -> &'static str {
        match self {
            Area::Yours => "Folder Anda",
            Area::Media => "Video, foto, musik",
            Area::Program => "Program",
            Area::Data => "Data aplikasi",
            Area::Safe => "Aman dihapus",
            Area::Windows => "Windows",
            Area::Rest => "Lainnya",
        }
    }
}

// ---------------------------------------------------------------- huruf

fn family(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}

pub fn text(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, family("bold"))
}
/// Huruf untuk judul dan angka.
pub fn display(size: f32) -> FontId {
    bold(size)
}
pub fn icons(size: f32) -> FontId {
    FontId::new(size, family("icons"))
}

fn load(files: &[&str]) -> Option<FontData> {
    let windows = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    files.iter().find_map(|f| win::map_file(&format!(r"{windows}\Fonts\{f}"))).map(FontData::from_static)
}

/// `extra`: huruf tambahan untuk nama file berbahasa Asia Timur, hanya dimuat bila memang ada.
pub fn install_fonts(ctx: &egui::Context, han: bool, hangul: bool) -> bool {
    let mut defs = FontDefinitions::empty();
    let wanted: [(&str, &[&str]); 4] = [
        ("body", &["segoeui.ttf", "tahoma.ttf", "arial.ttf"]),
        ("semibold", &["seguisb.ttf", "segoeuib.ttf", "tahomabd.ttf", "arialbd.ttf"]),
        ("symbols", &["SegoeIcons.ttf", "segmdl2.ttf"]),
        ("more", &["seguisym.ttf"]),
    ];
    let mut fallback: Vec<String> = vec!["more".into()];
    for (name, files) in wanted {
        if let Some(data) = load(files) {
            defs.font_data.insert(name.into(), Arc::new(data));
        }
    }
    let asian: [(&str, bool, &[&str]); 2] = [("han", han, &["msyh.ttc", "YuGothR.ttc", "msgothic.ttc"]), ("hangul", hangul, &["malgun.ttf"])];
    for (name, on, files) in asian {
        if let Some(data) = on.then(|| load(files)).flatten() {
            defs.font_data.insert(name.into(), Arc::new(data));
            fallback.push(name.into());
        }
    }
    if !defs.font_data.contains_key("body") {
        return false;
    }
    let have = |names: Vec<String>| -> Vec<String> { names.into_iter().filter(|n| defs.font_data.contains_key(n)).collect() };
    let list = |first: &[&str]| have(first.iter().map(|s| s.to_string()).chain(fallback.clone()).collect());
    let families = [
        (FontFamily::Proportional, list(&["body"])),
        (FontFamily::Monospace, list(&["body"])),
        (family("bold"), list(&["semibold", "body"])),
        (family("icons"), list(&["symbols", "body"])),
    ];
    defs.families.extend(families);
    ctx.set_fonts(defs);
    true
}

pub fn install_style(ctx: &egui::Context, animate: bool) {
    ctx.set_theme(egui::Theme::Light);
    // Judul jendela tetap terang walaupun Windows memakai mode gelap.
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Light));
    ctx.style_mut_of(egui::Theme::Light, |s| {
        let v = &mut s.visuals;
        v.override_text_color = Some(INK);
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.extreme_bg_color = BG;
        v.selection.bg_fill = BLUE.gamma_multiply(0.22);
        v.selection.stroke = egui::Stroke::new(1.0_f32, INK);
        v.text_cursor.stroke = egui::Stroke::new(1.5_f32, INK);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            w.corner_radius = egui::CornerRadius::same(4);
            w.expansion = 0.0;
        }
        // Batang gulir
        v.widgets.inactive.bg_fill = TRACK;
        v.widgets.hovered.bg_fill = LINE;
        v.widgets.active.bg_fill = LINE;
        v.widgets.inactive.fg_stroke.color = rgb(0xCBD2D9);
        v.widgets.hovered.fg_stroke.color = FAINT;
        v.widgets.active.fg_stroke.color = MUTED;
        s.spacing.scroll = egui::style::ScrollStyle::solid();
        s.spacing.scroll.bar_width = 8.0;
        s.spacing.scroll.bar_inner_margin = 4.0;
        s.spacing.item_spacing = egui::vec2(0.0, 0.0);
        s.interaction.selectable_labels = false;
        s.animation_time = if animate { 0.14 } else { 0.0 };
        s.text_styles.insert(egui::TextStyle::Body, text(14.0));
        s.text_styles.insert(egui::TextStyle::Button, text(14.0));
        s.text_styles.insert(egui::TextStyle::Small, text(12.0));
    });
}
