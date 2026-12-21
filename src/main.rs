#![cfg_attr(not(test), windows_subsystem = "windows")]

#[macro_use]
mod lang;
mod clean;
mod fmt;
mod growth;
mod health;
mod monitor;
mod programs;
mod relocate;
mod rules;
mod scan;
mod schedule;
mod settings;
mod startup;
mod sys;
#[cfg(test)]
mod tests;
mod ui;
mod update;
mod win;

use eframe::egui::{IconData, ViewportBuilder};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Ikon jendela 64x64, RGBA mentah.
static ICON: &[u8] = include_bytes!("../assets/icon64.rgba");

fn main() {
    if std::env::args().any(|a| a == schedule::ARG) {
        return schedule::run();
    }
    lang::set(if win::speaks_indonesian() { lang::Lang::Id } else { lang::Lang::En });
    let Some(mut app) = ui::App::real() else {
        win::message_box(t!("Windows tidak memberi tahu lokasi folder pengguna, sehingga pemindaian tidak bisa dilakukan dengan aman.", "Windows did not report where your user folders are, so a safe scan is not possible."));
        return;
    };
    std::thread::spawn(schedule::follow);
    let view = ViewportBuilder::default()
        .with_title("SalDisk")
        .with_inner_size([1320.0, 780.0])
        .with_min_inner_size([1140.0, 700.0])
        .with_icon(IconData { rgba: ICON.to_vec(), width: 64, height: 64 });
    let options = eframe::NativeOptions { viewport: view, centered: true, ..Default::default() };
    let run = eframe::run_native(
        "SalDisk",
        options,
        Box::new(|cc| {
            if std::env::args().any(|a| a == ui::OPEN_PROGRAMS) {
                app.visit(ui::Page::Programs, &cc.egui_ctx);
            }
            if std::env::args().any(|a| a == ui::OPEN_STARTUP) {
                app.visit(ui::Page::Startup, &cc.egui_ctx);
            }
            if std::env::args().any(|a| a == update::DONE) {
                app.updated();
            }
            if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) {
                app.window = h.hwnd.get();
            }
            if !app.setup(&cc.egui_ctx) {
                return Err(t!("huruf Windows tidak ditemukan", "Windows fonts were not found").into());
            }
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = run {
        win::message_box(&f!("Tampilan tidak bisa dibuka. Coba perbarui driver kartu grafis Anda.\n\nRincian: {e}", "The window could not be opened. Try updating your graphics driver.\n\nDetails: {e}"));
    }
}
