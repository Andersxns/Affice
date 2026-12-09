//! The Sheets ribbon: Home, Insert, Formulas, Data, Review and View.

use super::view::{FORMATS, SIZES};
use super::{Dialog, EditFrom, SheetTab};
use crate::icons::Icon;
use crate::ribbon::{self, big, big_menu, group, row, small, small_enabled, small_menu, stack, text_toggle, toggle};
use crate::theme::FONT_CHOICES;
use crate::widgets;
use affice_sheets::engine::refshift::Axis;
use affice_sheets::model::{ChartKind, HAlign, Style, VAlign};
use affice_sheets::ops::PasteMode;
use eframe::egui::{self, RichText, Ui};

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
            big_menu(ui, Icon::CondFormat, "Conditional Formatting", "Highlight cells by rules, data bars and colour scales", |ui| {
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
            if big(ui, Icon::Clear, "Clear Formats", "Remove all formatting from the selection").clicked() {
                self.style_sel(|s| *s = Style::default());
            }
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
            if big(ui, Icon::Filter, "Sort", "Sort by a column, with or without a header row").clicked() {
                self.open_sort_dialog();
            }
        });
        group(ui, "Data Tools", |ui| {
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
