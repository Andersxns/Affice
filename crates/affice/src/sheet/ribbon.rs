//! The Sheets ribbon: Home, Insert, Formulas, Data, Review and View.

use super::view::{FORMATS, SIZES};
use super::{Dialog, EditFrom, SheetTab};
use crate::icons::Icon;
use crate::ribbon::{self, big, big_menu, big_toggle, group, row, small, small_enabled, small_menu, stack, text_toggle, toggle};
use crate::theme::FONT_CHOICES;
use crate::widgets;
use affice_sheets::engine::refshift::Axis;
use affice_sheets::model::{ChartKind, HAlign, Style, VAlign};
use affice_sheets::ops::PasteMode;
use eframe::egui::{self, vec2, RichText, Ui};

fn chart_icon(k: ChartKind) -> Icon {
    match k {
        ChartKind::Column => Icon::ChartColumn,
        ChartKind::Bar => Icon::ChartBar,
        ChartKind::Line => Icon::ChartLine,
        ChartKind::Area => Icon::ChartArea,
        ChartKind::Pie => Icon::ChartPie,
        ChartKind::Scatter => Icon::ChartScatter,
    }
}

const CATEGORIES: [(&str, &str); 9] = [
    ("Financial", "Financial"),
    ("Logical", "Logical"),
    ("Text", "Text"),
    ("Date & Time", "Date and time"),
    ("Lookup & Reference", "Lookup"),
    ("Math & Trig", "Math"),
    ("Statistical", "Statistical"),
    ("Engineering", "Engineering"),
    ("Information", "Information"),
];

impl SheetTab {
    pub fn ribbon_tabs(&self) -> Vec<(&'static str, bool)> {
        vec![("Home", false), ("Insert", false), ("Formulas", false), ("Data", false), ("Review", false), ("View", false)]
    }

    pub fn ribbon(&mut self, ui: &mut Ui, tab: &str) {
        match tab {
            "Insert" => self.rb_insert(ui),
            "Formulas" => self.rb_formulas(ui),
            "Data" => self.rb_data(ui),
            "Review" => self.rb_review(ui),
            "View" => self.rb_view(ui),
            _ => self.rb_home(ui),
        }
    }

    fn insert_function(&mut self, name: &str) {
        self.begin_edit(Some(format!("={name}(")), EditFrom::Cell);
    }

    fn rb_home(&mut self, ui: &mut Ui) {
        let st = self.cur_style();
        group(ui, "Clipboard", |ui| {
            let has_clip = self.clip.is_some();
            let paste = ribbon::big_split(ui, Icon::Paste, "Paste", "Paste (Ctrl+V)", |ui| {
                if ui.add_enabled(has_clip, egui::Button::new("Paste")).clicked() {
                    if let Some((t, ..)) = self.clip.clone() {
                        self.paste(&t, PasteMode::All);
                    }
                    ui.close();
                }
                if ui.add_enabled(has_clip, egui::Button::new("Values Only")).clicked() {
                    if let Some((t, ..)) = self.clip.clone() {
                        self.paste(&t, PasteMode::Values);
                    }
                    ui.close();
                }
                if ui.add_enabled(has_clip, egui::Button::new("Formatting Only")).clicked() {
                    if let Some((t, ..)) = self.clip.clone() {
                        self.paste(&t, PasteMode::Formats);
                    }
                    ui.close();
                }
            });
            if paste {
                self.refocus(ui.ctx());
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            stack(ui, |ui| {
                if small(ui, Icon::Cut, "Cut", "Cut (Ctrl+X)").clicked() {
                    let t = self.copy(true);
                    ui.ctx().copy_text(t);
                }
                if small(ui, Icon::Copy, "Copy", "Copy (Ctrl+C)").clicked() {
                    let t = self.copy(false);
                    ui.ctx().copy_text(t);
                }
                if let Some(sticky) = crate::ribbon::format_painter(ui, self.brush.is_some()) {
                    self.pick_brush(sticky);
                }
            });
        });
        group(ui, "Font", |ui| {
            stack(ui, |ui| {
                row(ui, |ui| {
                    let font = st.font.clone().unwrap_or_else(|| "Carlito".into());
                    ribbon::combo(ui, "sh-font", 110.0, &font, |ui| {
                        for f in FONT_CHOICES {
                            let (fam, _) = crate::theme::family(f, false, false);
                            if ui.selectable_label(font == *f, RichText::new(*f).family(fam).size(14.0)).clicked() {
                                let f = f.to_string();
                                self.style_sel(move |s| s.font = Some(f.clone()));
                            }
                        }
                    });
                    let size = st.font_size();
                    ribbon::combo(ui, "sh-size", 40.0, &format!("{size}"), |ui| {
                        for s in SIZES {
                            if ui.selectable_label((size - s).abs() < 0.01, format!("{s}")).clicked() {
                                self.style_sel(move |st| st.size = Some(s));
                            }
                        }
                    });
                    ui.add_space(2.0);
                    if toggle(ui, false, Icon::Glyph("A+"), "Increase font size").clicked() {
                        let next = SIZES.iter().copied().find(|s| *s > size + 0.01).unwrap_or(size + 4.0);
                        self.style_sel(move |s| s.size = Some(next));
                    }
                    if toggle(ui, false, Icon::Glyph("A−"), "Decrease font size").clicked() {
                        let prev = SIZES.iter().rev().copied().find(|s| *s < size - 0.01).unwrap_or((size - 1.0).max(1.0));
                        self.style_sel(move |s| s.size = Some(prev));
                    }
                });
                row(ui, |ui| {
                    if text_toggle(ui, st.bold, RichText::new("B").strong(), "Bold (Ctrl+B)").clicked() {
                        let v = !st.bold;
                        self.style_sel(move |s| s.bold = v);
                    }
                    if text_toggle(ui, st.italic, RichText::new("I").italics(), "Italic (Ctrl+I)").clicked() {
                        let v = !st.italic;
                        self.style_sel(move |s| s.italic = v);
                    }
                    if text_toggle(ui, st.underline, RichText::new("U").underline(), "Underline (Ctrl+U)").clicked() {
                        let v = !st.underline;
                        self.style_sel(move |s| s.underline = v);
                    }
                    if text_toggle(ui, st.strike, RichText::new("abc").strikethrough(), "Strikethrough").clicked() {
                        let v = !st.strike;
                        self.style_sel(move |s| s.strike = v);
                    }
                    ui.add_space(3.0);
                    small_menu(ui, Some(Icon::Borders), "", "Borders", |ui| self.borders_menu(ui));
                    if let Some(c) = widgets::color_pick(ui, "sh-fill", "◆", st.fill, true, "Fill colour") {
                        self.style_sel(move |s| s.fill = c);
                    }
                    if let Some(c) = widgets::color_pick(ui, "sh-color", "A", st.color, true, "Font colour") {
                        self.style_sel(move |s| s.color = c);
                    }
                });
            });
        });
        group(ui, "Alignment", |ui| {
            stack(ui, |ui| {
                row(ui, |ui| {
                    for (a, icon, tip) in [
                        (VAlign::Top, Icon::Glyph("⊤"), "Top align"),
                        (VAlign::Middle, Icon::Glyph("≡"), "Middle align"),
                        (VAlign::Bottom, Icon::Glyph("⊥"), "Bottom align"),
                    ] {
                        if toggle(ui, st.v_align == a, icon, tip).clicked() {
                            self.style_sel(move |s| s.v_align = a);
                        }
                    }
                    ui.add_space(4.0);
                    if toggle(ui, st.wrap, Icon::Wrap, "Wrap text").clicked() {
                        let v = !st.wrap;
                        self.style_sel(move |s| s.wrap = v);
                    }
                });
                row(ui, |ui| {
                    for (a, icon, tip) in [
                        (HAlign::Left, Icon::AlignLeft, "Align left"),
                        (HAlign::Center, Icon::AlignCenter, "Center"),
                        (HAlign::Right, Icon::AlignRight, "Align right"),
                    ] {
                        if toggle(ui, st.h_align == a, icon, tip).clicked() {
                            let v = if st.h_align == a { HAlign::General } else { a };
                            self.style_sel(move |s| s.h_align = v);
                        }
                    }
                    ui.add_space(4.0);
                    if toggle(ui, false, Icon::IndentLess, "Decrease indent").clicked() {
                        self.style_sel(|s| s.indent = s.indent.saturating_sub(1));
                    }
                    if toggle(ui, false, Icon::IndentMore, "Increase indent").clicked() {
                        self.style_sel(|s| s.indent = s.indent.saturating_add(1).min(15));
                    }
                });
                row(ui, |ui| {
                    let merged = self.wb.sheets[self.s()].merges.iter().any(|m| m.intersects(&self.sel()));
                    if ribbon::small(ui, Icon::Merge, if merged { "Unmerge Cells" } else { "Merge & Center" }, "Merge the selected cells into one").clicked() {
                        self.merge();
                    }
                });
            });
        });
        group(ui, "Number", |ui| {
            stack(ui, |ui| {
                row(ui, |ui| {
                    let cur_fmt = st.num_fmt().to_string();
                    let label = FORMATS.iter().find(|(_, c)| *c == cur_fmt).map(|(l, _)| *l).unwrap_or("Custom");
                    ribbon::combo(ui, "sh-numfmt", 110.0, label, |ui| {
                        for (l, c) in FORMATS {
                            if ui.selectable_label(*c == cur_fmt, *l).clicked() {
                                self.number_format(c);
                            }
                        }
                    });
                });
                row(ui, |ui| {
                    if toggle(ui, false, Icon::Glyph("$"), "Currency format").clicked() {
                        self.number_format("$#,##0.00");
                    }
                    if toggle(ui, false, Icon::Glyph("%"), "Percent style").clicked() {
                        self.number_format("0%");
                    }
                    if toggle(ui, false, Icon::Glyph(","), "Thousands separator").clicked() {
                        self.number_format("#,##0.00");
                    }
                    ui.add_space(4.0);
                    if toggle(ui, false, Icon::Glyph(".00"), "Increase decimal").clicked() {
                        self.decimals(1);
                    }
                    if toggle(ui, false, Icon::Glyph(".0"), "Decrease decimal").clicked() {
                        self.decimals(-1);
                    }
                });
            });
        });
        group(ui, "Styles", |ui| {
            stack(ui, |ui| {
                small_menu(ui, Some(Icon::CondFormat), "Conditional Formatting", "Highlight cells by rules, data bars and colour scales", |ui| {
                    if ui.button("New Rule…").clicked() {
                        self.open_cond_dialog();
                        ui.close();
                    }
                    if ui.button("Clear Rules from Selected Cells").clicked() {
                        self.snapshot();
                        let s = self.s();
                        let r = self.sel();
                        self.wb.sheets[s].cond_formats.retain(|c| !c.range.intersects(&r));
                        self.dirty = true;
                        ui.close();
                    }
                });
                small_menu(ui, Some(Icon::FormatTable), "Format as Table", "Give the range a header row, banded rows and filter buttons", |ui| {
                    ui.label(RichText::new("Table styles").strong());
                    egui::Grid::new("table-styles").spacing(vec2(2.0, 2.0)).show(ui, |ui| {
                        for (i, ts) in affice_sheets::ops::TABLE_STYLES.iter().enumerate() {
                            if super::filter::table_swatch(ui, ts).clicked() {
                                self.format_as_table(ts);
                                ui.close();
                            }
                            if i % 4 == 3 {
                                ui.end_row();
                            }
                        }
                    });
                });
                small_menu(ui, Some(Icon::CellStyles), "Cell Styles", "Apply a named set of formats", |ui| self.cell_styles_menu(ui));
            });
        });
        group(ui, "Cells", |ui| {
            big_menu(ui, Icon::InsertCells, "Insert", "Insert rows, columns or a sheet", |ui| {
                for (l, axis, after) in [
                    ("Insert Rows Above", Axis::Row, false),
                    ("Insert Rows Below", Axis::Row, true),
                    ("Insert Columns Left", Axis::Col, false),
                    ("Insert Columns Right", Axis::Col, true),
                ] {
                    if ui.button(l).clicked() {
                        self.insert(axis, after);
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Insert Sheet").clicked() {
                    self.add_sheet();
                    ui.close();
                }
            });
            big_menu(ui, Icon::DeleteCells, "Delete", "Delete rows or columns", |ui| {
                if ui.button("Delete Rows").clicked() {
                    self.delete(Axis::Row);
                    ui.close();
                }
                if ui.button("Delete Columns").clicked() {
                    self.delete(Axis::Col);
                    ui.close();
                }
            });
            big_menu(ui, Icon::FormatCells, "Format", "Row height, column width and visibility", |ui| self.format_menu(ui));
        });
        group(ui, "Editing", |ui| {
            stack(ui, |ui| {
                row(ui, |ui| {
                    if small(ui, Icon::Glyph("Σ"), "AutoSum", "Sum the cells above or to the left").clicked() {
                        self.autosum("SUM");
                    }
                    small_menu(ui, None, "", "More functions", |ui| self.autosum_menu(ui));
                });
                small_menu(ui, Some(Icon::Clear), "Clear", "", |ui| {
                    if ui.button("Clear All").clicked() {
                        self.clear(true);
                        ui.close();
                    }
                    if ui.button("Clear Formats").clicked() {
                        self.style_sel(|s| *s = Style::default());
                        ui.close();
                    }
                    if ui.button("Clear Contents").clicked() {
                        self.clear(false);
                        ui.close();
                    }
                });
                row(ui, |ui| {
                    small_menu(ui, Some(Icon::Sort), "Sort", "", |ui| self.sort_menu(ui));
                    if small(ui, Icon::Find, "Find", "Find and replace (Ctrl+F)").clicked() {
                        self.find.open = true;
                        self.find.focus = true;
                    }
                });
            });
        });
    }

    fn autosum_menu(&mut self, ui: &mut Ui) {
        for (f, l) in [("SUM", "Sum"), ("AVERAGE", "Average"), ("COUNT", "Count Numbers"), ("MAX", "Max"), ("MIN", "Min")] {
            if ui.button(l).clicked() {
                self.autosum(f);
                ui.close();
            }
        }
        ui.separator();
        if ui.button("More Functions…").clicked() {
            self.dialog = Dialog::Functions(String::new());
            ui.close();
        }
    }

    fn sort_menu(&mut self, ui: &mut Ui) {
        if ui.button("Sort A to Z").clicked() {
            self.sort_sel(false);
            ui.close();
        }
        if ui.button("Sort Z to A").clicked() {
            self.sort_sel(true);
            ui.close();
        }
        if ui.button("Custom Sort…").clicked() {
            self.open_sort_dialog();
            ui.close();
        }
    }

    fn open_sort_dialog(&mut self) {
        let r = self.sel_used();
        let header = self.looks_like_header(r);
        self.dialog = Dialog::Sort { col: self.cur.col, desc: false, header };
    }

    fn open_cond_dialog(&mut self) {
        self.dialog =
            Dialog::Cond { range: self.sel_used().a1(), rule: 0, a: String::new(), b: String::new(), fill: Some(affice_core::Color::rgb(0xf2, 0xdc, 0xdc)) };
    }

    fn format_menu(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Cell Size").small().strong());
        if ui.button("Row Height…").clicked() {
            self.dialog = Dialog::Size { cols: false, value: self.rows_axis().size(self.cur.row) };
            ui.close();
        }
        if ui.button("Column Width…").clicked() {
            self.dialog = Dialog::Size { cols: true, value: self.cols_axis().size(self.cur.col) };
            ui.close();
        }
        ui.separator();
        ui.label(RichText::new("Visibility").small().strong());
        ui.menu_button("Hide & Unhide", |ui| {
            for (l, cols, hide) in [("Hide Rows", false, true), ("Hide Columns", true, true), ("Unhide Rows", false, false), ("Unhide Columns", true, false)] {
                if ui.button(l).clicked() {
                    self.hide(cols, hide);
                    ui.close();
                }
            }
        });
        ui.separator();
        ui.label(RichText::new("Organize Sheets").small().strong());
        if ui.button("Rename Sheet").clicked() {
            let s = self.s();
            self.dialog = Dialog::RenameSheet(s, self.wb.sheets[s].name.clone());
            ui.close();
        }
        if ui.button("Insert Sheet").clicked() {
            self.add_sheet();
            ui.close();
        }
    }

    fn rb_insert(&mut self, ui: &mut Ui) {
        group(ui, "Charts", |ui| {
            for k in ChartKind::ALL {
                if big(ui, chart_icon(k), k.label(), &format!("Insert a {} chart from the selection", k.label().to_lowercase())).clicked() {
                    self.open_chart_dialog(None);
                    if let Dialog::Chart { kind, .. } = &mut self.dialog {
                        *kind = k;
                    }
                }
            }
        });
        group(ui, "Sheets", |ui| {
            if big(ui, Icon::Sheet, "New Sheet", "Add a sheet to the workbook").clicked() {
                self.add_sheet();
            }
        });
        group(ui, "Notes", |ui| {
            if big(ui, Icon::Note, "Note", "Add a note to the current cell").clicked() {
                self.open_note_dialog();
            }
        });
        group(ui, "Text", |ui| {
            stack(ui, |ui| {
                if small(ui, Icon::Date, "Today's Date", "Insert today's date").clicked() {
                    self.snapshot();
                    let s = self.s();
                    self.wb.set_input(s, self.cur, &crate::settings::today());
                    self.changed();
                }
                if small(ui, Icon::Glyph("fx"), "Function", "Insert a function").clicked() {
                    self.dialog = Dialog::Functions(String::new());
                }
            });
        });
    }

    fn open_note_dialog(&mut self) {
        let note = self.wb.sheets[self.s()].get(self.cur).and_then(|c| c.note.clone()).unwrap_or_default();
        self.dialog = Dialog::Note(note);
    }

    fn cell_styles_menu(&mut self, ui: &mut Ui) {
        for (title, list) in CELL_STYLES {
            ui.label(RichText::new(*title).strong().small());
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(420.0);
                for cs in *list {
                    let st = (cs.make)(Style::default());
                    let fill = st.fill.map(crate::theme::c32).unwrap_or(egui::Color32::WHITE);
                    let mut text = RichText::new(cs.name).color(st.color.map(crate::theme::c32).unwrap_or(egui::Color32::from_gray(30)));
                    if st.bold {
                        text = text.strong();
                    }
                    if st.italic {
                        text = text.italics();
                    }
                    let b = egui::Button::new(text).fill(fill).min_size(vec2(96.0, 26.0)).stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_gray(0xc8)));
                    if ui.add(b).clicked() {
                        let f = cs.make;
                        self.style_sel(move |s| *s = f(std::mem::take(s)));
                        ui.close();
                    }
                }
            });
            ui.add_space(4.0);
        }
        ui.separator();
        if ui.button("Normal").clicked() {
            self.style_sel(|s| *s = Style { num_fmt: s.num_fmt.take(), ..Style::default() });
            ui.close();
        }
    }

    fn rb_formulas(&mut self, ui: &mut Ui) {
        group(ui, "Function Library", |ui| {
            if big(ui, Icon::Glyph("fx"), "Insert Function", "Browse all functions (Shift+F3)").clicked() {
                self.dialog = Dialog::Functions(String::new());
            }
            big_menu(ui, Icon::Glyph("Σ"), "AutoSum", "Sum, average, count, max or min", |ui| self.autosum_menu(ui));
            let catalog = affice_sheets::functions::catalog();
            for (label, cat) in CATEGORIES.iter().take(6) {
                let icon = match *cat {
                    "Financial" => Icon::Glyph("$"),
                    "Logical" => Icon::Glyph("?"),
                    "Text" => Icon::Glyph("A"),
                    "Date and time" => Icon::Date,
                    "Lookup" => Icon::Find,
                    _ => Icon::Glyph("θ"),
                };
                big_menu(ui, icon, label, &format!("{label} functions"), |ui| self.function_list(ui, &catalog, cat));
            }
            stack(ui, |ui| {
                small_menu(ui, Some(Icon::Glyph("…")), "More Functions", "", |ui| {
                    for (label, cat) in CATEGORIES.iter().skip(6) {
                        ui.menu_button(*label, |ui| self.function_list(ui, &catalog, cat));
                    }
                });
            });
        });
        group(ui, "Formula Auditing", |ui| {
            if big_toggle(ui, self.show_formulas, Icon::ShowFormulas, "Show Formulas", "Show formulas instead of results (Ctrl+`)").clicked() {
                self.show_formulas = !self.show_formulas;
            }
        });
        group(ui, "Calculation", |ui| {
            if big(ui, Icon::Recalc, "Calculate Now", "Recalculate every formula (F9)").clicked() {
                self.changed();
            }
        });
    }

    fn function_list(&mut self, ui: &mut Ui, catalog: &[(&'static str, &'static str)], cat: &str) {
        egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
            for (name, c) in catalog {
                if *c == cat && ui.button(*name).clicked() {
                    self.insert_function(name);
                    ui.close();
                }
            }
        });
    }

    fn rb_data(&mut self, ui: &mut Ui) {
        group(ui, "Sort & Filter", |ui| {
            stack(ui, |ui| {
                if small(ui, Icon::Sort, "", "Sort A to Z").clicked() {
                    self.sort_sel(false);
                }
                if small(ui, Icon::SortDesc, "", "Sort Z to A").clicked() {
                    self.sort_sel(true);
                }
            });
            if big(ui, Icon::Sort, "Sort", "Sort by a column, with or without a header row").clicked() {
                self.open_sort_dialog();
            }
            let on = self.wb.sheets[self.s()].filter.is_some();
            if big_toggle(ui, on, Icon::Filter, "Filter", "Add filter buttons to the header row (Ctrl+Shift+L)").clicked() {
                self.toggle_filter();
            }
            stack(ui, |ui| {
                let active = self.wb.sheets[self.s()].filter.as_ref().is_some_and(|f| !f.hidden.is_empty());
                if small_enabled(ui, active, Icon::Clear, "Clear", "Show every row again").clicked() {
                    self.clear_filters();
                }
                if small_enabled(ui, on, Icon::Recalc, "Reapply", "Filter again after the data changed").clicked() {
                    let s = self.s();
                    affice_sheets::ops::apply_filter(&mut self.wb, s);
                }
            });
        });
        group(ui, "Data Tools", |ui| {
            if big(ui, Icon::TextToColumns, "Text to Columns", "Split text in one column into several").clicked() {
                self.dialog = Dialog::TextToColumns(Default::default());
            }
            if big(ui, Icon::Dedupe, "Remove Duplicates", "Delete rows that repeat earlier rows").clicked() {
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
        });
        group(ui, "Navigate", |ui| {
            if big(ui, Icon::Glyph("→"), "Go To", "Go to a cell or range (Ctrl+G)").clicked() {
                self.dialog = Dialog::GoTo(self.sel().a1());
            }
        });
    }

    fn rb_review(&mut self, ui: &mut Ui) {
        group(ui, "Notes", |ui| {
            if big(ui, Icon::Note, "New Note", "Add or edit the note on the current cell").clicked() {
                self.open_note_dialog();
            }
        });
        group(ui, "Proofing", |ui| {
            let n = self.wb.sheets[self.s()].cells.len();
            stack(ui, |ui| {
                small_enabled(ui, false, Icon::Glyph("123"), &format!("{n} cells in use"), "");
            });
        });
    }

    fn rb_view(&mut self, ui: &mut Ui) {
        group(ui, "Show", |ui| {
            stack(ui, |ui| {
                let s = self.s();
                let mut grid = !self.wb.sheets[s].hide_grid;
                if ui.checkbox(&mut grid, "Gridlines").changed() {
                    self.wb.sheets[s].hide_grid = !grid;
                    self.dirty = true;
                }
            });
        });
        group(ui, "Zoom", |ui| {
            big_menu(ui, Icon::Zoom, "Zoom", "Zoom level", |ui| {
                for z in [0.5f32, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0] {
                    if ui.radio((self.zoom - z).abs() < 0.01, format!("{:.0}%", z * 100.0)).clicked() {
                        self.zoom = z;
                        ui.close();
                    }
                }
            });
            if big(ui, Icon::Glyph("100"), "100%", "Zoom to 100%").clicked() {
                self.zoom = 1.0;
            }
        });
        group(ui, "Window", |ui| {
            big_menu(ui, Icon::Freeze, "Freeze Panes", "Keep rows and columns visible while scrolling", |ui| {
                if ui.button("Freeze Panes (up to the current cell)").clicked() {
                    self.freeze(self.cur.row, self.cur.col);
                    ui.close();
                }
                if ui.button("Freeze Top Row").clicked() {
                    self.freeze(1, 0);
                    ui.close();
                }
                if ui.button("Freeze First Column").clicked() {
                    self.freeze(0, 1);
                    ui.close();
                }
                if ui.button("Unfreeze Panes").clicked() {
                    self.freeze(0, 0);
                    ui.close();
                }
            });
        });
    }
}

pub struct CellStyle {
    pub name: &'static str,
    pub make: fn(Style) -> Style,
}

fn rgb(r: u8, g: u8, b: u8) -> Option<affice_core::Color> {
    Some(affice_core::Color::rgb(r, g, b))
}

fn bottom(mut s: Style, w: affice_sheets::model::BorderStyle, c: affice_core::Color) -> Style {
    s.borders[2] = Some(affice_sheets::model::Border { style: w, color: c });
    s
}

const CELL_STYLES: &[(&str, &[CellStyle])] = {
    use affice_core::Color as C;
    use affice_sheets::model::BorderStyle as B;
    &[
        (
            "Good, Bad and Neutral",
            &[
                CellStyle { name: "Bad", make: |s| Style { fill: rgb(0xff, 0xc7, 0xce), color: rgb(0x9c, 0x00, 0x06), ..s } },
                CellStyle { name: "Good", make: |s| Style { fill: rgb(0xc6, 0xef, 0xce), color: rgb(0x00, 0x61, 0x00), ..s } },
                CellStyle { name: "Neutral", make: |s| Style { fill: rgb(0xff, 0xeb, 0x9c), color: rgb(0x9c, 0x57, 0x00), ..s } },
            ],
        ),
        (
            "Data and Model",
            &[
                CellStyle { name: "Calculation", make: |s| Style { fill: rgb(0xf2, 0xf2, 0xf2), color: rgb(0xfa, 0x7d, 0x00), bold: true, ..s } },
                CellStyle { name: "Input", make: |s| Style { fill: rgb(0xff, 0xcc, 0x99), color: rgb(0x3f, 0x3f, 0x76), ..s } },
                CellStyle { name: "Output", make: |s| Style { fill: rgb(0xf2, 0xf2, 0xf2), color: rgb(0x3f, 0x3f, 0x3f), bold: true, ..s } },
                CellStyle { name: "Note", make: |s| Style { fill: rgb(0xff, 0xff, 0xcc), ..s } },
                CellStyle { name: "Warning Text", make: |s| Style { color: rgb(0xff, 0x00, 0x00), ..s } },
                CellStyle { name: "Explanatory", make: |s| Style { color: rgb(0x7f, 0x7f, 0x7f), italic: true, ..s } },
            ],
        ),
        (
            "Titles and Headings",
            &[
                CellStyle { name: "Title", make: |s| Style { size: Some(18.0), color: rgb(0x44, 0x54, 0x6a), ..s } },
                CellStyle {
                    name: "Heading 1",
                    make: |s| bottom(Style { size: Some(15.0), bold: true, color: rgb(0x44, 0x54, 0x6a), ..s }, B::Thick, C::rgb(0x44, 0x72, 0xc4)),
                },
                CellStyle {
                    name: "Heading 2",
                    make: |s| bottom(Style { size: Some(13.0), bold: true, color: rgb(0x44, 0x54, 0x6a), ..s }, B::Thick, C::rgb(0xa2, 0xb8, 0xe1)),
                },
                CellStyle { name: "Heading 3", make: |s| bottom(Style { bold: true, color: rgb(0x44, 0x54, 0x6a), ..s }, B::Medium, C::rgb(0x8e, 0xa9, 0xdb)) },
                CellStyle { name: "Heading 4", make: |s| Style { bold: true, color: rgb(0x44, 0x54, 0x6a), ..s } },
                CellStyle {
                    name: "Total",
                    make: |mut s| {
                        s.bold = true;
                        s.borders[0] = Some(affice_sheets::model::Border { style: B::Thin, color: C::rgb(0x44, 0x72, 0xc4) });
                        bottom(s, B::Double, C::rgb(0x44, 0x72, 0xc4))
                    },
                },
            ],
        ),
        (
            "Themed Cell Styles",
            &[
                CellStyle { name: "Accent 1", make: |s| Style { fill: rgb(0x44, 0x72, 0xc4), color: rgb(255, 255, 255), ..s } },
                CellStyle { name: "Accent 2", make: |s| Style { fill: rgb(0xed, 0x7d, 0x31), color: rgb(255, 255, 255), ..s } },
                CellStyle { name: "Accent 3", make: |s| Style { fill: rgb(0xa5, 0xa5, 0xa5), color: rgb(255, 255, 255), ..s } },
                CellStyle { name: "Accent 4", make: |s| Style { fill: rgb(0xff, 0xc0, 0x00), color: rgb(255, 255, 255), ..s } },
                CellStyle { name: "20% Accent 1", make: |s| Style { fill: rgb(0xd9, 0xe1, 0xf2), ..s } },
                CellStyle { name: "20% Accent 2", make: |s| Style { fill: rgb(0xfc, 0xe4, 0xd6), ..s } },
                CellStyle { name: "20% Accent 3", make: |s| Style { fill: rgb(0xed, 0xed, 0xed), ..s } },
                CellStyle { name: "20% Accent 4", make: |s| Style { fill: rgb(0xff, 0xf2, 0xcc), ..s } },
            ],
        ),
    ]
};
