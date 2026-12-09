//! Small building blocks for the toolbars: flat text buttons, toggles, separators and colour pickers.

use crate::theme::{c32, from32, pal};
use eframe::egui::{self, Color32, Response, RichText, Sense, Ui, Vec2};

/// A flat button with a text label that only shows a frame on hover.
pub fn tool(ui: &mut Ui, label: &str, tip: &str) -> Response {
    let r = ui.add(egui::Button::new(label).frame_when_inactive(false).min_size(Vec2::new(0.0, 22.0)));
    if tip.is_empty() {
        r
    } else {
        r.on_hover_text(tip)
    }
}

pub fn tool_enabled(ui: &mut Ui, enabled: bool, label: &str, tip: &str) -> Response {
    let r = ui.add_enabled(enabled, egui::Button::new(label).frame_when_inactive(false).min_size(Vec2::new(0.0, 22.0)));
    if tip.is_empty() {
        r
    } else {
        r.on_hover_text(tip)
    }
}

/// A button that stays highlighted while `on`.
pub fn toggle(ui: &mut Ui, on: bool, label: impl Into<egui::WidgetText>, tip: &str) -> Response {
    let p = pal(ui.ctx());
    let mut b = egui::Button::new(label).min_size(Vec2::new(22.0, 22.0));
    if on {
        b = b.fill(p.accent_soft).stroke(crate::theme::stroke(1.0, p.strong_line));
    } else {
        b = b.frame_when_inactive(false);
    }
    let r = ui.add(b);
    if tip.is_empty() {
        r
    } else {
        r.on_hover_text(tip)
    }
}

/// Bold, italic, underline and strike toggles drawn in their own style.
pub fn style_toggle(ui: &mut Ui, on: bool, which: char, tip: &str) -> Response {
    let t = RichText::new(which.to_string());
    let t = match which {
        'B' => t.strong(),
        'I' => t.italics(),
        'U' => t.underline(),
        'S' => t.strikethrough(),
        _ => t,
    };
    toggle(ui, on, t, tip)
}

pub fn sep(ui: &mut Ui) {
    let p = pal(ui.ctx());
    let (r, _) = ui.allocate_exact_size(Vec2::new(9.0, 20.0), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range().shrink(2.0), crate::theme::stroke(1.0, p.hairline));
}

/// Colours offered in pickers: greys and muted hues, then a stronger row.
pub const SWATCHES: [[u8; 3]; 30] = [
    [0x00, 0x00, 0x00],
    [0x40, 0x40, 0x40],
    [0x6b, 0x6b, 0x6b],
    [0x99, 0x99, 0x99],
    [0xcc, 0xcc, 0xcc],
    [0xff, 0xff, 0xff],
    [0x2f, 0x5d, 0x8a],
    [0x3d, 0x7a, 0x5a],
    [0x9a, 0x6b, 0x1f],
    [0xa3, 0x3b, 0x3b],
    [0x6a, 0x4c, 0x93],
    [0x2b, 0x7a, 0x7a],
    [0x1f, 0x3a, 0x5a],
    [0x24, 0x4f, 0x39],
    [0x6a, 0x46, 0x10],
    [0x6e, 0x22, 0x22],
    [0x44, 0x30, 0x63],
    [0x1b, 0x4f, 0x4f],
    [0xdc, 0xe6, 0xf0],
    [0xdd, 0xec, 0xe2],
    [0xf3, 0xe8, 0xd2],
    [0xf2, 0xdc, 0xdc],
    [0xe6, 0xe0, 0xf0],
    [0xd8, 0xec, 0xec],
    [0xff, 0xf2, 0x9e],
    [0xc6, 0xef, 0xce],
    [0xbd, 0xd7, 0xee],
    [0xff, 0xc7, 0xce],
    [0xff, 0xd9, 0x66],
    [0xff, 0x00, 0x00],
];

/// A colour button showing the current colour; returns Some(new) when the user picks one
/// (Some(None) means "no colour" when `allow_none`).
pub fn color_pick(ui: &mut Ui, id: &str, label: &str, current: Option<affice_core::Color>, allow_none: bool, tip: &str) -> Option<Option<affice_core::Color>> {
    let p = pal(ui.ctx());
    let mut out = None;
    let popup_id = ui.make_persistent_id(("color", id));
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.fonts_mut(|f| f.layout_no_wrap(label.into(), egui::FontId::proportional(13.0), Color32::BLACK).size().x) + 14.0, 22.0),
        Sense::click(),
    );
    if resp.hovered() {
        ui.painter().rect_filled(rect, 2.0, p.hover);
    }
    ui.painter().text(rect.center() - Vec2::new(0.0, 2.0), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(13.0), p.text);
    let bar = egui::Rect::from_min_size(egui::pos2(rect.left() + 4.0, rect.bottom() - 5.0), Vec2::new(rect.width() - 8.0, 3.0));
    match current {
        Some(c) => ui.painter().rect_filled(bar, 0.0, c32(c)),
        None => ui.painter().rect_stroke(bar, 0.0, crate::theme::stroke(1.0, p.hairline), egui::StrokeKind::Inside),
    };
    let resp = resp.on_hover_text(tip);
    egui::Popup::from_toggle_button_response(&resp).id(popup_id).close_behavior(egui::PopupCloseBehavior::CloseOnClick).show(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(3.0);
        if allow_none && ui.button("No colour").clicked() {
            out = Some(None);
        }
        egui::Grid::new(popup_id.with("g")).spacing(Vec2::splat(3.0)).show(ui, |ui| {
            for (i, s) in SWATCHES.iter().enumerate() {
                let c = Color32::from_rgb(s[0], s[1], s[2]);
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                ui.painter().rect_filled(r, 1.0, c);
                ui.painter().rect_stroke(r, 1.0, crate::theme::stroke(1.0, if resp.hovered() { p.text } else { p.hairline }), egui::StrokeKind::Inside);
                if resp.clicked() {
                    out = Some(Some(from32(c)));
                }
                if i % 6 == 5 {
                    ui.end_row();
                }
            }
        });
        let mut c = current.map(c32).unwrap_or(Color32::BLACK);
        ui.horizontal(|ui| {
            ui.label("Custom");
            if ui.color_edit_button_srgba(&mut c).changed() {
                out = Some(Some(from32(c)));
            }
        });
    });
    out
}

/// A labelled row in a dialog grid.
pub fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.label(RichText::new(label).color(pal(ui.ctx()).muted));
    ui.horizontal(|ui| add(ui));
    ui.end_row();
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(crate::theme::ui_bold(13.0)));
}

/// A drag value for a length shown in the given unit.
pub fn num(ui: &mut Ui, v: &mut f32, range: std::ops::RangeInclusive<f32>, speed: f32, suffix: &str) -> Response {
    ui.add(egui::DragValue::new(v).range(range).speed(speed).suffix(suffix).max_decimals(2))
}
