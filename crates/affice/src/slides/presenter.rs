//! Presenter View: the current slide, the next slide, speaker notes and a timer on one screen.

use super::render::{self, Fx, Mode, Rc};
use super::SlidesTab;
use crate::images::ImageCache;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, RichText, Ui};

pub const PV_BG: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x1e);
const INK: Color32 = Color32::from_gray(0xe6);
const MUTED: Color32 = Color32::from_gray(0x9a);

/// A button press in Presenter View, carried to the next frame's input handling.
#[derive(Clone, Copy)]
pub enum PvAction {
    Next,
    Prev,
    Black,
    End,
    PauseTimer,
    ResetTimer,
    Swap,
}

fn act(ui: &Ui, a: PvAction) {
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("pv-action"), a));
    ui.ctx().request_repaint();
}

fn pv_button(ui: &mut Ui, label: &str, tip: &str) -> egui::Response {
    let b = egui::Button::new(RichText::new(label).color(INK).size(14.0))
        .fill(Color32::from_gray(0x33))
        .stroke(egui::Stroke::new(1.0_f32, Color32::from_gray(0x4a)))
        .min_size(vec2(34.0, 30.0));
    ui.add(b).on_hover_text(tip)
}

fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

impl SlidesTab {
    /// Draws everything but the current slide and returns the rectangle the current slide goes in.
    pub(super) fn presenter_chrome(&self, ui: &mut Ui, images: &mut ImageCache, cur: usize, next: Option<usize>, elapsed: f64, paused: bool) -> Rect {
        let full = ui.max_rect().shrink(20.0);
        let n = self.pres.slides.len();
        let aspect = self.pres.height / self.pres.width;
        let p = ui.painter().clone();

        // top bar: timer and counter
        let bar = Rect::from_min_size(full.min, vec2(full.width(), 40.0));
        let mut bar_ui = ui.new_child(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::left_to_right(egui::Align::Center)));
        bar_ui.label(RichText::new(clock(elapsed)).color(if paused { MUTED } else { INK }).size(24.0).monospace());
        bar_ui.add_space(8.0);
        if pv_button(&mut bar_ui, if paused { "▶" } else { "⏸" }, if paused { "Resume the timer" } else { "Pause the timer" }).clicked() {
            act(&bar_ui, PvAction::PauseTimer);
        }
        if pv_button(&mut bar_ui, "⟲", "Restart the timer").clicked() {
            act(&bar_ui, PvAction::ResetTimer);
        }
        bar_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if pv_button(ui, "End Slide Show", "Stop presenting (Esc)").clicked() {
                act(ui, PvAction::End);
            }
            if pv_button(ui, "Hide Presenter View", "Show only the slide").clicked() {
                act(ui, PvAction::Swap);
            }
        });

        // columns
        let body = Rect::from_min_max(pos2(full.left(), bar.bottom() + 14.0), full.max);
        let left_w = (body.width() * 0.62).floor();
        let left = Rect::from_min_size(body.min, vec2(left_w, body.height()));
        let right = Rect::from_min_max(pos2(left.right() + 24.0, body.top()), body.max);

        // current slide, with the controls under it
        let controls_h = 46.0;
        let room = vec2(left.width(), left.height() - controls_h - 8.0);
        let w = room.x.min(room.y / aspect);
        let cur_rect = Rect::from_min_size(pos2(left.center().x - w / 2.0, left.top()), vec2(w, w * aspect));
        let controls = Rect::from_min_size(pos2(left.left(), cur_rect.bottom() + 10.0), vec2(left.width(), controls_h));
        let mut c_ui = ui.new_child(egui::UiBuilder::new().max_rect(controls).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let shown = if cur < n { format!("Slide {} of {}", cur + 1, n) } else { "End of show".to_string() };
        let label_w = 120.0;
        let buttons_w = 34.0 * 2.0 + 8.0 * 3.0 + label_w + 130.0;
        c_ui.add_space(((controls.width() - buttons_w) / 2.0).max(0.0));
        if pv_button(&mut c_ui, "◀", "Previous").clicked() {
            act(&c_ui, PvAction::Prev);
        }
        c_ui.add_sized(vec2(label_w, 30.0), egui::Label::new(RichText::new(shown).color(INK).size(14.0)));
        if pv_button(&mut c_ui, "▶", "Next").clicked() {
            act(&c_ui, PvAction::Next);
        }
        c_ui.add_space(16.0);
        if pv_button(&mut c_ui, "Black screen", "Black or unblack the slide (B)").clicked() {
            act(&c_ui, PvAction::Black);
        }

        // next slide
        p.text(right.left_top(), Align2::LEFT_TOP, "Next", FontId::proportional(14.0), MUTED);
        let nw = right.width().min((right.height() * 0.45) / aspect);
        let next_rect = Rect::from_min_size(pos2(right.left(), right.top() + 22.0), vec2(nw, nw * aspect));
        match next {
            Some(i) => {
                let mut rc = Rc { pres: &self.pres, images, ctx: ui.ctx(), mode: Mode::Thumb };
                render::paint_slide(&p.with_clip_rect(next_rect), &mut rc, &self.pres.slides[i], i + 1, next_rect, &|_| Some(Fx::default()));
                if i == cur {
                    p.text(next_rect.left_bottom() + vec2(0.0, 6.0), Align2::LEFT_TOP, "Next animation on this slide", FontId::proportional(12.0), MUTED);
                }
            }
            None => {
                p.rect_filled(next_rect, 0.0, Color32::from_gray(0x2a));
                p.text(next_rect.center(), Align2::CENTER_CENTER, "End of slide show", FontId::proportional(14.0), MUTED);
            }
        }
        p.rect_stroke(next_rect, 0.0, egui::Stroke::new(1.0_f32, Color32::from_gray(0x4a)), egui::StrokeKind::Outside);

        // notes
        let size_id = egui::Id::new("pv-notes-size");
        let mut size: f32 = ui.ctx().data(|d| d.get_temp(size_id)).unwrap_or(18.0);
        let notes_top = next_rect.bottom() + 30.0;
        let head = Rect::from_min_size(pos2(right.left(), notes_top), vec2(right.width(), 28.0));
        let mut h_ui = ui.new_child(egui::UiBuilder::new().max_rect(head).layout(egui::Layout::left_to_right(egui::Align::Center)));
        h_ui.label(RichText::new("Notes").color(MUTED).size(14.0));
        h_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if pv_button(ui, "A−", "Smaller notes").clicked() {
                size = (size - 2.0).max(10.0);
            }
            if pv_button(ui, "A+", "Larger notes").clicked() {
                size = (size + 2.0).min(48.0);
            }
        });
        ui.ctx().data_mut(|d| d.insert_temp(size_id, size));
        let notes_rect = Rect::from_min_max(pos2(right.left(), head.bottom() + 6.0), right.max);
        let mut n_ui = ui.new_child(egui::UiBuilder::new().max_rect(notes_rect));
        let notes = self.pres.slides.get(cur).map(|s| s.notes.trim()).unwrap_or("");
        egui::ScrollArea::vertical().id_salt(("pv-notes", cur)).auto_shrink([false, false]).show(&mut n_ui, |ui| {
            if notes.is_empty() {
                ui.label(RichText::new("No notes on this slide.").color(MUTED).size(size).italics());
            } else {
                ui.add(egui::Label::new(RichText::new(notes).color(INK).size(size)).wrap());
            }
        });
        cur_rect
    }
}
