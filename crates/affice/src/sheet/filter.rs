//! AutoFilter: the drop-down buttons on the header row and the menu they open.

use super::SheetTab;
use crate::theme::{pal, LIGHT};
use affice_sheets::{col_name, ops, CellAddr};
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Stroke, Ui};

/// The open filter menu for one column.
pub struct FilterMenu {
    pub col: u32,
    pub pos: Pos2,
    /// Each distinct value and whether it is ticked.
    pub items: Vec<(String, bool)>,
    pub search: String,
    /// Frame the menu opened on, so the click that opened it does not close it.
    pub opened: u64,
}

/// The button drawn in the bottom-right corner of a header cell.
pub fn button_rect(cell: Rect, z: f32) -> Rect {
    let s = (15.0 * z).min(cell.height() - 2.0).max(8.0);
    Rect::from_min_size(pos2(cell.right() - s - 2.0, cell.bottom() - s - 2.0), vec2(s, s))
}

impl SheetTab {
    /// Columns of the header row that carry a filter button, with the cell they sit on.
    pub(super) fn filter_header(&self) -> Option<(u32, std::ops::RangeInclusive<u32>)> {
        let f = self.wb.sheets[self.s()].filter.as_ref()?;
        Some((f.range.r1, f.range.c1..=f.range.c2))
    }

    pub(super) fn paint_filter_button(&self, painter: &egui::Painter, cell: Rect, col: u32, z: f32) {
        let r = button_rect(cell, z);
        let active = self.wb.sheets[self.s()].filter.as_ref().and_then(|f| f.hidden.get(&col)).is_some_and(|h| !h.is_empty());
        let open = self.filter_menu.as_ref().is_some_and(|m| m.col == col);
        painter.rect(r, 1.0, if open { LIGHT.hover } else { Color32::WHITE }, Stroke::new(1.0_f32, Color32::from_gray(0xa0)), egui::StrokeKind::Inside);
        let c = r.center();
        let w = r.width() * 0.22;
        let ink = Color32::from_gray(0x40);
        if active {
            // a small funnel beside the arrow
            let f = c - vec2(w * 0.9, 0.0);
            painter.add(egui::Shape::convex_polygon(
                vec![f + vec2(-w, -w), f + vec2(w, -w), f + vec2(w * 0.25, 0.0), f + vec2(-w * 0.25, 0.0)],
                LIGHT.accent,
                Stroke::NONE,
            ));
            painter.line_segment([f + vec2(0.0, 0.0), f + vec2(0.0, w)], Stroke::new(1.5_f32, LIGHT.accent));
            let a = c + vec2(w * 1.1, 0.0);
            painter.add(egui::Shape::convex_polygon(
                vec![a + vec2(-w * 0.6, -w * 0.3), a + vec2(w * 0.6, -w * 0.3), a + vec2(0.0, w * 0.4)],
                ink,
                Stroke::NONE,
            ));
        } else {
            painter.add(egui::Shape::convex_polygon(vec![c + vec2(-w, -w * 0.45), c + vec2(w, -w * 0.45), c + vec2(0.0, w * 0.55)], ink, Stroke::NONE));
        }
    }

    pub fn open_filter_menu(&mut self, col: u32, pos: Pos2, frame: u64) {
        let s = self.s();
        let hidden = self.wb.sheets[s].filter.as_ref().and_then(|f| f.hidden.get(&col).cloned()).unwrap_or_default();
        let items = ops::filter_values(&self.wb, s, col).into_iter().map(|v| (v.clone(), !hidden.contains(&v))).collect();
        self.filter_menu = Some(FilterMenu { col, pos, items, search: String::new(), opened: frame });
    }

    /// Turns the filter on for the current region (Data > Filter, Ctrl+Shift+L), or off.
    pub fn toggle_filter(&mut self) {
        let s = self.s();
        let mut r = self.sel_used();
        if r.is_single() {
            r = ops::current_region(&self.wb, s, self.cur);
        }
        if self.wb.sheets[s].filter.is_none() && r.rows() < 2 {
            self.message = "Select a range with a header row to filter".into();
            return;
        }
        self.snapshot();
        ops::toggle_filter(&mut self.wb, s, r);
        self.filter_menu = None;
        self.dirty = true;
    }

    pub fn clear_filters(&mut self) {
        let s = self.s();
        if self.wb.sheets[s].filter.as_ref().is_some_and(|f| !f.hidden.is_empty()) {
            self.snapshot();
            if let Some(f) = &mut self.wb.sheets[s].filter {
                f.hidden.clear();
            }
            ops::apply_filter(&mut self.wb, s);
            self.dirty = true;
        }
    }

    fn sort_filtered(&mut self, col: u32, desc: bool) {
        let s = self.s();
        let Some(f) = self.wb.sheets[s].filter.clone() else { return };
        self.snapshot();
        ops::sort(&mut self.wb, s, f.range, &[(col, desc)], true);
        ops::apply_filter(&mut self.wb, s);
        self.changed();
    }

    /// Draws the open filter menu, if any.
    pub fn filter_menu_ui(&mut self, ctx: &egui::Context) {
        let Some(m) = &self.filter_menu else { return };
        let (col, pos, opened) = (m.col, m.pos, m.opened);
        let s = self.s();
        let header = self.wb.sheets[s].filter.as_ref().map(|f| f.range.r1).unwrap_or(0);
        let name = {
            let t = self.wb.display(s, CellAddr::new(header, col)).text;
            if t.is_empty() {
                format!("Column {}", col_name(col))
            } else {
                t
            }
        };
        let mut action: Option<Action> = None;
        let area = egui::Area::new(egui::Id::new("sheet-filter-menu")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.set_width(230.0);
                let item =
                    |ui: &mut Ui, enabled: bool, t: &str| ui.add_enabled(enabled, egui::Button::new(t).frame(false).min_size(vec2(ui.available_width(), 22.0)));
                if item(ui, true, "Sort Smallest to Largest").clicked() {
                    action = Some(Action::Sort(false));
                }
                if item(ui, true, "Sort Largest to Smallest").clicked() {
                    action = Some(Action::Sort(true));
                }
                ui.separator();
                let any = self.filter_menu.as_ref().is_some_and(|m| m.items.iter().any(|(_, on)| !on));
                if item(ui, any, &format!("Clear Filter From \"{name}\"")).clicked() {
                    action = Some(Action::Clear);
                }
                ui.separator();
                let Some(m) = &mut self.filter_menu else { return };
                ui.add(egui::TextEdit::singleline(&mut m.search).hint_text("Search").desired_width(f32::INFINITY));
                let q = m.search.to_lowercase();
                egui::Frame::new().stroke(Stroke::new(1.0_f32, pal(ui.ctx()).hairline)).inner_margin(4.0).show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(200.0).auto_shrink([false, true]).show(ui, |ui| {
                        let shown: Vec<usize> = (0..m.items.len()).filter(|i| q.is_empty() || m.items[*i].0.to_lowercase().contains(&q)).collect();
                        let mut all = shown.iter().all(|i| m.items[*i].1);
                        if ui.checkbox(&mut all, "(Select All)").changed() {
                            for i in &shown {
                                m.items[*i].1 = all;
                            }
                        }
                        for i in shown {
                            let (label, on) = &mut m.items[i];
                            let text = if label.is_empty() { "(Blanks)".to_string() } else { label.clone() };
                            ui.checkbox(on, text);
                        }
                    });
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Cancel").clicked() {
                            action = Some(Action::Close);
                        }
                        let none = m.items.iter().all(|(_, on)| !on);
                        if ui.add_enabled(!none, egui::Button::new("OK")).clicked() {
                            action = Some(Action::Apply);
                        }
                    });
                });
            });
        });
        let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p)));
        if outside && ctx.cumulative_frame_nr() > opened + 1 {
            action.get_or_insert(Action::Close);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            action = Some(Action::Close);
        }
        match action {
            Some(Action::Sort(desc)) => {
                self.filter_menu = None;
                self.sort_filtered(col, desc);
            }
            Some(Action::Clear) => {
                self.filter_menu = None;
                self.set_hidden(col, Default::default());
            }
            Some(Action::Apply) => {
                let m = self.filter_menu.take().unwrap();
                self.set_hidden(col, m.items.into_iter().filter(|(_, on)| !on).map(|(v, _)| v).collect());
            }
            Some(Action::Close) => self.filter_menu = None,
            None => {}
        }
    }

    fn set_hidden(&mut self, col: u32, hidden: std::collections::BTreeSet<String>) {
        let s = self.s();
        self.snapshot();
        if let Some(f) = &mut self.wb.sheets[s].filter {
            if hidden.is_empty() {
                f.hidden.remove(&col);
            } else {
                f.hidden.insert(col, hidden);
            }
        }
        ops::apply_filter(&mut self.wb, s);
        self.dirty = true;
        let shown = self.wb.sheets[s].filter.as_ref().map(|f| (f.range.r1 + 1..=f.range.r2).filter(|r| !self.wb.sheets[s].hidden_rows.contains(r)).count());
        let total = self.wb.sheets[s].filter.as_ref().map(|f| f.range.rows() - 1);
        if let (Some(a), Some(b)) = (shown, total) {
            self.message = format!("{a} of {b} records found");
        }
    }

    /// Format as Table: style the current region and turn its filter on.
    pub fn format_as_table(&mut self, ts: &ops::TableStyle) {
        let s = self.s();
        let mut r = self.sel_used();
        if r.is_single() {
            r = ops::current_region(&self.wb, s, self.cur);
        }
        if r.rows() < 2 {
            self.message = "Select a range with a header row".into();
            return;
        }
        self.snapshot();
        ops::format_as_table(&mut self.wb, s, r, ts);
        self.dirty = true;
        self.changed();
    }
}

enum Action {
    Sort(bool),
    Clear,
    Apply,
    Close,
}

/// A swatch for the Format as Table gallery: a tiny banded table.
pub fn table_swatch(ui: &mut Ui, ts: &ops::TableStyle) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(52.0, 40.0), egui::Sense::click());
    let p = ui.painter();
    let bg = if resp.hovered() { pal(ui.ctx()).hover } else { Color32::TRANSPARENT };
    p.rect_filled(rect, 2.0, bg);
    let inner = rect.shrink(5.0);
    let rows = 5;
    let h = inner.height() / rows as f32;
    let c = |c: affice_core::Color| crate::theme::c32(c);
    for i in 0..rows {
        let r = Rect::from_min_size(pos2(inner.left(), inner.top() + i as f32 * h), vec2(inner.width(), h));
        let fill = if i == 0 {
            c(ts.header)
        } else if i % 2 == 1 {
            c(ts.band)
        } else {
            Color32::WHITE
        };
        p.rect_filled(r, 0.0, fill);
        p.hline(r.x_range(), r.bottom(), Stroke::new(0.5_f32, c(ts.line)));
    }
    p.rect_stroke(inner, 0.0, Stroke::new(0.5_f32, c(ts.line)), egui::StrokeKind::Outside);
    resp.on_hover_text(ts.name)
}
