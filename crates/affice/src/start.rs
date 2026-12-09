//! The start screen: a "New" list, templates as text rows and a table of recent files.

use crate::settings::{when, Settings};
use crate::templates::{Kind, TEMPLATES};
use crate::theme::{pal, ui_bold};
use eframe::egui::{self, Align2, CursorIcon, FontId, Rect, RichText, Sense, Ui, Vec2};
use std::path::PathBuf;

pub enum Action {
    New(Kind, Option<&'static str>),
    Open,
    OpenPath(PathBuf),
    Forget(PathBuf),
}

/// A full-width clickable text row. Returns the response.
fn text_row(ui: &mut Ui, label: &str, detail: &str, right: &str) -> egui::Response {
    let p = pal(ui.ctx());
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 2.0, p.hover);
    }
    let font = FontId::proportional(13.0);
    let painter = ui.painter_at(rect);
    let l = painter.text(rect.left_center() + Vec2::new(8.0, 0.0), Align2::LEFT_CENTER, label, font.clone(), if resp.hovered() { p.accent } else { p.text });
    if !detail.is_empty() {
        painter.text(egui::pos2(l.right() + 10.0, rect.center().y), Align2::LEFT_CENTER, detail, FontId::proportional(12.0), p.muted);
    }
    if !right.is_empty() {
        painter.text(rect.right_center() - Vec2::new(8.0, 0.0), Align2::RIGHT_CENTER, right, FontId::proportional(12.0), p.muted);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn section(ui: &mut Ui, title: &str) {
    let p = pal(ui.ctx());
    ui.add_space(6.0);
    ui.label(RichText::new(title).font(ui_bold(12.0)).color(p.muted));
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), r.top() + 2.0, crate::theme::stroke(1.0, p.hairline));
    ui.add_space(6.0);
}

pub fn show(ui: &mut Ui, settings: &Settings) -> Option<Action> {
    let mut action = None;
    let p = pal(ui.ctx());
    let avail = ui.available_rect_before_wrap();
    let width = avail.width().clamp(600.0, 1040.0) - 48.0;
    let left = avail.left() + (avail.width() - width) / 2.0;
    let area = Rect::from_min_size(egui::pos2(left, avail.top() + 28.0), Vec2::new(width, avail.height() - 28.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        egui::ScrollArea::vertical().id_salt("start").auto_shrink([false, false]).show(ui, |ui| {
            ui.label(RichText::new("Affice").font(ui_bold(18.0)).color(p.text));
            ui.add_space(14.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(300.0);
                    section(ui, "NEW");
                    for (k, label) in [(Kind::Document, "Blank document"), (Kind::Spreadsheet, "Blank spreadsheet"), (Kind::Presentation, "Blank presentation")]
                    {
                        if text_row(ui, label, "", "").clicked() {
                            action = Some(Action::New(k, None));
                        }
                    }
                    ui.add_space(4.0);
                    if text_row(ui, "Open…", "", "Ctrl+O").clicked() {
                        action = Some(Action::Open);
                    }
                    ui.add_space(12.0);
                    section(ui, "TEMPLATES");
                    for k in [Kind::Document, Kind::Spreadsheet, Kind::Presentation] {
                        for t in TEMPLATES.iter().filter(|t| t.kind == k) {
                            let r = text_row(ui, t.name, "", k.label()).on_hover_text(t.description);
                            if r.clicked() {
                                action = Some(Action::New(t.kind, Some(t.name)));
                            }
                        }
                        ui.add_space(4.0);
                    }
                });
                ui.add_space(40.0);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    section(ui, "RECENT");
                    if settings.recent.is_empty() {
                        ui.add_space(4.0);
                        ui.label(RichText::new("Files you open or save appear here.").color(p.muted));
                    } else {
                        let w = ui.available_width();
                        let cols_x = [8.0, w * 0.46, w * 0.62, w - 8.0];
                        let (hdr, _) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
                        let f = FontId::proportional(11.5);
                        for (x, t, al) in [
                            (cols_x[0], "Name", Align2::LEFT_CENTER),
                            (cols_x[1], "Type", Align2::LEFT_CENTER),
                            (cols_x[2], "Folder", Align2::LEFT_CENTER),
                            (cols_x[3], "Opened", Align2::RIGHT_CENTER),
                        ] {
                            ui.painter().text(egui::pos2(hdr.left() + x, hdr.center().y), al, t, f.clone(), p.muted);
                        }
                        for r in settings.recent.iter().take(16) {
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(rect, 2.0, p.hover);
                            }
                            let painter = ui.painter_at(rect);
                            let name = r.path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                            let ext = r.path.extension().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
                            let kind = Kind::from_ext(&ext).map(|k| k.label()).unwrap_or("File");
                            let folder = r.path.parent().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                            let cy = rect.center().y;
                            let clip =
                                |x0: f32, x1: f32| painter.with_clip_rect(Rect::from_x_y_ranges(rect.left() + x0..=rect.left() + x1 - 8.0, rect.y_range()));
                            clip(cols_x[0], cols_x[1]).text(
                                egui::pos2(rect.left() + cols_x[0], cy),
                                Align2::LEFT_CENTER,
                                &name,
                                FontId::proportional(13.0),
                                if resp.hovered() { p.accent } else { p.text },
                            );
                            clip(cols_x[1], cols_x[2]).text(
                                egui::pos2(rect.left() + cols_x[1], cy),
                                Align2::LEFT_CENTER,
                                format!("{kind} (.{ext})"),
                                FontId::proportional(12.0),
                                p.muted,
                            );
                            clip(cols_x[2], cols_x[3] - 70.0).text(
                                egui::pos2(rect.left() + cols_x[2], cy),
                                Align2::LEFT_CENTER,
                                &folder,
                                FontId::proportional(12.0),
                                p.muted,
                            );
                            painter.text(egui::pos2(rect.left() + cols_x[3], cy), Align2::RIGHT_CENTER, when(r.opened), FontId::proportional(12.0), p.muted);
                            let resp = resp.on_hover_text(r.path.display().to_string()).on_hover_cursor(CursorIcon::PointingHand);
                            if resp.clicked() {
                                action = Some(Action::OpenPath(r.path.clone()));
                            }
                            resp.context_menu(|ui| {
                                if ui.button("Open").clicked() {
                                    action = Some(Action::OpenPath(r.path.clone()));
                                    ui.close();
                                }
                                if ui.button("Remove from list").clicked() {
                                    action = Some(Action::Forget(r.path.clone()));
                                    ui.close();
                                }
                            });
                        }
                    }
                });
            });
        });
    });
    action
}
