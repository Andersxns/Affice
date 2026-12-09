//! Affice: a desktop office suite for documents, spreadsheets and presentations.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod backstage;
mod charts;
mod doc;
mod icons;
mod images;
mod pdf;
mod ribbon;
mod settings;
mod sheet;
mod slides;
mod spell;
mod templates;
mod theme;
mod widgets;

use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).filter(|p| p.exists()).collect();
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Affice")
        .with_inner_size([1200.0, 800.0])
        .with_min_inner_size([640.0, 420.0])
        .with_app_id("affice");
    if let Ok(img) = image::load_from_memory(include_bytes!("../../../build/icons/256x256.png")) {
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        viewport = viewport.with_icon(eframe::egui::IconData { rgba: rgba.into_raw(), width, height });
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Affice", options, Box::new(move |cc| Ok(Box::new(app::AfficeApp::new(cc, files)))))
}
