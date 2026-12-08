use crate::images::ImageCache;
use affice_slides::model::Presentation;
use eframe::egui::{self, Ui};
use std::path::PathBuf;
pub struct SlidesTab { pub pres: Presentation, pub path: Option<PathBuf>, pub dirty: bool }
impl SlidesTab {
    pub fn new(pres: Presentation, path: Option<PathBuf>) -> Self { SlidesTab { pres, path, dirty: false } }
    pub fn title(&self) -> String { "Slides".into() }
    pub fn showing(&self) -> bool { false }
    pub fn show_ui(&mut self, _ctx: &egui::Context, _i: &mut ImageCache) {}
    pub fn toolbar(&mut self, _ui: &mut Ui) {}
    pub fn menu_edit(&mut self, _ui: &mut Ui) {}
    pub fn menu_view(&mut self, _ui: &mut Ui) {}
    pub fn menu_insert(&mut self, _ui: &mut Ui) {}
    pub fn menu_format(&mut self, _ui: &mut Ui) {}
    pub fn menu_tools(&mut self, _ui: &mut Ui) {}
    pub fn side_panels(&mut self, _ctx: &egui::Context, _i: &mut ImageCache) {}
    pub fn central(&mut self, _ui: &mut Ui, _i: &mut ImageCache) {}
    pub fn status(&self, _ui: &mut Ui) {}
    pub fn dialogs(&mut self, _ctx: &egui::Context) {}
}
