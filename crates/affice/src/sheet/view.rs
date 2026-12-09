//! Spreadsheet view: the virtualised grid, formula bar, sheet tabs, toolbar, menus and dialogs.

use super::{AxisSizes, Dialog, EditFrom, SheetTab, MAX_COLS, MAX_ROWS};
use crate::charts;
use crate::doc::view::{dialog_buttons, modal};
use crate::theme::{c32, family, pal, stroke, FONT_CHOICES};
use crate::widgets::{self, sep, style_toggle, toggle, tool, tool_enabled};
use affice_sheets::engine::refshift::Axis;
use affice_sheets::model::{Border, BorderStyle, ChartKind, CondFormat, CondRule, HAlign, Style, VAlign};
use affice_sheets::ops::PasteMode;
use affice_sheets::{col_name, CellAddr, CellValue, Range};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, Event, FontId, Key, Modifiers, Pos2, Rect, Sense, Ui};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq)]
pub enum Drag {
    None,
    Cells,
    Cols(u32),
    Rows(u32),
    ResizeCol(u32, f32, f32),
    ResizeRow(u32, f32, f32),
    Fill(Range),
    Chart(usize, f32, f32),
    ChartResize(usize),
    Ref(CellAddr, usize, usize),
}

const PT: f32 = 96.0 / 72.0;
const FORMATS: &[(&str, &str)] = &[
    ("General", "General"),
    ("Number", "#,##0.00"),
    ("Integer", "#,##0"),
    ("Currency", "$#,##0.00"),
    ("Euro", "#,##0.00 \"€\""),
    ("Accounting", "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)"),
    ("Percent", "0%"),
    ("Percent (0.00)", "0.00%"),
    ("Scientific", "0.00E+00"),
    ("Fraction", "# ?/?"),
    ("Date", "yyyy-mm-dd"),
    ("Long date", "d mmmm yyyy"),
    ("Time", "h:mm"),
    ("Date and time", "yyyy-mm-dd h:mm"),
    ("Text", "@"),
];
const SIZES: [f32; 14] = [8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 36.0, 48.0, 72.0];

/// Screen geometry of the grid for one frame.
struct Geo {
    origin: Pos2,
    vp: Rect,
    z: f32,
    hw: f32,
    hh: f32,
    fr: u32,
    fc: u32,
    fw: f32,
    fh: f32,
}

impl Geo {
    fn x(&self, cols: &AxisSizes, c: u32) -> f32 {
        let sticky = if c < self.fc { self.vp.left() } else { 0.0 };
        self.origin.x + self.hw + cols.pos(c) * self.z + sticky
    }
    fn y(&self, rows: &AxisSizes, r: u32) -> f32 {
        let sticky = if r < self.fr { self.vp.top() } else { 0.0 };
        self.origin.y + self.hh + rows.pos(r) * self.z + sticky
    }
    fn rect(&self, cols: &AxisSizes, rows: &AxisSizes, r: Range) -> Rect {
        Rect::from_min_max(
            pos2(self.x(cols, r.c1), self.y(rows, r.r1)),
            pos2(self.x(cols, r.c2) + cols.size(r.c2) * self.z, self.y(rows, r.r2) + rows.size(r.r2) * self.z),
        )
    }
    fn col_at(&self, cols: &AxisSizes, sx: f32) -> u32 {
        let local = sx - self.origin.x;
        if self.fc > 0 && local - self.vp.left() < self.hw + self.fw {
            cols.at((local - self.vp.left() - self.hw) / self.z, self.fc.max(1)).min(self.fc - 1)
        } else {
            cols.at((local - self.hw) / self.z, MAX_COLS).max(self.fc)
        }
    }
    fn row_at(&self, rows: &AxisSizes, sy: f32) -> u32 {
        let local = sy - self.origin.y;
        if self.fr > 0 && local - self.vp.top() < self.hh + self.fh {
            rows.at((local - self.vp.top() - self.hh) / self.z, self.fr.max(1)).min(self.fr - 1)
        } else {
            rows.at((local - self.hh) / self.z, MAX_ROWS).max(self.fr)
        }
    }
    /// The visible screen area (excluding nothing).
    fn screen(&self) -> Rect {
        self.vp.translate(self.origin.to_vec2())
    }
    fn cells_area(&self) -> Rect {
        let s = self.screen();
        Rect::from_min_max(pos2(s.left() + self.hw, s.top() + self.hh), s.max)
    }
}

struct CondCache {
    stats: Vec<Option<(f64, f64, HashMap<String, usize>)>>,
}

fn cond_stats(sh: &affice_sheets::Sheet, cf: &CondFormat) -> Option<(f64, f64, HashMap<String, usize>)> {
    if (cf.range.rows() as u64) * (cf.range.cols() as u64) > 200_000 {
        return None;
    }
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let mut counts = HashMap::new();
    let need_counts = matches!(cf.rule, CondRule::Duplicate);
    for a in cf.range.cells() {
        let v = sh.value(a);
        if let Some(n) = v.as_num() {
            lo = lo.min(n);
            hi = hi.max(n);
        }
        if need_counts && !v.is_empty() {
            *counts.entry(v.to_value().display().to_lowercase()).or_insert(0) += 1;
        }
    }
    Some((lo, hi, counts))
}

/// What conditional formats do to a cell: (fill, text colour, bold, data bar fraction and colour).
fn cond_apply(sh: &affice_sheets::Sheet, cache: &CondCache, a: CellAddr) -> (Option<Color32>, Option<Color32>, bool, Option<(f32, Color32)>) {
    let mut out = (None, None, false, None);
    for (i, cf) in sh.cond_formats.iter().enumerate() {
        if !cf.range.contains(a) {
            continue;
        }
        let v = sh.value(a);
        let n = v.as_num();
        let hit = match &cf.rule {
            CondRule::Greater(x) => n.map(|n| n > *x).unwrap_or(false),
            CondRule::Less(x) => n.map(|n| n < *x).unwrap_or(false),
            CondRule::Between(x, y) => n.map(|n| n >= x.min(*y) && n <= x.max(*y)).unwrap_or(false),
            CondRule::Equal(t) => v.to_value().display().eq_ignore_ascii_case(t),
            CondRule::Contains(t) => v.to_value().display().to_lowercase().contains(&t.to_lowercase()),
            CondRule::Duplicate => cache
                .stats
                .get(i)
                .and_then(|s| s.as_ref())
                .map(|(_, _, c)| !v.is_empty() && c.get(&v.to_value().display().to_lowercase()).copied().unwrap_or(0) > 1)
                .unwrap_or(false),
            CondRule::Formula(_) => false,
            CondRule::Scale(c1, c2) => {
                if let (Some(n), Some(Some((lo, hi, _)))) = (n, cache.stats.get(i)) {
                    let t = if hi > lo { ((n - lo) / (hi - lo)) as f32 } else { 0.5 };
                    out.0 = Some(c32(c1.lerp(*c2, t)));
                }
                false
            }
            CondRule::DataBar(c) => {
                if let (Some(n), Some(Some((lo, hi, _)))) = (n, cache.stats.get(i)) {
                    let base = lo.min(0.0);
                    let t = if *hi > base { ((n - base) / (hi - base)) as f32 } else { 0.0 };
                    out.3 = Some((t.clamp(0.0, 1.0), c32(*c)));
                }
                false
            }
        };
        if hit {
            if let Some(f) = cf.fill {
                out.0 = Some(c32(f));
            }
            if let Some(c) = cf.color {
                out.1 = Some(c32(c));
            }
            out.2 |= cf.bold;
        }
    }
    out
}

fn border_stroke(b: &Border, z: f32) -> egui::Stroke {
    stroke((b.width() * z).max(1.0), c32(b.color))
}

pub fn chart_data(wb: &affice_sheets::Workbook, s: usize, src: Range, rows: bool) -> (Vec<String>, Vec<(String, Vec<f64>)>) {
    let sh = &wb.sheets[s];
    let val = |r: u32, c: u32| sh.value(CellAddr::new(r, c));
    let text = |r: u32, c: u32| wb.display(s, CellAddr::new(r, c)).text;
    let (n_major, n_minor) = if rows { (src.rows(), src.cols()) } else { (src.cols(), src.rows()) };
    let at = |major: u32, minor: u32| if rows { (src.r1 + major, src.c1 + minor) } else { (src.r1 + minor, src.c1 + major) };
    // header along the first minor position if it is text; categories along the first major if text
    let has_header = (0..n_major).any(|m| {
        let (r, c) = at(m, 0);
        matches!(val(r, c), CellValue::Text(_))
    }) && n_minor > 1;
    let has_cats = n_major > 1
        && (1.min(n_minor)..n_minor).all(|k| {
            let (r, c) = at(0, k);
            !matches!(val(r, c), CellValue::Num(_)) || !has_header
        })
        && (0..n_minor).any(|k| {
            let (r, c) = at(0, k);
            matches!(val(r, c), CellValue::Text(_))
        });
    let first_minor = if has_header { 1 } else { 0 };
    let first_major = if has_cats { 1 } else { 0 };
    let categories: Vec<String> = (first_minor..n_minor)
        .map(|k| {
            if has_cats {
                let (r, c) = at(0, k);
                text(r, c)
            } else {
                format!("{}", k - first_minor + 1)
            }
        })
        .collect();
    let series = (first_major..n_major)
        .map(|m| {
            let name = if has_header {
                let (r, c) = at(m, 0);
                text(r, c)
            } else {
                format!("Series {}", m - first_major + 1)
            };
            let vals = (first_minor..n_minor)
                .map(|k| {
                    let (r, c) = at(m, k);
                    val(r, c).as_num().unwrap_or(f64::NAN)
                })
                .collect();
            (name, vals)
        })
        .collect();
    (categories, series)
}

pub fn chart_kind(k: ChartKind) -> charts::Kind {
    match k {
        ChartKind::Column => charts::Kind::Column,
        ChartKind::Bar => charts::Kind::Bar,
        ChartKind::Line => charts::Kind::Line,
        ChartKind::Area => charts::Kind::Area,
        ChartKind::Pie => charts::Kind::Pie,
        ChartKind::Scatter => charts::Kind::Scatter,
    }
}

impl SheetTab {
    pub fn refocus(&self, ctx: &egui::Context) {
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("sheet-grid")));
    }

    // ------------------------------------------------------------ toolbar

    pub fn toolbar(&mut self, ui: &mut Ui) {
        let st = self.cur_style();
        let mut acted = false;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if tool_enabled(ui, self.can_undo(), "Undo", "Undo (Ctrl+Z)").clicked() {
                self.undo();
                acted = true;
            }
            if tool_enabled(ui, self.can_redo(), "Redo", "Redo (Ctrl+Y)").clicked() {
                self.redo();
                acted = true;
            }
            sep(ui);
            let font = st.font.clone().unwrap_or_else(|| "Carlito".into());
            egui::ComboBox::from_id_salt("sh-font").width(92.0).selected_text(&font).show_ui(ui, |ui| {
                for f in FONT_CHOICES {
                    if ui.selectable_label(font == *f, *f).clicked() {
                        let f = f.to_string();
                        self.style_sel(move |s| s.font = Some(f.clone()));
                        acted = true;
                    }
                }
            });
            let size = st.font_size();
            egui::ComboBox::from_id_salt("sh-size").width(40.0).selected_text(format!("{size}")).show_ui(ui, |ui| {
                for s in SIZES {
                    if ui.selectable_label((size - s).abs() < 0.01, format!("{s}")).clicked() {
                        self.style_sel(move |st| st.size = Some(s));
                        acted = true;
                    }
                }
            });
            sep(ui);
            if style_toggle(ui, st.bold, 'B', "Bold (Ctrl+B)").clicked() {
                let v = !st.bold;
                self.style_sel(move |s| s.bold = v);
                acted = true;
            }
            if style_toggle(ui, st.italic, 'I', "Italic (Ctrl+I)").clicked() {
                let v = !st.italic;
                self.style_sel(move |s| s.italic = v);
                acted = true;
            }
            if style_toggle(ui, st.underline, 'U', "Underline (Ctrl+U)").clicked() {
                let v = !st.underline;
                self.style_sel(move |s| s.underline = v);
                acted = true;
            }
            if style_toggle(ui, st.strike, 'S', "Strikethrough").clicked() {
                let v = !st.strike;
                self.style_sel(move |s| s.strike = v);
                acted = true;
            }
            if let Some(c) = widgets::color_pick(ui, "sh-color", "Color", st.color, true, "Text colour") {
                self.style_sel(move |s| s.color = c);
                acted = true;
            }
            if let Some(c) = widgets::color_pick(ui, "sh-fill", "Fill", st.fill, true, "Fill colour") {
                self.style_sel(move |s| s.fill = c);
                acted = true;
            }
            sep(ui);
            for (a, l, tip) in [(HAlign::Left, "Left", "Align left"), (HAlign::Center, "Center", "Center"), (HAlign::Right, "Right", "Align right")] {
                if toggle(ui, st.h_align == a, l, tip).clicked() {
                    let v = if st.h_align == a { HAlign::General } else { a };
                    self.style_sel(move |s| s.h_align = v);
                    acted = true;
                }
            }
            if toggle(ui, st.wrap, "Wrap", "Wrap text").clicked() {
                let v = !st.wrap;
                self.style_sel(move |s| s.wrap = v);
                acted = true;
            }
            let merged = self.wb.sheets[self.s()].merges.iter().any(|m| m.intersects(&self.sel()));
            if toggle(ui, merged, "Merge", "Merge or unmerge cells").clicked() {
                self.merge();
                acted = true;
            }
            sep(ui);
            let cur_fmt = st.num_fmt().to_string();
            let label = FORMATS.iter().find(|(_, c)| *c == cur_fmt).map(|(l, _)| *l).unwrap_or("Custom");
            egui::ComboBox::from_id_salt("sh-numfmt").width(84.0).selected_text(label).show_ui(ui, |ui| {
                for (l, c) in FORMATS {
                    if ui.selectable_label(*c == cur_fmt, *l).clicked() {
                        self.number_format(c);
                        acted = true;
                    }
                }
            });
            if tool(ui, ".0−", "Fewer decimal places").clicked() {
                self.decimals(-1);
                acted = true;
            }
            if tool(ui, ".0+", "More decimal places").clicked() {
                self.decimals(1);
                acted = true;
            }
            sep(ui);
            ui.menu_button("Borders", |ui| {
                self.borders_menu(ui);
            });
            if tool(ui, "Sum", "AutoSum").clicked() {
                self.autosum("SUM");
            }
            if tool(ui, "Sort A–Z", "Sort ascending by the current column").clicked() {
                self.sort_sel(false);
                acted = true;
            }
            if tool(ui, "Chart", "Insert a chart from the selection").clicked() {
                self.open_chart_dialog(None);
            }
        });
        if acted {
            self.refocus(ui.ctx());
        }
    }

    fn borders_menu(&mut self, ui: &mut Ui) {
        let thin = Some(Border::thin());
        let items: [(&str, u8); 7] = [
            ("All borders", 0),
            ("Outside borders", 1),
            ("Top border", 2),
            ("Bottom border", 3),
            ("Left border", 4),
            ("Right border", 5),
            ("Thick bottom border", 6),
        ];
        for (l, k) in items {
            if ui.button(l).clicked() {
                self.snapshot();
                let s = self.s();
                let r = self.sel();
                let r = if r.rows() * r.cols() > 200_000 { self.sel_used() } else { r };
                let apply = |wb: &mut affice_sheets::Workbook, rr: Range, f: &dyn Fn(&mut Style)| affice_sheets::ops::apply_style(wb, s, rr, f);
                match k {
                    0 => apply(&mut self.wb, r, &|st| st.borders = [thin, thin, thin, thin]),
                    1 => {
                        apply(&mut self.wb, Range::new(r.r1, r.c1, r.r1, r.c2), &|st| st.borders[0] = thin);
                        apply(&mut self.wb, Range::new(r.r2, r.c1, r.r2, r.c2), &|st| st.borders[2] = thin);
                        apply(&mut self.wb, Range::new(r.r1, r.c1, r.r2, r.c1), &|st| st.borders[3] = thin);
                        apply(&mut self.wb, Range::new(r.r1, r.c2, r.r2, r.c2), &|st| st.borders[1] = thin);
                    }
                    2 => apply(&mut self.wb, Range::new(r.r1, r.c1, r.r1, r.c2), &|st| st.borders[0] = thin),
                    3 => apply(&mut self.wb, Range::new(r.r2, r.c1, r.r2, r.c2), &|st| st.borders[2] = thin),
                    4 => apply(&mut self.wb, Range::new(r.r1, r.c1, r.r2, r.c1), &|st| st.borders[3] = thin),
                    5 => apply(&mut self.wb, Range::new(r.r1, r.c2, r.r2, r.c2), &|st| st.borders[1] = thin),
                    _ => apply(&mut self.wb, Range::new(r.r2, r.c1, r.r2, r.c2), &|st| {
                        st.borders[2] = Some(Border { style: BorderStyle::Medium, color: affice_core::Color::BLACK })
                    }),
                }
                self.dirty = true;
                ui.close();
            }
        }
        ui.separator();
        if ui.button("No borders").clicked() {
            self.style_sel(|st| st.borders = [None, None, None, None]);
            ui.close();
        }
    }

    fn open_chart_dialog(&mut self, idx: Option<usize>) {
        let s = self.s();
        match idx {
            Some(i) => {
                let c = &self.wb.sheets[s].charts[i];
                self.dialog = Dialog::Chart { idx: Some(i), kind: c.kind, title: c.title.clone(), source: c.source.a1(), rows: c.series_in_rows };
            }
            None => {
                let mut r = self.sel_used();
                if r.is_single() {
                    r = affice_sheets::ops::current_region(&self.wb, s, self.cur);
                }
                self.dialog = Dialog::Chart { idx: None, kind: ChartKind::Column, title: String::new(), source: r.a1(), rows: false };
            }
        }
    }

    // ------------------------------------------------------------ menus

    pub fn menu_edit(&mut self, ui: &mut Ui) {
        if ui.add_enabled(self.can_undo(), egui::Button::new("Undo").shortcut_text("Ctrl+Z")).clicked() {
            self.undo();
        }
        if ui.add_enabled(self.can_redo(), egui::Button::new("Redo").shortcut_text("Ctrl+Y")).clicked() {
            self.redo();
        }
        ui.separator();
        if ui.add(egui::Button::new("Cut").shortcut_text("Ctrl+X")).clicked() {
            let t = self.copy(true);
            ui.ctx().copy_text(t);
        }
        if ui.add(egui::Button::new("Copy").shortcut_text("Ctrl+C")).clicked() {
            let t = self.copy(false);
            ui.ctx().copy_text(t);
        }
        if ui.add(egui::Button::new("Paste").shortcut_text("Ctrl+V")).clicked() {
            self.refocus(ui.ctx());
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        let has_clip = self.clip.is_some();
        if ui.add_enabled(has_clip, egui::Button::new("Paste Values Only")).clicked() {
            if let Some((t, ..)) = self.clip.clone() {
                self.paste(&t, PasteMode::Values);
            }
        }
        if ui.add_enabled(has_clip, egui::Button::new("Paste Formatting Only")).clicked() {
            if let Some((t, ..)) = self.clip.clone() {
                self.paste(&t, PasteMode::Formats);
            }
        }
        ui.separator();
        if ui.add(egui::Button::new("Clear Contents").shortcut_text("Delete")).clicked() {
            self.clear(false);
        }
        if ui.button("Clear All").clicked() {
            self.clear(true);
        }
        if ui.add(egui::Button::new("Select All").shortcut_text("Ctrl+A")).clicked() {
            self.select_all();
        }
        ui.separator();
        if ui.add(egui::Button::new("Find and Replace…").shortcut_text("Ctrl+F")).clicked() {
            self.find.open = true;
            self.find.focus = true;
        }
        if ui.add(egui::Button::new("Go To…").shortcut_text("Ctrl+G")).clicked() {
            self.dialog = Dialog::GoTo(self.sel().a1());
        }
    }

    pub fn menu_view(&mut self, ui: &mut Ui) {
        ui.menu_button("Freeze", |ui| {
            if ui.button("Top row").clicked() {
                self.freeze(1, 0);
                ui.close();
            }
            if ui.button("First column").clicked() {
                self.freeze(0, 1);
                ui.close();
            }
            if ui.button("Up to the current cell").clicked() {
                self.freeze(self.cur.row, self.cur.col);
                ui.close();
            }
            if ui.button("Unfreeze").clicked() {
                self.freeze(0, 0);
                ui.close();
            }
        });
        let s = self.s();
        let mut grid = !self.wb.sheets[s].hide_grid;
        if ui.checkbox(&mut grid, "Gridlines").changed() {
            self.wb.sheets[s].hide_grid = !grid;
            self.dirty = true;
        }
        ui.separator();
        for z in [0.75, 1.0, 1.25, 1.5, 2.0] {
            if ui.radio((self.zoom - z as f32).abs() < 0.01, format!("{:.0}%", z * 100.0)).clicked() {
                self.zoom = z;
                ui.close();
            }
        }
    }

    pub fn menu_insert(&mut self, ui: &mut Ui) {
        if ui.button("Rows Above").clicked() {
            self.insert(Axis::Row, false);
        }
        if ui.button("Rows Below").clicked() {
            self.insert(Axis::Row, true);
        }
        if ui.button("Columns Left").clicked() {
            self.insert(Axis::Col, false);
        }
        if ui.button("Columns Right").clicked() {
            self.insert(Axis::Col, true);
        }
        ui.separator();
        if ui.button("Sheet").clicked() {
            self.add_sheet();
        }
        if ui.button("Chart…").clicked() {
            self.open_chart_dialog(None);
        }
        ui.menu_button("Function", |ui| {
            for f in ["SUM", "AVERAGE", "COUNT", "MAX", "MIN"] {
                if ui.button(f).clicked() {
                    self.autosum(f);
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("All functions…").clicked() {
                self.dialog = Dialog::Functions(String::new());
                ui.close();
            }
        });
        if ui.button("Note…").clicked() {
            let note = self.wb.sheets[self.s()].get(self.cur).and_then(|c| c.note.clone()).unwrap_or_default();
            self.dialog = Dialog::Note(note);
        }
        if ui.button("Today's Date").clicked() {
            self.snapshot();
            let s = self.s();
            self.wb.set_input(s, self.cur, &crate::settings::today());
            self.changed();
        }
    }

    pub fn menu_format(&mut self, ui: &mut Ui) {
        ui.menu_button("Number", |ui| {
            for (l, c) in FORMATS {
                if ui.button(*l).clicked() {
                    self.number_format(c);
                    ui.close();
                }
            }
        });
        ui.menu_button("Text", |ui| {
            let st = self.cur_style();
            if ui.add(egui::Button::new("Bold").shortcut_text("Ctrl+B")).clicked() {
                self.style_sel(move |s| s.bold = !st.bold);
            }
            if ui.add(egui::Button::new("Italic").shortcut_text("Ctrl+I")).clicked() {
                self.style_sel(move |s| s.italic = !st.italic);
            }
            if ui.add(egui::Button::new("Underline").shortcut_text("Ctrl+U")).clicked() {
                self.style_sel(move |s| s.underline = !st.underline);
            }
            if ui.button("Strikethrough").clicked() {
                self.style_sel(move |s| s.strike = !st.strike);
            }
        });
        ui.menu_button("Alignment", |ui| {
            for (a, l) in [(HAlign::General, "General"), (HAlign::Left, "Left"), (HAlign::Center, "Center"), (HAlign::Right, "Right")] {
                if ui.button(l).clicked() {
                    self.style_sel(move |s| s.h_align = a);
                }
            }
            ui.separator();
            for (a, l) in [(VAlign::Top, "Top"), (VAlign::Middle, "Middle"), (VAlign::Bottom, "Bottom")] {
                if ui.button(l).clicked() {
                    self.style_sel(move |s| s.v_align = a);
                }
            }
            ui.separator();
            if ui.button("Increase indent").clicked() {
                self.style_sel(|s| s.indent = s.indent.saturating_add(1).min(15));
            }
            if ui.button("Decrease indent").clicked() {
                self.style_sel(|s| s.indent = s.indent.saturating_sub(1));
            }
        });
        if ui.button("Wrap Text").clicked() {
            let v = !self.cur_style().wrap;
            self.style_sel(move |s| s.wrap = v);
        }
        if ui.button("Merge / Unmerge").clicked() {
            self.merge();
        }
        ui.menu_button("Borders", |ui| self.borders_menu(ui));
        ui.separator();
        if ui.button("Column Width…").clicked() {
            self.dialog = Dialog::Size { cols: true, value: self.cols_axis().size(self.cur.col) };
        }
        if ui.button("Row Height…").clicked() {
            self.dialog = Dialog::Size { cols: false, value: self.rows_axis().size(self.cur.row) };
        }
        ui.menu_button("Hide and Show", |ui| {
            if ui.button("Hide rows").clicked() {
                self.hide(false, true);
            }
            if ui.button("Hide columns").clicked() {
                self.hide(true, true);
            }
            if ui.button("Show rows").clicked() {
                self.hide(false, false);
            }
            if ui.button("Show columns").clicked() {
                self.hide(true, false);
            }
        });
        ui.separator();
        if ui.button("Conditional Formatting…").clicked() {
            self.dialog = Dialog::Cond {
                range: self.sel_used().a1(),
                rule: 0,
                a: String::new(),
                b: String::new(),
                fill: Some(affice_core::Color::rgb(0xf2, 0xdc, 0xdc)),
            };
        }
        if ui.button("Clear Conditional Formatting").clicked() {
            self.snapshot();
            let s = self.s();
            let r = self.sel();
            self.wb.sheets[s].cond_formats.retain(|c| !c.range.intersects(&r));
            self.dirty = true;
        }
        if ui.button("Clear Formatting").clicked() {
            self.style_sel(|s| *s = Style::default());
        }
    }

    pub fn menu_tools(&mut self, ui: &mut Ui) {
        if ui.button("Sort…").clicked() {
            let r = self.sel_used();
            let header = self.looks_like_header(r);
            self.dialog = Dialog::Sort { col: self.cur.col, desc: false, header };
        }
        if ui.button("Remove Duplicates").clicked() {
            let s = self.s();
            let mut r = self.sel_used();
            if r.is_single() {
                r = affice_sheets::ops::current_region(&self.wb, s, self.cur);
            }
            let header = self.looks_like_header(r);
            self.snapshot();
            let n = affice_sheets::ops::remove_duplicates(&mut self.wb, s, r, header);
            self.changed();
            self.message = format!("Removed {n} duplicate rows");
        }
        if ui.button("Recalculate").clicked() {
            self.changed();
        }
        if ui.button("Function List…").clicked() {
            self.dialog = Dialog::Functions(String::new());
        }
    }

    // ------------------------------------------------------------ panels

    pub fn side_panels(&mut self, ctx: &egui::Context) {
        let p = pal(ctx);
        if self.find.open {
            egui::TopBottomPanel::top("sh-find")
                .frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::symmetric(8, 4)).stroke(stroke(1.0, p.hairline)))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Find");
                        let r = ui.add(egui::TextEdit::singleline(&mut self.find.query).desired_width(160.0));
                        if self.find.focus {
                            r.request_focus();
                            self.find.focus = false;
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            self.find_next(ui.input(|i| i.modifiers.shift));
                            r.request_focus();
                        }
                        ui.label("Replace with");
                        ui.add(egui::TextEdit::singleline(&mut self.find.replace).desired_width(140.0));
                        ui.checkbox(&mut self.find.opts.match_case, "Match case");
                        ui.checkbox(&mut self.find.opts.whole_cell, "Whole cell");
                        ui.checkbox(&mut self.find.opts.in_formulas, "In formulas");
                        if ui.button("Previous").clicked() {
                            self.find_next(true);
                        }
                        if ui.button("Next").clicked() {
                            self.find_next(false);
                        }
                        if ui.button("Replace All").clicked() {
                            self.replace_all();
                        }
                        ui.label(egui::RichText::new(&self.find.message).color(p.muted));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if tool(ui, "Close", "").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                                self.find.open = false;
                                self.refocus(ui.ctx());
                            }
                        });
                    });
                });
        }
        // formula bar
        egui::TopBottomPanel::top("sh-formula").exact_height(28.0).frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::symmetric(6, 3))).show(
            ctx,
            |ui| {
                let r = ui.max_rect().expand2(vec2(6.0, 3.0));
                ui.painter().hline(r.x_range(), r.bottom() - 0.5, stroke(1.0, p.hairline));
                ui.horizontal_centered(|ui| {
                    let mut name = ctx.data(|d| d.get_temp::<String>(egui::Id::new("namebox"))).unwrap_or_default();
                    let sel = self.sel();
                    let label = if sel.is_single() || self.wb.sheets[self.s()].merge_at(self.cur) == Some(sel) { self.cur.a1() } else { sel.a1() };
                    let mut label_copy = label.clone();
                    let nb_focused = ui.memory(|m| m.has_focus(egui::Id::new("namebox-edit")));
                    let nb = ui.add(
                        egui::TextEdit::singleline(if nb_focused { &mut name } else { &mut label_copy })
                            .id(egui::Id::new("namebox-edit"))
                            .desired_width(90.0)
                            .font(egui::TextStyle::Monospace),
                    );
                    if nb.gained_focus() {
                        name = label.clone();
                    }
                    if nb.has_focus() {
                        ctx.data_mut(|d| d.insert_temp(egui::Id::new("namebox"), name.clone()));
                    }
                    if nb.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        self.go_to(&name);
                        self.refocus(ctx);
                    }
                    ui.label(egui::RichText::new("fx").italics().color(p.muted));
                    let editing_here = self.edit.as_ref().map(|e| e.sheet == self.s()).unwrap_or(false);
                    let mut shown = if editing_here { String::new() } else { self.wb.input_text(self.s(), self.cur) };
                    let id = egui::Id::new("formula-bar");
                    let text: &mut String = match &mut self.edit {
                        Some(e) if editing_here => &mut e.text,
                        _ => &mut shown,
                    };
                    let resp = ui.add(egui::TextEdit::singleline(text).id(id).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace).lock_focus(true));
                    if resp.gained_focus() && !editing_here {
                        self.begin_edit(None, EditFrom::Bar);
                        if let Some(e) = &mut self.edit {
                            e.focus = false;
                        }
                    }
                    if resp.has_focus() {
                        if let Some(e) = &mut self.edit {
                            e.from = EditFrom::Bar;
                        }
                        if ui.input(|i| i.key_pressed(Key::Enter)) {
                            self.commit_edit();
                            self.move_cur(1, 0, false);
                            self.refocus(ctx);
                        } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                            self.cancel_edit();
                            self.refocus(ctx);
                        } else if ui.input(|i| i.key_pressed(Key::Tab)) {
                            self.commit_edit();
                            self.move_cur(0, 1, false);
                            self.refocus(ctx);
                        }
                    }
                });
            },
        );
        // sheet tabs
        egui::TopBottomPanel::bottom("sh-tabs").exact_height(26.0).frame(egui::Frame::new().fill(p.window).inner_margin(egui::Margin::symmetric(4, 0))).show(
            ctx,
            |ui| {
                let r = ui.max_rect().expand2(vec2(4.0, 0.0));
                ui.painter().hline(r.x_range(), r.top() + 0.5, stroke(1.0, p.hairline));
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if tool(ui, " + ", "Add sheet").clicked() {
                        self.add_sheet();
                    }
                    ui.add_space(4.0);
                    let mut switch = None;
                    let mut action: Option<(usize, u8)> = None;
                    for i in 0..self.wb.sheets.len() {
                        let active = i == self.s();
                        let name = self.wb.sheets[i].name.clone();
                        let g = ui.painter().layout_no_wrap(name.clone(), FontId::proportional(12.5), if active { p.text } else { p.muted });
                        let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 24.0, 24.0), Sense::click());
                        if active {
                            ui.painter().rect_filled(rect, 0.0, p.field);
                            ui.painter().hline(rect.x_range(), rect.bottom() - 1.0, stroke(2.0, p.accent));
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, 0.0, p.hover);
                        }
                        if let Some(tc) = self.wb.sheets[i].tab_color {
                            ui.painter().hline(rect.shrink(4.0).x_range(), rect.top() + 2.0, stroke(2.0, c32(tc)));
                        }
                        ui.painter().vline(rect.right(), rect.y_range().shrink(5.0), stroke(1.0, p.hairline));
                        ui.painter().galley(rect.center() - g.size() / 2.0, g, p.text);
                        if resp.double_clicked() {
                            action = Some((i, 1));
                        } else if resp.clicked() {
                            switch = Some(i);
                        }
                        resp.context_menu(|ui| {
                            for (k, l) in [(1u8, "Rename…"), (2, "Duplicate"), (3, "Delete"), (4, "Move Left"), (5, "Move Right")] {
                                if ui.button(l).clicked() {
                                    action = Some((i, k));
                                    ui.close();
                                }
                            }
                            ui.menu_button("Tab Colour", |ui| {
                                for (c, l) in [
                                    (None, "None"),
                                    (Some(affice_core::Color::rgb(0x2f, 0x5d, 0x8a)), "Blue"),
                                    (Some(affice_core::Color::rgb(0x3d, 0x7a, 0x5a)), "Green"),
                                    (Some(affice_core::Color::rgb(0xa3, 0x3b, 0x3b)), "Red"),
                                    (Some(affice_core::Color::rgb(0x9a, 0x6b, 0x1f)), "Amber"),
                                    (Some(affice_core::Color::rgb(0x6a, 0x4c, 0x93)), "Purple"),
                                ] {
                                    if ui.button(l).clicked() {
                                        self.wb.sheets[i].tab_color = c;
                                        self.dirty = true;
                                        ui.close();
                                    }
                                }
                            });
                        });
                    }
                    if let Some(i) = switch {
                        self.switch_sheet(i);
                    }
                    if let Some((i, k)) = action {
                        match k {
                            1 => self.dialog = Dialog::RenameSheet(i, self.wb.sheets[i].name.clone()),
                            2 => {
                                self.snapshot();
                                let n = affice_sheets::ops::duplicate_sheet(&mut self.wb, i);
                                self.wb.active = n;
                                self.changed();
                            }
                            3 => {
                                if self.wb.sheets.len() > 1 {
                                    self.snapshot();
                                    affice_sheets::ops::delete_sheet(&mut self.wb, i);
                                    self.wb.active = self.wb.active.min(self.wb.sheets.len() - 1);
                                    self.changed();
                                }
                            }
                            4 if i > 0 => {
                                self.snapshot();
                                self.wb.sheets.swap(i, i - 1);
                                self.wb.active = i - 1;
                                self.changed();
                            }
                            5 if i + 1 < self.wb.sheets.len() => {
                                self.snapshot();
                                self.wb.sheets.swap(i, i + 1);
                                self.wb.active = i + 1;
                                self.changed();
                            }
                            _ => {}
                        }
                    }
                });
            },
        );
    }

    fn go_to(&mut self, text: &str) {
        let t = text.trim();
        if let Some(r) = Range::parse(t) {
            self.anchor = r.start();
            self.cur = CellAddr::new(r.r2, r.c2);
            if r.is_single() {
                self.anchor = self.cur;
            }
            self.scroll_to_cur = true;
        } else if let Some(n) = self.wb.names.iter().find(|n| n.name.eq_ignore_ascii_case(t)) {
            let f = n.formula.split('!').last().unwrap_or("").replace('$', "");
            if let Some(r) = Range::parse(&f) {
                self.anchor = r.start();
                self.cur = CellAddr::new(r.r2, r.c2);
                self.scroll_to_cur = true;
            }
        }
    }

    // ------------------------------------------------------------ status

    pub fn status(&self, ui: &mut Ui) {
        let s = self.s();
        let r = self.sel_used();
        ui.label(format!("{} — {}", self.wb.sheets[s].name, if r.is_single() { self.cur.a1() } else { self.sel().a1() }));
        if !r.is_single() && (r.rows() as u64 * r.cols() as u64) < 2_000_000 {
            let sh = &self.wb.sheets[s];
            let mut n = 0usize;
            let mut cnt = 0usize;
            let mut sum = 0.0;
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for (a, c) in &sh.cells {
                if !r.contains(*a) {
                    continue;
                }
                if !c.value.is_empty() {
                    cnt += 1;
                }
                if let Some(v) = c.value.as_num() {
                    n += 1;
                    sum += v;
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            if n > 0 {
                sep(ui);
                let f = |v: f64| affice_sheets::engine::value::format_general(v);
                ui.label(format!("Sum {}   Average {}   Min {}   Max {}   Count {cnt}", f(sum), f(sum / n as f64), f(lo), f(hi)));
            } else if cnt > 0 {
                sep(ui);
                ui.label(format!("Count {cnt}"));
            }
        }
        if !self.message.is_empty() {
            sep(ui);
            ui.colored_label(Color32::from_rgb(0xa3, 0x3b, 0x3b), &self.message);
        }
    }

    // ------------------------------------------------------------ dialogs

    pub fn dialogs(&mut self, ctx: &egui::Context) {
        let mut close = false;
        let mut run: Option<Box<dyn FnOnce(&mut SheetTab)>> = None;
        match &mut self.dialog {
            Dialog::None => {}
            Dialog::RenameSheet(i, name) => {
                let i = *i;
                let ok = modal(ctx, "Rename Sheet", &mut close, |ui| {
                    let r = ui.add(egui::TextEdit::singleline(name).desired_width(240.0));
                    r.request_focus();
                    dialog_buttons(ui, "Rename")
                });
                if ok {
                    let n = name.clone();
                    run = Some(Box::new(move |t| {
                        t.snapshot();
                        if let Err(e) = affice_sheets::ops::rename_sheet(&mut t.wb, i, &n) {
                            t.message = e;
                        }
                        t.changed();
                    }));
                    close = true;
                }
            }
            Dialog::Size { cols, value } => {
                let c = *cols;
                let ok = modal(ctx, if c { "Column Width" } else { "Row Height" }, &mut close, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(if c { "Width" } else { "Height" });
                        widgets::num(ui, value, 2.0..=2000.0, 1.0, " px");
                    });
                    dialog_buttons(ui, "Apply")
                });
                if ok {
                    let v = *value;
                    run = Some(Box::new(move |t| t.set_sizes(c, v)));
                    close = true;
                }
            }
            Dialog::Sort { col, desc, header } => {
                let ok = modal(ctx, "Sort", &mut close, |ui| {
                    egui::Grid::new("sort").num_columns(2).show(ui, |ui| {
                        widgets::row(ui, "Sort by column", |ui| {
                            egui::ComboBox::from_id_salt("sortcol").selected_text(col_name(*col)).show_ui(ui, |ui| {
                                for c in 0..40 {
                                    ui.selectable_value(col, c, col_name(c));
                                }
                            });
                        });
                        widgets::row(ui, "Order", |ui| {
                            ui.radio_value(desc, false, "A to Z / smallest first");
                            ui.radio_value(desc, true, "Z to A / largest first");
                        });
                        widgets::row(ui, "", |ui| {
                            ui.checkbox(header, "First row is a header");
                        });
                    });
                    dialog_buttons(ui, "Sort")
                });
                if ok {
                    let (c, d, h) = (*col, *desc, *header);
                    run = Some(Box::new(move |t| {
                        let s = t.s();
                        let mut r = t.sel_used();
                        if r.is_single() {
                            r = affice_sheets::ops::current_region(&t.wb, s, t.cur);
                        }
                        t.snapshot();
                        affice_sheets::ops::sort(&mut t.wb, s, r, &[(c.clamp(r.c1, r.c2), d)], h);
                        t.changed();
                    }));
                    close = true;
                }
            }
            Dialog::Chart { idx, kind, title, source, rows } => {
                let idx = *idx;
                let ok = modal(ctx, if idx.is_some() { "Edit Chart" } else { "Insert Chart" }, &mut close, |ui| {
                    egui::Grid::new("chart").num_columns(2).show(ui, |ui| {
                        widgets::row(ui, "Type", |ui| {
                            for k in ChartKind::ALL {
                                ui.radio_value(kind, k, k.label());
                            }
                        });
                        widgets::row(ui, "Data", |ui| {
                            ui.add(egui::TextEdit::singleline(source).desired_width(140.0));
                        });
                        widgets::row(ui, "Series in", |ui| {
                            ui.radio_value(rows, false, "Columns");
                            ui.radio_value(rows, true, "Rows");
                        });
                        widgets::row(ui, "Title", |ui| {
                            ui.add(egui::TextEdit::singleline(title).desired_width(240.0));
                        });
                    });
                    dialog_buttons(ui, "OK")
                });
                if ok {
                    if let Some(src) = Range::parse(source.trim()) {
                        let (k, t, r) = (*kind, title.clone(), *rows);
                        run = Some(Box::new(move |tab| match idx {
                            Some(i) => {
                                tab.snapshot();
                                let s = tab.s();
                                if let Some(c) = tab.wb.sheets[s].charts.get_mut(i) {
                                    c.kind = k;
                                    c.title = t;
                                    c.source = src;
                                    c.series_in_rows = r;
                                }
                                tab.dirty = true;
                            }
                            None => tab.add_chart(k, src, t, r),
                        }));
                        close = true;
                    }
                }
            }
            Dialog::Cond { range, rule, a, b, fill } => {
                const RULES: [&str; 9] =
                    ["Greater than", "Less than", "Between", "Equal to", "Text contains", "Duplicate values", "Colour scale", "Data bar", "Formula is true"];
                let ok = modal(ctx, "Conditional Formatting", &mut close, |ui| {
                    egui::Grid::new("cond").num_columns(2).show(ui, |ui| {
                        widgets::row(ui, "Range", |ui| {
                            ui.add(egui::TextEdit::singleline(range).desired_width(140.0));
                        });
                        widgets::row(ui, "Rule", |ui| {
                            egui::ComboBox::from_id_salt("condrule").selected_text(RULES[*rule]).show_ui(ui, |ui| {
                                for (i, r) in RULES.iter().enumerate() {
                                    ui.selectable_value(rule, i, *r);
                                }
                            });
                        });
                        if matches!(*rule, 0..=4 | 8) {
                            widgets::row(ui, "Value", |ui| {
                                ui.add(egui::TextEdit::singleline(a).desired_width(120.0));
                                if *rule == 2 {
                                    ui.label("and");
                                    ui.add(egui::TextEdit::singleline(b).desired_width(120.0));
                                }
                            });
                        }
                        if *rule != 6 {
                            widgets::row(ui, "Colour", |ui| {
                                if let Some(c) = widgets::color_pick(ui, "condfill", "Fill", *fill, false, "") {
                                    *fill = c;
                                }
                            });
                        }
                    });
                    dialog_buttons(ui, "Add")
                });
                if ok {
                    if let Some(r) = Range::parse(range.trim()) {
                        let num = |s: &str| s.trim().parse::<f64>().unwrap_or(0.0);
                        let red = affice_core::Color::rgb(0xf8, 0x69, 0x6b);
                        let green = affice_core::Color::rgb(0x63, 0xbe, 0x7b);
                        let rl = match *rule {
                            0 => CondRule::Greater(num(a)),
                            1 => CondRule::Less(num(a)),
                            2 => CondRule::Between(num(a), num(b)),
                            3 => CondRule::Equal(a.clone()),
                            4 => CondRule::Contains(a.clone()),
                            5 => CondRule::Duplicate,
                            6 => CondRule::Scale(red, green),
                            7 => CondRule::DataBar(fill.unwrap_or(affice_core::Color::rgb(0x2f, 0x5d, 0x8a))),
                            _ => CondRule::Formula(a.trim_start_matches('=').to_string()),
                        };
                        let f = if matches!(*rule, 6 | 7) { None } else { *fill };
                        run = Some(Box::new(move |t| {
                            t.snapshot();
                            let s = t.s();
                            t.wb.sheets[s].cond_formats.push(CondFormat { range: r, rule: rl, fill: f, color: None, bold: false });
                            t.dirty = true;
                        }));
                        close = true;
                    }
                }
            }
            Dialog::Functions(q) => {
                let mut insert = None;
                modal(ctx, "Functions", &mut close, |ui| {
                    ui.add(egui::TextEdit::singleline(q).hint_text("Search").desired_width(320.0));
                    let ql = q.to_uppercase();
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        egui::Grid::new("fns").num_columns(2).striped(true).show(ui, |ui| {
                            for (name, cat) in affice_sheets::functions::catalog() {
                                if !ql.is_empty() && !name.contains(&ql) {
                                    continue;
                                }
                                if ui.link(egui::RichText::new(name).monospace()).clicked() {
                                    insert = Some(name.to_string());
                                }
                                ui.label(egui::RichText::new(cat).color(pal(ui.ctx()).muted));
                                ui.end_row();
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.button("Close").clicked()).inner
                })
                .then(|| close = true);
                if let Some(n) = insert {
                    run = Some(Box::new(move |t| t.begin_edit(Some(format!("={n}(")), EditFrom::Cell)));
                    close = true;
                }
            }
            Dialog::Note(text) => {
                let ok = modal(ctx, "Note", &mut close, |ui| {
                    ui.add(egui::TextEdit::multiline(text).desired_width(300.0).desired_rows(4));
                    dialog_buttons(ui, "Save")
                });
                if ok {
                    let t = text.clone();
                    run = Some(Box::new(move |tab| {
                        tab.snapshot();
                        let s = tab.s();
                        let a = tab.cur;
                        let c = tab.wb.sheets[s].cells.entry(a).or_default();
                        c.note = if t.trim().is_empty() { None } else { Some(t) };
                        tab.dirty = true;
                    }));
                    close = true;
                }
            }
            Dialog::GoTo(text) => {
                let ok = modal(ctx, "Go To", &mut close, |ui| {
                    ui.label("Cell, range or name");
                    ui.add(egui::TextEdit::singleline(text).desired_width(200.0)).request_focus();
                    dialog_buttons(ui, "Go")
                });
                if ok {
                    let t = text.clone();
                    run = Some(Box::new(move |tab| tab.go_to(&t)));
                    close = true;
                }
            }
        }
        if close {
            self.dialog = Dialog::None;
            self.refocus(ctx);
        }
        if let Some(f) = run {
            f(self);
        }
    }

    // ------------------------------------------------------------ the grid

    pub fn central(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let s = self.s();
        let z = self.zoom;
        let (used_r, used_c) = self.wb.sheets[s].used_bounds().unwrap_or((0, 0));
        self.extent.0 = self.extent.0.max(used_r + 100).max(self.cur.row + 50).min(MAX_ROWS);
        self.extent.1 = self.extent.1.max(used_c + 10).max(self.cur.col + 10).min(MAX_COLS);
        let hh = 22.0 * z;
        let digits = format!("{}", self.extent.0).len().max(3) as f32;
        let hw = (digits * 8.0 + 14.0) * z;
        let total_w = hw + self.cols_axis().pos(self.extent.1) * z;
        let total_h = hh + self.rows_axis().pos(self.extent.0) * z;
        let id = egui::Id::new("sheet-grid");
        let mut scroll_to: Option<Rect> = None;
        egui::ScrollArea::both().id_salt(("sheet-scroll", s)).auto_shrink([false, false]).show_viewport(ui, |ui, vp| {
            let (rect, _) = ui.allocate_exact_size(vec2(total_w.max(ui.available_width()), total_h.max(ui.available_height())), Sense::hover());
            let resp = ui.interact(rect, id, Sense::click_and_drag());
            if self.focus_next {
                resp.request_focus();
                self.focus_next = false;
            }
            let sh = &self.wb.sheets[s];
            let (fr, fc) = sh.freeze;
            let cols = self.cols_axis();
            let rows = self.rows_axis();
            let g = Geo { origin: rect.min, vp, z, hw, hh, fr, fc, fw: cols.pos(fc) * z, fh: rows.pos(fr) * z };
            // grow the virtual extent while scrolling
            let last_vis_row = rows.at((vp.bottom() - hh) / z, MAX_ROWS);
            let last_vis_col = cols.at((vp.right() - hw) / z, MAX_COLS);
            let grow = (last_vis_row + 60 > self.extent.0, last_vis_col + 5 > self.extent.1);
            let painter = ui.painter_at(g.screen());
            painter.rect_filled(g.screen(), 0.0, Color32::WHITE);
            let cache = CondCache { stats: sh.cond_formats.iter().map(|cf| cond_stats(sh, cf)).collect() };
            let first_r = rows.at((vp.top() + g.fh) / z, MAX_ROWS).max(fr);
            let first_c = cols.at((vp.left() + g.fw) / z, MAX_COLS).max(fc);
            let last_r = last_vis_row.min(MAX_ROWS - 1);
            let last_c = last_vis_col.min(MAX_COLS - 1);
            let area = g.cells_area();
            let main_clip = Rect::from_min_max(pos2(area.left() + g.fw, area.top() + g.fh), area.max);
            self.paint_region(&painter.with_clip_rect(main_clip), &g, &cols, &rows, first_r..=last_r, first_c..=last_c, &cache, p.grid);
            if fr > 0 {
                let clip = Rect::from_min_max(pos2(area.left() + g.fw, area.top()), pos2(area.right(), area.top() + g.fh));
                self.paint_region(&painter.with_clip_rect(clip), &g, &cols, &rows, 0..=fr - 1, first_c..=last_c, &cache, p.grid);
            }
            if fc > 0 {
                let clip = Rect::from_min_max(pos2(area.left(), area.top() + g.fh), pos2(area.left() + g.fw, area.bottom()));
                self.paint_region(&painter.with_clip_rect(clip), &g, &cols, &rows, first_r..=last_r, 0..=fc - 1, &cache, p.grid);
            }
            if fr > 0 && fc > 0 {
                let clip = Rect::from_min_size(area.min, vec2(g.fw, g.fh));
                self.paint_region(&painter.with_clip_rect(clip), &g, &cols, &rows, 0..=fr - 1, 0..=fc - 1, &cache, p.grid);
            }
            // charts
            for (i, ch) in sh.charts.iter().enumerate() {
                let r = Rect::from_min_size(pos2(rect.left() + hw + ch.x * z, rect.top() + hh + ch.y * z), vec2(ch.w * z, ch.h * z));
                if !r.intersects(g.screen()) {
                    continue;
                }
                let cp = painter.with_clip_rect(main_clip);
                cp.rect_filled(r, 0.0, Color32::WHITE);
                cp.rect_stroke(r, 0.0, stroke(1.0, if self.selected_chart == Some(i) { p.accent } else { Color32::from_gray(190) }), egui::StrokeKind::Inside);
                let (cats, series) = chart_data(&self.wb, s, ch.source, ch.series_in_rows);
                let chart = charts::Chart {
                    kind: chart_kind(ch.kind),
                    title: &ch.title,
                    categories: &cats,
                    series: &series,
                    legend: series.len() > 1 || ch.kind == ChartKind::Pie,
                    colors: &charts::DEFAULT_COLORS,
                    text: Color32::from_gray(60),
                    grid: Color32::from_gray(225),
                    background: None,
                };
                charts::paint(&cp, r, &chart, z);
                if self.selected_chart == Some(i) {
                    cp.rect_filled(Rect::from_center_size(r.right_bottom(), vec2(8.0, 8.0)), 0.0, p.accent);
                }
            }
            // frozen separators
            if fr > 0 {
                painter.hline(area.x_range(), area.top() + g.fh, stroke(1.0, Color32::from_gray(150)));
            }
            if fc > 0 {
                painter.vline(area.left() + g.fw, area.y_range(), stroke(1.0, Color32::from_gray(150)));
            }
            // selection
            let sel = self.sel();
            let sel_rect = g.rect(&cols, &rows, sel).intersect(area.expand(2.0));
            let cur_range = sh.merge_at(self.cur).unwrap_or(Range::cell(self.cur));
            let cur_rect = g.rect(&cols, &rows, cur_range);
            let sp = painter.with_clip_rect(area);
            if !sel.is_single() && sel != cur_range {
                sp.rect_filled(sel_rect, 0.0, Color32::from_rgba_unmultiplied(0x2f, 0x5d, 0x8a, 28));
                sp.rect_filled(cur_rect.shrink(1.0), 0.0, Color32::WHITE.gamma_multiply(0.0));
            }
            sp.rect_stroke(sel_rect, 0.0, stroke(2.0, p.accent), egui::StrokeKind::Middle);
            if !sel.is_single() {
                sp.rect_stroke(cur_rect.shrink(1.0), 0.0, stroke(1.0, p.accent), egui::StrokeKind::Inside);
            }
            let handle = Rect::from_center_size(sel_rect.right_bottom(), vec2(6.0, 6.0));
            sp.rect_filled(handle.expand(1.0), 0.0, Color32::WHITE);
            sp.rect_filled(handle, 0.0, p.accent);
            if let Some(t) = self.fill_target {
                sp.rect_stroke(g.rect(&cols, &rows, t), 0.0, stroke(1.0, Color32::from_gray(90)), egui::StrokeKind::Middle);
            }
            if let Some((_, _, src, _)) = &self.clip {
                let r = g.rect(&cols, &rows, *src);
                let t = ctx.input(|i| i.time) as f32;
                dashed_rect(&sp, r, p.accent, t);
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
            // headers
            let screen = g.screen();
            let ch_rect = Rect::from_min_max(pos2(screen.left() + hw, screen.top()), pos2(screen.right(), screen.top() + hh));
            let rh_rect = Rect::from_min_max(pos2(screen.left(), screen.top() + hh), pos2(screen.left() + hw, screen.bottom()));
            painter.rect_filled(ch_rect, 0.0, p.header);
            painter.rect_filled(rh_rect, 0.0, p.header);
            let hfont = FontId::proportional(11.5 * z.max(0.8));
            let mut col_list: Vec<u32> = (0..fc).collect();
            col_list.extend(first_c..=last_c);
            for c in col_list {
                let x0 = g.x(&cols, c);
                let w = cols.size(c) * z;
                if w <= 0.0 {
                    continue;
                }
                let r = Rect::from_min_size(pos2(x0, ch_rect.top()), vec2(w, hh));
                let cp = painter.with_clip_rect(if c < fc {
                    Rect::from_min_max(ch_rect.min, pos2(ch_rect.left() + g.fw, ch_rect.bottom()))
                } else {
                    Rect::from_min_max(pos2(ch_rect.left() + g.fw, ch_rect.top()), ch_rect.max)
                });
                let active = c >= sel.c1 && c <= sel.c2;
                if active {
                    cp.rect_filled(r, 0.0, p.header_active);
                }
                cp.vline(r.right() - 0.5, r.y_range(), stroke(1.0, p.hairline));
                cp.text(r.center(), Align2::CENTER_CENTER, col_name(c), hfont.clone(), if active { p.text } else { p.muted });
            }
            let mut row_list: Vec<u32> = (0..fr).collect();
            row_list.extend(first_r..=last_r);
            for r in row_list {
                let y0 = g.y(&rows, r);
                let h = rows.size(r) * z;
                if h <= 0.0 {
                    continue;
                }
                let rr = Rect::from_min_size(pos2(rh_rect.left(), y0), vec2(hw, h));
                let cp = painter.with_clip_rect(if r < fr {
                    Rect::from_min_max(rh_rect.min, pos2(rh_rect.right(), rh_rect.top() + g.fh))
                } else {
                    Rect::from_min_max(pos2(rh_rect.left(), rh_rect.top() + g.fh), rh_rect.max)
                });
                let active = r >= sel.r1 && r <= sel.r2;
                if active {
                    cp.rect_filled(rr, 0.0, p.header_active);
                }
                cp.hline(rr.x_range(), rr.bottom() - 0.5, stroke(1.0, p.hairline));
                cp.text(rr.center(), Align2::CENTER_CENTER, format!("{}", r + 1), hfont.clone(), if active { p.text } else { p.muted });
            }
            painter.hline(screen.x_range(), screen.top() + hh - 0.5, stroke(1.0, p.strong_line));
            painter.vline(screen.left() + hw - 0.5, screen.y_range(), stroke(1.0, p.strong_line));
            let corner = Rect::from_min_size(screen.min, vec2(hw, hh));
            painter.rect_filled(corner, 0.0, p.header);
            painter.rect_stroke(corner, 0.0, stroke(1.0, p.strong_line), egui::StrokeKind::Inside);

            // scroll the current cell into view
            if self.scroll_to_cur {
                let r = cur_rect;
                let visible_main = main_clip;
                let mut target = None;
                if self.cur.row >= fr && (r.top() < visible_main.top() || r.bottom() > visible_main.bottom()) {
                    target = Some(r);
                }
                if self.cur.col >= fc && (r.left() < visible_main.left() || r.right() > visible_main.right()) {
                    target = Some(r);
                }
                if let Some(t) = target {
                    // account for the sticky headers and frozen panes
                    scroll_to = Some(Rect::from_min_max(t.min - vec2(hw + g.fw, hh + g.fh), t.max + vec2(4.0, 4.0)));
                }
                self.scroll_to_cur = false;
            }

            let geo_handle = handle;
            self.grid_pointer(ui, &resp, &g, rect, ch_rect, rh_rect, corner, geo_handle);
            self.cell_editor(ui, &g);
            if resp.has_focus() {
                ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
                if self.edit.is_none() {
                    let page = ((vp.height() - hh) / (21.0 * z)).max(1.0) as i64;
                    self.grid_keys(ui, page);
                }
            }
            if grow.0 {
                self.extent.0 = (self.extent.0 + 200).min(MAX_ROWS);
            }
            if grow.1 {
                self.extent.1 = (self.extent.1 + 10).min(MAX_COLS);
            }
            if let Some(t) = scroll_to {
                ui.scroll_to_rect(t, None);
            }
            resp.context_menu(|ui| self.context_menu(ui));
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_region(
        &self,
        painter: &egui::Painter,
        g: &Geo,
        cols: &AxisSizes,
        rows: &AxisSizes,
        rr: std::ops::RangeInclusive<u32>,
        cc: std::ops::RangeInclusive<u32>,
        cache: &CondCache,
        grid: Color32,
    ) {
        let s = self.s();
        let sh = &self.wb.sheets[s];
        let z = g.z;
        let clip = painter.clip_rect();
        let (r0, r1) = (*rr.start(), *rr.end());
        let (c0, c1) = (*cc.start(), *cc.end());
        if r0 > r1 || c0 > c1 {
            return;
        }
        // backgrounds
        for r in r0..=r1 {
            let h = rows.size(r) * z;
            if h <= 0.0 {
                continue;
            }
            let y = g.y(rows, r);
            for c in c0..=c1 {
                let w = cols.size(c) * z;
                if w <= 0.0 {
                    continue;
                }
                let a = CellAddr::new(r, c);
                let st = self.wb.cell_style(s, a);
                let (cf_fill, _, _, bar) = if sh.cond_formats.is_empty() { (None, None, false, None) } else { cond_apply(sh, cache, a) };
                let fill = cf_fill.or(st.fill.map(c32));
                let x = g.x(cols, c);
                let cell = Rect::from_min_size(pos2(x, y), vec2(w, h));
                if let Some(f) = fill {
                    painter.rect_filled(cell, 0.0, f);
                }
                if let Some((t, col)) = bar {
                    painter.rect_filled(Rect::from_min_size(cell.min + vec2(2.0, 3.0), vec2((w - 4.0) * t, h - 6.0)), 0.0, col.gamma_multiply(0.55));
                }
            }
        }
        // grid lines
        if !sh.hide_grid {
            for c in c0..=c1 + 1 {
                let x = g.x(cols, c) - 0.5;
                painter.vline(x, clip.y_range(), stroke(1.0, grid));
            }
            for r in r0..=r1 + 1 {
                let y = g.y(rows, r) - 0.5;
                painter.hline(clip.x_range(), y, stroke(1.0, grid));
            }
        }
        // merged cells cover the lines inside them
        let view = Range::new(r0, c0, r1, c1);
        for m in sh.merges.iter().filter(|m| m.intersects(&view)) {
            let rect = g.rect(cols, rows, *m).shrink(0.5);
            let st = self.wb.cell_style(s, m.start());
            painter.rect_filled(rect, 0.0, st.fill.map(c32).unwrap_or(Color32::WHITE));
        }
        // text and borders
        let mut drawn_merges = std::collections::HashSet::new();
        for r in r0..=r1 {
            let h = rows.size(r) * z;
            if h <= 0.0 {
                continue;
            }
            for c in c0..=c1 {
                if cols.size(c) <= 0.0 {
                    continue;
                }
                let mut a = CellAddr::new(r, c);
                let mut range = Range::cell(a);
                if let Some(m) = sh.merge_at(a) {
                    if !drawn_merges.insert((m.r1, m.c1)) {
                        continue;
                    }
                    a = m.start();
                    range = m;
                }
                let st = self.wb.cell_style(s, a);
                let rect = g.rect(cols, rows, range);
                for (i, b) in st.borders.iter().enumerate() {
                    if let Some(b) = b {
                        let sk = border_stroke(b, z);
                        match i {
                            0 => painter.hline(rect.x_range(), rect.top(), sk),
                            1 => painter.vline(rect.right(), rect.y_range(), sk),
                            2 => painter.hline(rect.x_range(), rect.bottom(), sk),
                            _ => painter.vline(rect.left(), rect.y_range(), sk),
                        };
                    }
                }
                let v = sh.value(a);
                if v.is_empty() {
                    continue;
                }
                if self.edit.as_ref().map(|e| e.at == a && e.sheet == s && e.from == EditFrom::Cell).unwrap_or(false) {
                    continue;
                }
                let disp = self.wb.display(s, a);
                let (_, cf_color, cf_bold, _) = if sh.cond_formats.is_empty() { (None, None, false, None) } else { cond_apply(sh, cache, a) };
                let size = st.font_size() * PT * z;
                let (fam, synth) = family(st.font.as_deref().unwrap_or("Carlito"), st.bold || cf_bold, st.italic);
                let color = cf_color.or(disp.color.map(c32)).or(st.color.map(c32)).unwrap_or(Color32::from_gray(20));
                let is_num = matches!(v, CellValue::Num(_));
                let align = match st.h_align {
                    HAlign::General => {
                        if is_num {
                            HAlign::Right
                        } else if matches!(v, CellValue::Bool(_) | CellValue::Err(_)) {
                            HAlign::Center
                        } else {
                            HAlign::Left
                        }
                    }
                    a => a,
                };
                let pad = 3.0 * z + st.indent as f32 * 8.0 * z;
                let inner_w = (rect.width() - pad * 2.0).max(1.0);
                let mut job = egui::text::LayoutJob::default();
                let fmt = egui::TextFormat {
                    font_id: FontId::new(size.max(1.0), fam),
                    color,
                    italics: synth,
                    underline: if st.underline { stroke(1.0, color) } else { egui::Stroke::NONE },
                    strikethrough: if st.strike { stroke(1.0, color) } else { egui::Stroke::NONE },
                    ..Default::default()
                };
                let mut text = disp.text.clone();
                job.append(&text, 0.0, fmt.clone());
                if st.wrap {
                    job.wrap.max_width = inner_w;
                    job.halign = match align {
                        HAlign::Center => egui::Align::Center,
                        HAlign::Right => egui::Align::RIGHT,
                        _ => egui::Align::LEFT,
                    };
                }
                let mut galley = painter.layout_job(job);
                if is_num && !st.wrap && galley.size().x > inner_w + 1.0 {
                    let n = ((inner_w / (size * 0.55)).floor() as usize).max(1);
                    text = "#".repeat(n);
                    let mut j = egui::text::LayoutJob::default();
                    j.append(&text, 0.0, fmt);
                    galley = painter.layout_job(j);
                }
                // text may spill into empty neighbours on the right (or left for right-aligned)
                let mut clip_r = rect;
                if !st.wrap && !is_num && galley.size().x > inner_w && range.is_single() {
                    let mut cx = c + 1;
                    let mut right = rect.right();
                    while right < rect.left() + galley.size().x + pad * 2.0 && cx < c + 30 {
                        let n = CellAddr::new(r, cx);
                        if !sh.value(n).is_empty() || sh.merge_at(n).is_some() {
                            break;
                        }
                        right += cols.size(cx) * z;
                        cx += 1;
                    }
                    clip_r.max.x = right;
                }
                let gs = galley.size();
                let x = if st.wrap {
                    match align {
                        HAlign::Center => rect.center().x,
                        HAlign::Right => rect.right() - pad,
                        _ => rect.left() + pad,
                    }
                } else {
                    match align {
                        HAlign::Center => rect.center().x - gs.x / 2.0,
                        HAlign::Right => rect.right() - pad - gs.x,
                        _ => rect.left() + pad,
                    }
                };
                let y = match st.v_align {
                    VAlign::Top => rect.top() + 2.0 * z,
                    VAlign::Middle => rect.center().y - gs.y / 2.0,
                    VAlign::Bottom => rect.bottom() - gs.y - 2.0 * z,
                };
                let y = if gs.y > rect.height() && !st.wrap { rect.center().y - gs.y / 2.0 } else { y };
                let cp = painter.with_clip_rect(clip_r.intersect(clip));
                cp.galley(pos2(x, y), galley, color);
                let note = sh.get(a).map(|c| c.note.is_some()).unwrap_or(false);
                if note {
                    let tr = rect.right_top();
                    cp.add(egui::Shape::convex_polygon(
                        vec![tr, tr + vec2(0.0, 6.0), tr - vec2(6.0, 0.0)],
                        Color32::from_rgb(0xc0, 0x63, 0x2b),
                        egui::Stroke::NONE,
                    ));
                }
            }
        }
        // notes on empty cells too
        for (a, cell) in sh.cells.iter() {
            if cell.note.is_some() && cell.value.is_empty() && a.row >= r0 && a.row <= r1 && a.col >= c0 && a.col <= c1 {
                let rect = g.rect(cols, rows, Range::cell(*a));
                let tr = rect.right_top();
                painter.add(egui::Shape::convex_polygon(
                    vec![tr, tr + vec2(0.0, 6.0), tr - vec2(6.0, 0.0)],
                    Color32::from_rgb(0xc0, 0x63, 0x2b),
                    egui::Stroke::NONE,
                ));
            }
        }
    }

    fn insertable_ref(&self) -> bool {
        match &self.edit {
            Some(e) if e.text.starts_with('=') => {
                let t = e.text.trim_end();
                t.ends_with(['(', '=', ',', '+', '-', '*', '/', '^', '&', '<', '>', ':', ';']) || t == "="
            }
            _ => false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn grid_pointer(&mut self, ui: &mut Ui, resp: &egui::Response, g: &Geo, rect: Rect, ch_rect: Rect, rh_rect: Rect, corner: Rect, handle: Rect) {
        let ctx = ui.ctx().clone();
        let Some(pos) = resp.interact_pointer_pos().or(resp.hover_pos()) else { return };
        let s = self.s();
        let z = g.z;
        let (cols_hit, rows_hit, near_col_edge, near_row_edge) = {
            let cols = self.cols_axis();
            let rows = self.rows_axis();
            let c = g.col_at(&cols, pos.x);
            let r = g.row_at(&rows, pos.y);
            let ce = {
                let right = g.x(&cols, c) + cols.size(c) * z;
                let left = g.x(&cols, c);
                if (pos.x - right).abs() < 4.0 {
                    Some(c)
                } else if (pos.x - left).abs() < 4.0 && c > 0 {
                    Some(c - 1)
                } else {
                    None
                }
            };
            let re = {
                let bottom = g.y(&rows, r) + rows.size(r) * z;
                let top = g.y(&rows, r);
                if (pos.y - bottom).abs() < 3.0 {
                    Some(r)
                } else if (pos.y - top).abs() < 3.0 && r > 0 {
                    Some(r - 1)
                } else {
                    None
                }
            };
            (c, r, ce, re)
        };
        let in_ch = ch_rect.contains(pos);
        let in_rh = rh_rect.contains(pos);
        let in_corner = corner.contains(pos);
        let on_handle = handle.expand(3.0).contains(pos);
        // chart under pointer
        let chart_hit = {
            let sh = &self.wb.sheets[s];
            sh.charts.iter().enumerate().rev().find_map(|(i, ch)| {
                let r = Rect::from_min_size(pos2(rect.left() + g.hw + ch.x * z, rect.top() + g.hh + ch.y * z), vec2(ch.w * z, ch.h * z));
                if r.contains(pos) && !in_ch && !in_rh {
                    let corner = Rect::from_center_size(r.right_bottom(), vec2(12.0, 12.0)).contains(pos);
                    Some((i, r, corner))
                } else {
                    None
                }
            })
        };
        // cursor
        if self.drag == Drag::None {
            if in_ch && near_col_edge.is_some() {
                ctx.set_cursor_icon(CursorIcon::ResizeColumn);
            } else if in_rh && near_row_edge.is_some() {
                ctx.set_cursor_icon(CursorIcon::ResizeRow);
            } else if on_handle {
                ctx.set_cursor_icon(CursorIcon::Crosshair);
            } else if let Some((_, _, corner)) = chart_hit {
                ctx.set_cursor_icon(if corner { CursorIcon::ResizeNwSe } else { CursorIcon::Move });
            } else if resp.hovered() && !in_ch && !in_rh {
                ctx.set_cursor_icon(CursorIcon::Cell);
            }
        }
        let shift = ctx.input(|i| i.modifiers.shift);
        // press and release can land in one frame, so test the press event rather than press_origin
        let pressed = ctx.input(|i| i.pointer.primary_pressed()) && (resp.hovered() || resp.is_pointer_button_down_on());
        if pressed {
            resp.request_focus();
            let cell = CellAddr::new(rows_hit, cols_hit);
            if in_corner {
                self.commit_edit();
                self.anchor = CellAddr::new(0, 0);
                self.cur = CellAddr::new(MAX_ROWS - 1, MAX_COLS - 1);
                self.drag = Drag::None;
            } else if in_ch {
                if let Some(c) = near_col_edge {
                    let w = self.cols_axis().size(c);
                    self.snapshot();
                    self.drag = Drag::ResizeCol(c, w, pos.x);
                } else {
                    self.commit_edit();
                    if shift {
                        self.anchor = CellAddr::new(0, self.anchor.col);
                    } else {
                        self.anchor = CellAddr::new(0, cols_hit);
                    }
                    self.cur = CellAddr::new(MAX_ROWS - 1, cols_hit);
                    self.drag = Drag::Cols(self.anchor.col);
                }
            } else if in_rh {
                if let Some(r) = near_row_edge {
                    let h = self.rows_axis().size(r);
                    self.snapshot();
                    self.drag = Drag::ResizeRow(r, h, pos.y);
                } else {
                    self.commit_edit();
                    if shift {
                        self.anchor = CellAddr::new(self.anchor.row, 0);
                    } else {
                        self.anchor = CellAddr::new(rows_hit, 0);
                    }
                    self.cur = CellAddr::new(rows_hit, MAX_COLS - 1);
                    self.drag = Drag::Rows(self.anchor.row);
                }
            } else if on_handle && self.edit.is_none() {
                self.drag = Drag::Fill(self.sel());
            } else if let Some((i, r, corner)) = chart_hit {
                self.commit_edit();
                self.selected_chart = Some(i);
                self.snapshot();
                self.drag = if corner { Drag::ChartResize(i) } else { Drag::Chart(i, pos.x - r.left(), pos.y - r.top()) };
            } else if self.insertable_ref() {
                let e = self.edit.as_mut().unwrap();
                let at = e.text.len();
                e.text.push_str(&cell.a1());
                let end = e.text.len();
                e.focus = true;
                self.drag = Drag::Ref(cell, at, end);
            } else {
                self.commit_edit();
                self.selected_chart = None;
                if shift {
                    self.cur = cell;
                } else {
                    self.cur = cell;
                    self.anchor = cell;
                }
                self.drag = Drag::Cells;
            }
        }
        if resp.dragged() {
            match self.drag {
                Drag::Cells => {
                    self.cur = CellAddr::new(rows_hit, cols_hit);
                    self.autoscroll(ui, pos, g);
                }
                Drag::Cols(_) => self.cur = CellAddr::new(MAX_ROWS - 1, cols_hit),
                Drag::Rows(_) => self.cur = CellAddr::new(rows_hit, MAX_COLS - 1),
                Drag::ResizeCol(c, w0, x0) => {
                    let w = (w0 + (pos.x - x0) / z).max(4.0);
                    let sel = self.sel();
                    let sh = &mut self.wb.sheets[s];
                    if sel.r1 == 0 && sel.r2 == MAX_ROWS - 1 && c >= sel.c1 && c <= sel.c2 {
                        for cc in sel.c1..=sel.c2.min(sel.c1 + 500) {
                            sh.col_widths.insert(cc, w);
                        }
                    } else {
                        sh.col_widths.insert(c, w);
                    }
                    self.dirty = true;
                    ctx.set_cursor_icon(CursorIcon::ResizeColumn);
                }
                Drag::ResizeRow(r, h0, y0) => {
                    let h = (h0 + (pos.y - y0) / z).max(4.0);
                    self.wb.sheets[s].row_heights.insert(r, h);
                    self.dirty = true;
                    ctx.set_cursor_icon(CursorIcon::ResizeRow);
                }
                Drag::Fill(src) => {
                    let r = rows_hit;
                    let c = cols_hit;
                    let down = r as i64 - src.r2 as i64;
                    let up = src.r1 as i64 - r as i64;
                    let right = c as i64 - src.c2 as i64;
                    let left = src.c1 as i64 - c as i64;
                    let best = [down, up, right, left].into_iter().enumerate().max_by_key(|(_, v)| *v).unwrap();
                    self.fill_target = if best.1 <= 0 {
                        None
                    } else {
                        Some(match best.0 {
                            0 => Range::new(src.r1, src.c1, r, src.c2),
                            1 => Range::new(r, src.c1, src.r2, src.c2),
                            2 => Range::new(src.r1, src.c1, src.r2, c),
                            _ => Range::new(src.r1, c, src.r2, src.c2),
                        })
                    };
                    self.autoscroll(ui, pos, g);
                }
                Drag::Chart(i, dx, dy) => {
                    if let Some(ch) = self.wb.sheets[s].charts.get_mut(i) {
                        ch.x = ((pos.x - dx - rect.left() - g.hw) / z).max(0.0);
                        ch.y = ((pos.y - dy - rect.top() - g.hh) / z).max(0.0);
                        self.dirty = true;
                    }
                }
                Drag::ChartResize(i) => {
                    if let Some(ch) = self.wb.sheets[s].charts.get_mut(i) {
                        ch.w = ((pos.x - rect.left() - g.hw) / z - ch.x).max(120.0);
                        ch.h = ((pos.y - rect.top() - g.hh) / z - ch.y).max(80.0);
                        self.dirty = true;
                    }
                }
                Drag::Ref(start, at, end) => {
                    let cell = CellAddr::new(rows_hit, cols_hit);
                    let text = if cell == start { start.a1() } else { Range::from_corners(start, cell).a1() };
                    if let Some(e) = &mut self.edit {
                        if end <= e.text.len() {
                            e.text.replace_range(at..end, &text);
                            self.drag = Drag::Ref(start, at, at + text.len());
                        }
                    }
                }
                Drag::None => {}
            }
        }
        if resp.drag_stopped() || (self.drag != Drag::None && !ctx.input(|i| i.pointer.primary_down())) {
            if let Drag::Fill(src) = self.drag {
                if let Some(t) = self.fill_target.take() {
                    self.snapshot();
                    affice_sheets::ops::fill(&mut self.wb, s, src, t);
                    self.anchor = t.start();
                    self.cur = CellAddr::new(t.r2, t.c2);
                    self.changed();
                }
            }
            if let Drag::Ref(..) = self.drag {
                if let Some(e) = &mut self.edit {
                    e.focus = true;
                }
            }
            self.drag = Drag::None;
        }
        if resp.double_clicked() {
            if in_ch {
                if let Some(c) = near_col_edge {
                    self.autofit(c);
                }
            } else if let Some((i, _, _)) = chart_hit {
                self.open_chart_dialog(Some(i));
            } else if !in_rh && !in_corner {
                self.begin_edit(None, EditFrom::Cell);
            }
        }
    }

    fn autoscroll(&self, ui: &Ui, pos: Pos2, g: &Geo) {
        let area = g.cells_area();
        let mut d = vec2(0.0, 0.0);
        if pos.y > area.bottom() - 10.0 {
            d.y = -20.0;
        } else if pos.y < area.top() + g.fh + 4.0 && g.vp.top() > 0.0 {
            d.y = 20.0;
        }
        if pos.x > area.right() - 10.0 {
            d.x = -30.0;
        } else if pos.x < area.left() + g.fw + 4.0 && g.vp.left() > 0.0 {
            d.x = 30.0;
        }
        if d != vec2(0.0, 0.0) {
            ui.scroll_with_delta(d);
            ui.ctx().request_repaint();
        }
    }

    fn autofit(&mut self, c: u32) {
        let s = self.s();
        let sh = &self.wb.sheets[s];
        let mut w: f32 = 20.0;
        for (a, _) in sh.cells.iter().filter(|(a, _)| a.col == c) {
            let st = self.wb.cell_style(s, *a);
            let t = self.wb.display(s, *a).text;
            let size = st.font_size() * PT;
            w = w.max(t.chars().count() as f32 * size * 0.52 + 10.0);
        }
        self.snapshot();
        self.wb.sheets[s].col_widths.insert(c, w.min(600.0));
        self.dirty = true;
    }

    fn cell_editor(&mut self, ui: &mut Ui, g: &Geo) {
        let s = self.s();
        let Some(e) = &self.edit else { return };
        if e.sheet != s || e.from != EditFrom::Cell {
            return;
        }
        let at = e.at;
        let cols = self.cols_axis();
        let rows = self.rows_axis();
        let range = self.wb.sheets[s].merge_at(at).unwrap_or(Range::cell(at));
        let mut rect = g.rect(&cols, &rows, range);
        let st = self.wb.cell_style(s, at).clone();
        let size = st.font_size() * PT * g.z;
        let (fam, _) = family(st.font.as_deref().unwrap_or("Carlito"), st.bold, st.italic);
        let text_w = ui.fonts_mut(|f| f.layout_no_wrap(e.text.clone(), FontId::new(size, fam.clone()), Color32::BLACK).size().x);
        rect.max.x = rect.max.x.max(rect.left() + text_w + 16.0);
        let p = pal(ui.ctx());
        ui.painter().rect_filled(rect, 0.0, Color32::WHITE);
        ui.painter().rect_stroke(rect, 0.0, stroke(2.0, p.accent), egui::StrokeKind::Middle);
        // keys that finish editing
        let (enter, tab, esc, arrow) = ui.input_mut(|i| {
            let typed = self.edit.as_ref().map(|e| e.typed).unwrap_or(false);
            let enter = i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::SHIFT, Key::Enter);
            let shift = i.modifiers.shift;
            let tab = i.consume_key(Modifiers::NONE, Key::Tab) || i.consume_key(Modifiers::SHIFT, Key::Tab);
            let esc = i.consume_key(Modifiers::NONE, Key::Escape);
            let mut arrow = None;
            if typed {
                for (k, d) in [(Key::ArrowUp, (-1, 0)), (Key::ArrowDown, (1, 0)), (Key::ArrowLeft, (0, -1)), (Key::ArrowRight, (0, 1))] {
                    if i.consume_key(Modifiers::NONE, k) {
                        arrow = Some(d);
                    }
                }
            }
            (enter.then_some(shift), tab.then_some(shift), esc, arrow)
        });
        let id = egui::Id::new("cell-editor");
        let e = self.edit.as_mut().unwrap();
        if e.typed && !ui.memory(|m| m.has_focus(id)) {
            // keys typed before the editor has focus would otherwise be lost
            ui.input_mut(|i| {
                i.events.retain(|ev| match ev {
                    Event::Text(t) => {
                        e.text.push_str(t);
                        false
                    }
                    _ => true,
                })
            });
            e.focus = true;
        }
        let te = egui::TextEdit::singleline(&mut e.text)
            .id(id)
            .frame(false)
            .font(FontId::new(size, fam))
            .margin(egui::Margin::symmetric(3, 1))
            .lock_focus(true)
            .vertical_align(egui::Align::Center);
        let r = ui.put(rect, te);
        if e.focus {
            r.request_focus();
            // put the caret at the end
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
                let n = e.text.chars().count();
                state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(n))));
                state.store(ui.ctx(), id);
            }
            e.focus = false;
        }
        // function-name hints
        if e.text.starts_with('=') {
            let tail: String = e.text.chars().rev().take_while(|c| c.is_ascii_alphanumeric() || *c == '.').collect::<String>().chars().rev().collect();
            if tail.len() >= 2 && tail.chars().next().map(|c| c.is_ascii_alphabetic()).unwrap_or(false) {
                let up = tail.to_uppercase();
                let hits: Vec<_> = affice_sheets::functions::catalog().into_iter().filter(|(n, _)| n.starts_with(&up)).take(8).collect();
                if !hits.is_empty() && !(hits.len() == 1 && hits[0].0 == up) {
                    let mut pick = None;
                    egui::Area::new(egui::Id::new("fn-hints")).fixed_pos(rect.left_bottom() + vec2(0.0, 2.0)).order(egui::Order::Foreground).show(
                        ui.ctx(),
                        |ui| {
                            egui::Frame::popup(ui.style()).inner_margin(4).show(ui, |ui| {
                                for (n, cat) in &hits {
                                    ui.horizontal(|ui| {
                                        if ui.add(egui::Label::new(egui::RichText::new(*n).monospace()).sense(Sense::click())).clicked() {
                                            pick = Some(n.to_string());
                                        }
                                        ui.label(egui::RichText::new(*cat).small().color(p.muted));
                                    });
                                }
                            });
                        },
                    );
                    if let Some(n) = pick {
                        let cut = e.text.len() - tail.len();
                        e.text.truncate(cut);
                        e.text.push_str(&n);
                        e.text.push('(');
                        e.focus = true;
                    }
                }
            }
        }
        let ctx = ui.ctx().clone();
        if esc {
            self.cancel_edit();
            self.refocus(&ctx);
        } else if let Some(shift) = enter {
            self.commit_edit();
            self.move_cur(if shift { -1 } else { 1 }, 0, false);
            self.refocus(&ctx);
        } else if let Some(shift) = tab {
            self.commit_edit();
            self.move_cur(0, if shift { -1 } else { 1 }, false);
            self.refocus(&ctx);
        } else if let Some((dr, dc)) = arrow {
            self.commit_edit();
            self.move_cur(dr, dc, false);
            self.refocus(&ctx);
        }
    }

    fn grid_keys(&mut self, ui: &mut Ui, page: i64) {
        let ctx = ui.ctx().clone();
        let events = ui.input(|i| i.events.clone());
        for (n, ev) in events.iter().cloned().enumerate() {
            match ev {
                Event::Text(t) => {
                    if ui.input(|i| i.modifiers.command && !i.modifiers.alt) {
                        continue;
                    }
                    self.selected_chart = None;
                    self.begin_edit(Some(t), EditFrom::Cell);
                    if let Some(e) = &mut self.edit {
                        for ev in &events[n + 1..] {
                            if let Event::Text(t) = ev {
                                e.text.push_str(t);
                            }
                        }
                    }
                    return;
                }
                Event::Copy => {
                    let t = self.copy(false);
                    ctx.copy_text(t);
                }
                Event::Cut => {
                    let t = self.copy(true);
                    ctx.copy_text(t);
                }
                Event::Paste(t) => self.paste(&t, PasteMode::All),
                Event::Key { key, pressed: true, modifiers: m, .. } => self.grid_key(key, m, page),
                _ => {}
            }
        }
    }

    fn grid_key(&mut self, key: Key, m: Modifiers, page: i64) {
        let cmd = m.command;
        let shift = m.shift;
        if let Some(i) = self.selected_chart {
            if matches!(key, Key::Delete | Key::Backspace) {
                self.snapshot();
                let s = self.s();
                self.wb.sheets[s].charts.remove(i);
                self.selected_chart = None;
                self.dirty = true;
                return;
            }
            if key == Key::Escape {
                self.selected_chart = None;
                return;
            }
        }
        let mv = |t: &mut SheetTab, dr: i64, dc: i64| {
            if cmd {
                t.jump(dr, dc, shift);
            } else {
                t.move_cur(dr, dc, shift);
            }
        };
        match key {
            Key::ArrowUp => mv(self, -1, 0),
            Key::ArrowDown => mv(self, 1, 0),
            Key::ArrowLeft => mv(self, 0, -1),
            Key::ArrowRight => mv(self, 0, 1),
            Key::PageUp => self.move_cur(-page, 0, shift),
            Key::PageDown => self.move_cur(page, 0, shift),
            Key::Home if cmd => {
                self.cur = CellAddr::new(0, 0);
                if !shift {
                    self.anchor = self.cur;
                }
                self.scroll_to_cur = true;
            }
            Key::End if cmd => {
                let (r, c) = self.wb.sheets[self.s()].used_bounds().unwrap_or((0, 0));
                self.cur = CellAddr::new(r, c);
                if !shift {
                    self.anchor = self.cur;
                }
                self.scroll_to_cur = true;
            }
            Key::Home => {
                self.cur.col = 0;
                if !shift {
                    self.anchor = self.cur;
                }
                self.scroll_to_cur = true;
            }
            Key::Enter | Key::Tab => {
                let sel = self.sel();
                let (dr, dc) = if key == Key::Enter { (if shift { -1 } else { 1 }, 0) } else { (0, if shift { -1 } else { 1 }) };
                if !sel.is_single() && self.wb.sheets[self.s()].merge_at(self.cur) != Some(sel) {
                    // move within the selection, wrapping
                    let mut r = self.cur.row as i64 + dr;
                    let mut c = self.cur.col as i64 + dc;
                    if r > sel.r2 as i64 {
                        r = sel.r1 as i64;
                        c += 1;
                    }
                    if r < sel.r1 as i64 {
                        r = sel.r2 as i64;
                        c -= 1;
                    }
                    if c > sel.c2 as i64 {
                        c = sel.c1 as i64;
                        r += 1;
                    }
                    if c < sel.c1 as i64 {
                        c = sel.c2 as i64;
                        r -= 1;
                    }
                    let a = self.anchor;
                    let r = r.clamp(sel.r1 as i64, sel.r2 as i64) as u32;
                    let c = c.clamp(sel.c1 as i64, sel.c2 as i64) as u32;
                    // keep the selection: anchor stays the far corner
                    let far = CellAddr::new(
                        if a.row == sel.r1 && a.col == sel.c1 { sel.r2 } else { sel.r1 },
                        if a.row == sel.r1 && a.col == sel.c1 { sel.c2 } else { sel.c1 },
                    );
                    self.cur = CellAddr::new(r, c);
                    self.anchor = if Range::from_corners(self.cur, a) == sel { a } else { far };
                    if Range::from_corners(self.cur, self.anchor) != sel {
                        self.anchor = CellAddr::new(if r == sel.r1 { sel.r2 } else { sel.r1 }, if c == sel.c1 { sel.c2 } else { sel.c1 });
                    }
                } else {
                    self.move_cur(dr, dc, false);
                }
            }
            Key::F2 => {
                self.begin_edit(None, EditFrom::Cell);
            }
            Key::Delete => self.clear(false),
            Key::Backspace => {
                self.clear(false);
                self.begin_edit(Some(String::new()), EditFrom::Cell);
            }
            Key::Escape => {
                self.clip = None;
            }
            Key::A if cmd => self.select_all(),
            Key::Z if cmd && shift => self.redo(),
            Key::Z if cmd => self.undo(),
            Key::Y if cmd => self.redo(),
            Key::B if cmd => {
                let v = !self.cur_style().bold;
                self.style_sel(move |s| s.bold = v);
            }
            Key::I if cmd => {
                let v = !self.cur_style().italic;
                self.style_sel(move |s| s.italic = v);
            }
            Key::U if cmd => {
                let v = !self.cur_style().underline;
                self.style_sel(move |s| s.underline = v);
            }
            Key::F if cmd => {
                self.find.open = true;
                self.find.focus = true;
            }
            Key::G if cmd => self.dialog = Dialog::GoTo(self.sel().a1()),
            Key::D if cmd => {
                let sel = self.sel();
                if sel.rows() > 1 {
                    self.snapshot();
                    let s = self.s();
                    affice_sheets::ops::fill(&mut self.wb, s, Range::new(sel.r1, sel.c1, sel.r1, sel.c2), sel);
                    self.changed();
                }
            }
            Key::R if cmd => {
                let sel = self.sel();
                if sel.cols() > 1 {
                    self.snapshot();
                    let s = self.s();
                    affice_sheets::ops::fill(&mut self.wb, s, Range::new(sel.r1, sel.c1, sel.r2, sel.c1), sel);
                    self.changed();
                }
            }
            Key::Semicolon if cmd => {
                self.snapshot();
                let s = self.s();
                self.wb.set_input(s, self.cur, &crate::settings::today());
                self.changed();
            }
            Key::Plus | Key::Equals if cmd => self.zoom = (self.zoom + 0.1).min(3.0),
            Key::Minus if cmd => self.zoom = (self.zoom - 0.1).max(0.5),
            _ => {}
        }
    }

    fn context_menu(&mut self, ui: &mut Ui) {
        if ui.button("Cut").clicked() {
            let t = self.copy(true);
            ui.ctx().copy_text(t);
            ui.close();
        }
        if ui.button("Copy").clicked() {
            let t = self.copy(false);
            ui.ctx().copy_text(t);
            ui.close();
        }
        if ui.button("Paste").clicked() {
            self.refocus(ui.ctx());
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            ui.close();
        }
        ui.separator();
        if ui.button("Insert Row Above").clicked() {
            self.insert(Axis::Row, false);
            ui.close();
        }
        if ui.button("Insert Column Left").clicked() {
            self.insert(Axis::Col, false);
            ui.close();
        }
        if ui.button("Delete Rows").clicked() {
            self.delete(Axis::Row);
            ui.close();
        }
        if ui.button("Delete Columns").clicked() {
            self.delete(Axis::Col);
            ui.close();
        }
        ui.separator();
        if ui.button("Clear Contents").clicked() {
            self.clear(false);
            ui.close();
        }
        if ui.button("Sort A–Z").clicked() {
            self.sort_sel(false);
            ui.close();
        }
        if ui.button("Sort Z–A").clicked() {
            self.sort_sel(true);
            ui.close();
        }
        ui.separator();
        if ui.button("Note…").clicked() {
            let note = self.wb.sheets[self.s()].get(self.cur).and_then(|c| c.note.clone()).unwrap_or_default();
            self.dialog = Dialog::Note(note);
            ui.close();
        }
    }
}

fn dashed_rect(p: &egui::Painter, r: Rect, c: Color32, t: f32) {
    let dash = 5.0;
    let off = (t * 20.0) % (dash * 2.0);
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b - a).length();
        let dir = (b - a) / len.max(1.0);
        let mut d = -off;
        while d < len {
            let s0 = d.max(0.0);
            let s1 = (d + dash).min(len);
            if s1 > s0 {
                p.line_segment([a + dir * s0, a + dir * s1], stroke(1.5, c));
            }
            d += dash * 2.0;
        }
    }
}
