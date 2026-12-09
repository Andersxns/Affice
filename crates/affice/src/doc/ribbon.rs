//! The Documents ribbon: Home, Insert, Design, Layout, Review and View, plus Table Layout while the
//! caret is in a table.

use super::view::{Dialog, SIZES, SYMBOLS};
use super::{DocTab, EditKind, TableOp};
use crate::icons::Icon;
use crate::ribbon::{self, big, big_menu, group, group_l, row, small, small_enabled, small_menu, stack, text_toggle, toggle};
use crate::theme::{c32, pal, FONT_CHOICES};
use crate::widgets;
use affice_docs::model::*;
use eframe::egui::{self, vec2, Align2, FontId, RichText, Sense, Ui};

impl DocTab {
    pub fn ribbon_tabs(&self) -> Vec<(&'static str, bool)> {
        let mut v = vec![("Home", false), ("Insert", false), ("Design", false), ("Layout", false), ("References", false), ("Review", false), ("View", false)];
        if self.cur_cell().is_some() {
            v.push(("Table Layout", true));
        }
        v
    }

    pub fn ribbon(&mut self, ui: &mut Ui, tab: &str) {
        let before = self.generation;
        match tab {
            "Insert" => self.rb_insert(ui),
            "Design" => self.rb_design(ui),
            "Layout" => self.rb_layout(ui),
            "References" => self.rb_references(ui),
            "Review" => self.rb_review(ui),
            "View" => self.rb_view(ui),
            "Table Layout" => self.rb_table(ui),
            _ => self.rb_home(ui),
        }
        if self.generation != before && matches!(self.dialog, Dialog::None) {
            self.refocus(ui.ctx());
        }
    }

    fn rb_home(&mut self, ui: &mut Ui) {
        group(ui, "Clipboard", |ui| {
            if big(ui, Icon::Paste, "Paste", "Paste (Ctrl+V)").clicked() {
                self.refocus(ui.ctx());
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            stack(ui, |ui| {
                if small_enabled(ui, self.has_sel(), Icon::Cut, "Cut", "Cut (Ctrl+X)").clicked() {
                    if let Some(t) = self.cut() {
                        ui.ctx().copy_text(t);
                    }
                }
                if small_enabled(ui, self.has_sel(), Icon::Copy, "Copy", "Copy (Ctrl+C)").clicked() {
                    if let Some(t) = self.copy() {
                        ui.ctx().copy_text(t);
                    }
                }
                if let Some(sticky) = crate::ribbon::format_painter(ui, self.brush.is_some()) {
                    self.pick_brush(sticky);
                }
            });
        });
        let cur_style = self.cur_para().map(|p| p.style).unwrap_or_default();
        let fmt = self.caret_fmt();
        let def = self.doc.settings.style_set.def(cur_style);
        group(ui, "Font", |ui| {
            stack(ui, |ui| {
                row(ui, |ui| {
                    let font = fmt.font.clone().unwrap_or(def.font.clone());
                    ribbon::combo(ui, "doc-font", 116.0, &font, |ui| {
                        for f in FONT_CHOICES {
                            let (fam, _) = crate::theme::family(f, false, false);
                            if ui.selectable_label(font == *f, RichText::new(*f).family(fam).size(14.0)).clicked() {
                                let f = f.to_string();
                                self.format_chars(&move |c| c.font = Some(f.clone()));
                            }
                        }
                    });
                    let size = fmt.size.unwrap_or(def.size);
                    ribbon::combo(ui, "doc-size", 40.0, &format!("{size}"), |ui| {
                        for s in SIZES {
                            if ui.selectable_label((size - s).abs() < 0.01, format!("{s}")).clicked() {
                                self.format_chars(&move |c| c.size = Some(s));
                            }
                        }
                    });
                    ui.add_space(2.0);
                    if toggle(ui, false, Icon::Glyph("A+"), "Increase font size").clicked() {
                        let next = SIZES.iter().copied().find(|s| *s > size + 0.01).unwrap_or(size + 4.0);
                        self.format_chars(&move |c| c.size = Some(next));
                    }
                    if toggle(ui, false, Icon::Glyph("A−"), "Decrease font size").clicked() {
                        let prev = SIZES.iter().rev().copied().find(|s| *s < size - 0.01).unwrap_or((size - 1.0).max(1.0));
                        self.format_chars(&move |c| c.size = Some(prev));
                    }
                    small_menu(ui, Some(Icon::Glyph("Aa")), "", "Change case", |ui| {
                        if ui.button("UPPERCASE").clicked() {
                            self.change_case(true);
                        }
                        if ui.button("lowercase").clicked() {
                            self.change_case(false);
                        }
                    });
                    if toggle(ui, false, Icon::Clear, "Clear all formatting").clicked() {
                        self.clear_format();
                    }
                });
                row(ui, |ui| {
                    if text_toggle(ui, fmt.bold || def.bold, RichText::new("B").strong(), "Bold (Ctrl+B)").clicked() {
                        self.toggle(|f| f.bold, |f, v| f.bold = v);
                    }
                    if text_toggle(ui, fmt.italic || def.italic, RichText::new("I").italics(), "Italic (Ctrl+I)").clicked() {
                        self.toggle(|f| f.italic, |f, v| f.italic = v);
                    }
                    if text_toggle(ui, fmt.underline, RichText::new("U").underline(), "Underline (Ctrl+U)").clicked() {
                        self.toggle(|f| f.underline, |f, v| f.underline = v);
                    }
                    if text_toggle(ui, fmt.strike, RichText::new("abc").strikethrough(), "Strikethrough").clicked() {
                        self.toggle(|f| f.strike, |f, v| f.strike = v);
                    }
                    if text_toggle(ui, fmt.script < 0, RichText::new("x₂"), "Subscript").clicked() {
                        let on = fmt.script >= 0;
                        self.format_chars(&move |f| f.script = if on { -1 } else { 0 });
                    }
                    if text_toggle(ui, fmt.script > 0, RichText::new("x²"), "Superscript").clicked() {
                        let on = fmt.script <= 0;
                        self.format_chars(&move |f| f.script = if on { 1 } else { 0 });
                    }
                    if text_toggle(ui, fmt.code, RichText::new("{ }").monospace(), "Code").clicked() {
                        self.toggle(|f| f.code, |f, v| f.code = v);
                    }
                    ui.add_space(4.0);
                    if let Some(c) = widgets::color_pick(ui, "doc-hl", "ab", fmt.highlight, true, "Text highlight colour") {
                        self.format_chars(&move |f| f.highlight = c);
                    }
                    if let Some(c) = widgets::color_pick(ui, "doc-color", "A", fmt.color, true, "Font colour") {
                        self.format_chars(&move |f| f.color = c);
                    }
                });
            });
        });
        let para = self.cur_para().cloned();
        group(ui, "Paragraph", |ui| {
            stack(ui, |ui| {
                row(ui, |ui| {
                    let list = para.as_ref().and_then(|p| p.list.map(|l| l.kind));
                    if toggle(ui, list == Some(ListKind::Bullet), Icon::Bullets, "Bullets").clicked() {
                        self.toggle_list(ListKind::Bullet);
                    }
                    if toggle(ui, list == Some(ListKind::Number), Icon::Numbering, "Numbering").clicked() {
                        self.toggle_list(ListKind::Number);
                    }
                    let checked = para.as_ref().map(|p| p.checked.is_some()).unwrap_or(false);
                    if toggle(ui, checked, Icon::Checklist, "Checklist").clicked() {
                        self.toggle_checklist();
                    }
                    ui.add_space(4.0);
                    if toggle(ui, false, Icon::IndentLess, "Decrease indent (Shift+Tab)").clicked() {
                        self.indent(-1);
                    }
                    if toggle(ui, false, Icon::IndentMore, "Increase indent (Tab)").clicked() {
                        self.indent(1);
                    }
                });
                row(ui, |ui| {
                    let align = para.as_ref().and_then(|p| p.align).unwrap_or(def.align);
                    for (a, icon, tip) in [
                        (Align::Left, Icon::AlignLeft, "Align left (Ctrl+L)"),
                        (Align::Center, Icon::AlignCenter, "Center (Ctrl+E)"),
                        (Align::Right, Icon::AlignRight, "Align right (Ctrl+R)"),
                        (Align::Justify, Icon::Justify, "Justify (Ctrl+J)"),
                    ] {
                        if toggle(ui, align == a, icon, tip).clicked() {
                            self.format_paras(&move |p| p.align = Some(a));
                        }
                    }
                    ui.add_space(4.0);
                    small_menu(ui, Some(Icon::LineSpacing), "", "Line and paragraph spacing", |ui| self.spacing_menu(ui));
                });
            });
        });
        group(ui, "Styles", |ui| {
            let set = self.doc.settings.style_set;
            let styles = [
                ParaStyle::Normal,
                ParaStyle::Title,
                ParaStyle::Subtitle,
                ParaStyle::H1,
                ParaStyle::H2,
                ParaStyle::H3,
                ParaStyle::H4,
                ParaStyle::Quote,
                ParaStyle::Code,
            ];
            let picked = ribbon::gallery(
                ui,
                "doc-styles",
                &styles,
                5,
                vec2(74.0, 62.0),
                |s| s == cur_style,
                |s| s.label().to_string(),
                |ui, r, s| {
                    let d = set.def(s);
                    let (fam, _) = crate::theme::family(&d.font, d.bold, d.italic);
                    let p = pal(ui.ctx());
                    let painter = ui.painter_at(r);
                    painter.text(
                        egui::pos2(r.center().x, r.top() + 20.0),
                        Align2::CENTER_CENTER,
                        "AaBbCc",
                        FontId::new((d.size * 0.85).clamp(10.0, 17.0), fam),
                        c32(d.color),
                    );
                    painter.text(egui::pos2(r.center().x, r.bottom() - 9.0), Align2::CENTER_CENTER, s.label(), FontId::proportional(11.0), p.muted);
                },
            );
            if let Some(s) = picked {
                self.set_style(s);
            }
        });
        group(ui, "Editing", |ui| {
            stack(ui, |ui| {
                if small(ui, Icon::Find, "Find", "Find (Ctrl+F)").clicked() {
                    self.find.open = true;
                    self.find.focus = true;
                }
                if small(ui, Icon::Replace, "Replace", "Find and replace (Ctrl+H)").clicked() {
                    self.find.open = true;
                    self.find.focus = true;
                }
                if small(ui, Icon::SelectAll, "Select All", "Select all (Ctrl+A)").clicked() {
                    self.select_all();
                    self.refocus(ui.ctx());
                }
            });
        });
    }

    fn spacing_menu(&mut self, ui: &mut Ui) {
        for (v, l) in [(1.0, "1.0"), (1.15, "1.15"), (1.5, "1.5"), (2.0, "2.0"), (2.5, "2.5"), (3.0, "3.0")] {
            if ui.button(l).clicked() {
                self.format_paras(&move |p| p.line_height = Some(v));
                ui.close();
            }
        }
        ui.separator();
        let p = self.cur_para().cloned();
        let has_before = p.as_ref().and_then(|p| p.space_before).unwrap_or(0.0) > 0.0;
        let has_after = p.as_ref().and_then(|p| p.space_after).unwrap_or(1.0) > 0.0;
        if ui.button(if has_before { "Remove Space Before Paragraph" } else { "Add Space Before Paragraph" }).clicked() {
            let v = if has_before { 0.0 } else { 12.0 };
            self.format_paras(&move |p| p.space_before = Some(v));
            ui.close();
        }
        if ui.button(if has_after { "Remove Space After Paragraph" } else { "Add Space After Paragraph" }).clicked() {
            let v = if has_after { 0.0 } else { 12.0 };
            self.format_paras(&move |p| p.space_after = Some(v));
            ui.close();
        }
    }

    fn rb_insert(&mut self, ui: &mut Ui) {
        group(ui, "Pages", |ui| {
            if big(ui, Icon::PageBreak, "Page Break", "Start the next page here (Ctrl+Enter)").clicked() {
                self.insert_block(Block::PageBreak);
            }
        });
        group(ui, "Tables", |ui| {
            big_menu(ui, Icon::Table, "Table", "Insert a table", |ui| {
                if let Some((r, c)) = table_picker(ui) {
                    self.insert_table(r, c, true);
                    ui.close();
                }
                ui.separator();
                if ui.button("Insert Table…").clicked() {
                    self.dialog = Dialog::Table { rows: 3, cols: 3, header: true };
                    ui.close();
                }
            });
        });
        group(ui, "Illustrations", |ui| {
            if big(ui, Icon::Picture, "Pictures", "Insert a picture from a file").clicked() {
                self.pick_image();
            }
        });
        group(ui, "Links", |ui| {
            if big(ui, Icon::Link, "Link", "Insert a link (Ctrl+K)").clicked() {
                self.open_link_dialog();
            }
        });
        group(ui, "Header & Footer", |ui| {
            if big(ui, Icon::PageSetup, "Header & Footer", "Edit the header, footer and page numbers").clicked() {
                self.dialog = Dialog::PageSetup(Box::new(self.doc.settings.clone()));
            }
        });
        group(ui, "Text", |ui| {
            stack(ui, |ui| {
                if small(ui, Icon::Date, "Date", "Insert today's date").clicked() {
                    self.type_text(&crate::settings::today());
                }
                if small(ui, Icon::HLine, "Horizontal Line", "Insert a horizontal line").clicked() {
                    self.insert_block(Block::Rule);
                }
            });
        });
        group(ui, "Symbols", |ui| {
            big_menu(ui, Icon::Glyph("Ω"), "Symbol", "Insert a symbol", |ui| {
                egui::Grid::new("syms").spacing(vec2(2.0, 2.0)).show(ui, |ui| {
                    for (i, s) in SYMBOLS.iter().enumerate() {
                        if ui.add(egui::Button::new(RichText::new(*s).size(15.0)).min_size(vec2(26.0, 26.0))).clicked() {
                            self.type_text(s);
                            ui.close();
                        }
                        if i % 8 == 7 {
                            ui.end_row();
                        }
                    }
                });
            });
        });
    }

    fn set_settings(&mut self, f: impl FnOnce(&mut DocSettings)) {
        self.snapshot(EditKind::Other);
        f(&mut self.doc.settings);
        self.changed();
    }

    fn rb_design(&mut self, ui: &mut Ui) {
        group(ui, "Document Formatting", |ui| {
            let cur = self.doc.settings.style_set;
            let picked = ribbon::gallery(
                ui,
                "doc-sets",
                &StyleSet::ALL,
                4,
                vec2(84.0, 64.0),
                |s| s == cur,
                |s| s.label().to_string(),
                |ui, r, s| {
                    let p = pal(ui.ctx());
                    let painter = ui.painter_at(r);
                    painter.rect_filled(r.shrink(1.0), 0.0, egui::Color32::WHITE);
                    let t = s.def(ParaStyle::Title);
                    let h = s.def(ParaStyle::H1);
                    let (tf, _) = crate::theme::family(&t.font, t.bold, t.italic);
                    let (hf, _) = crate::theme::family(&h.font, h.bold, h.italic);
                    painter.text(egui::pos2(r.left() + 6.0, r.top() + 12.0), Align2::LEFT_CENTER, "Title", FontId::new(14.0, tf), c32(t.color));
                    painter.text(egui::pos2(r.left() + 6.0, r.top() + 28.0), Align2::LEFT_CENTER, "Heading 1", FontId::new(9.5, hf), c32(h.color));
                    for i in 0..3 {
                        let y = r.top() + 38.0 + i as f32 * 5.0;
                        painter.hline(r.left() + 6.0..=r.right() - 6.0 - i as f32 * 8.0, y, crate::theme::stroke(1.0, p.strong_line));
                    }
                },
            );
            if let Some(s) = picked {
                self.set_settings(|d| d.style_set = s);
            }
        });
        group(ui, "Page Background", |ui| {
            stack(ui, |ui| {
                if let Some(c) = widgets::color_pick(ui, "doc-pagecolor", "Page Color", self.doc.settings.page_color, true, "Page colour") {
                    self.set_settings(|d| d.page_color = c);
                }
                small_menu(ui, Some(Icon::Glyph("W")), "Watermark", "Text shown faintly behind each page", |ui| {
                    for w in ["DRAFT", "CONFIDENTIAL", "SAMPLE", "DO NOT COPY"] {
                        if ui.radio(self.doc.settings.watermark == w, w).clicked() {
                            self.set_settings(|d| d.watermark = w.into());
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button("Remove Watermark").clicked() {
                        self.set_settings(|d| d.watermark.clear());
                        ui.close();
                    }
                });
            });
        });
    }

    fn rb_layout(&mut self, ui: &mut Ui) {
        let (_, launch) = group_l(ui, "Page Setup", true, |ui| {
            big_menu(ui, Icon::Margins, "Margins", "Page margins", |ui| {
                for (name, m) in MARGIN_PRESETS {
                    let cur = &self.doc.settings.page.margins;
                    let on = (cur.top - m.top).abs() < 0.01 && (cur.left - m.left).abs() < 0.01 && (cur.right - m.right).abs() < 0.01;
                    let text = format!("{name}    Top {} in   Left {} in   Right {} in", m.top, m.left, m.right);
                    if ui.radio(on, text).clicked() {
                        let m = m.clone();
                        self.set_settings(|d| d.page.margins = m);
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Custom Margins…").clicked() {
                    self.dialog = Dialog::PageSetup(Box::new(self.doc.settings.clone()));
                    ui.close();
                }
            });
            big_menu(ui, Icon::Orientation, "Orientation", "Portrait or landscape pages", |ui| {
                let land = self.doc.settings.page.landscape;
                if ui.radio(!land, "Portrait").clicked() {
                    self.set_settings(|d| d.page.landscape = false);
                    ui.close();
                }
                if ui.radio(land, "Landscape").clicked() {
                    self.set_settings(|d| d.page.landscape = true);
                    ui.close();
                }
            });
            big_menu(ui, Icon::PageSize, "Size", "Paper size", |ui| {
                for p in PAPER_SIZES {
                    if ui.radio(p.id == self.doc.settings.page.size, format!("{}    {} × {} in", p.label, p.width, p.height)).clicked() {
                        self.set_settings(|d| {
                            d.page.size = p.id.into();
                            d.page.width = p.width;
                            d.page.height = p.height;
                        });
                        ui.close();
                    }
                }
            });
            stack(ui, |ui| {
                if small(ui, Icon::PageBreak, "Breaks", "Insert a page break").clicked() {
                    self.insert_block(Block::PageBreak);
                }
            });
        });
        if launch {
            self.dialog = Dialog::PageSetup(Box::new(self.doc.settings.clone()));
        }
        group(ui, "Paragraph", |ui| {
            let p = self.cur_para().cloned().unwrap_or_default();
            let def = self.doc.settings.style_set.def(p.style);
            egui::Grid::new("doc-para-sp").num_columns(3).spacing(vec2(6.0, 4.0)).show(ui, |ui| {
                ui.label(RichText::new("Indent").strong().size(11.5));
                ui.label("");
                ui.end_row();
                ui.label("Left");
                let mut ind = p.indent;
                if ui.add(egui::DragValue::new(&mut ind).range(0.0..=400.0).speed(1.0).suffix(" pt")).changed() {
                    self.format_paras(&move |q| q.indent = ind);
                }
                ui.end_row();
                ui.label("First line");
                let mut fl = p.first_line;
                if ui.add(egui::DragValue::new(&mut fl).range(-200.0..=200.0).speed(1.0).suffix(" pt")).changed() {
                    self.format_paras(&move |q| q.first_line = fl);
                }
                ui.end_row();
            });
            ui.add_space(8.0);
            egui::Grid::new("doc-para-sp2").num_columns(2).spacing(vec2(6.0, 4.0)).show(ui, |ui| {
                ui.label(RichText::new("Spacing").strong().size(11.5));
                ui.label("");
                ui.end_row();
                ui.label("Before");
                let mut b = p.space_before.unwrap_or(def.before);
                if ui.add(egui::DragValue::new(&mut b).range(0.0..=200.0).speed(0.5).suffix(" pt")).changed() {
                    self.format_paras(&move |q| q.space_before = Some(b));
                }
                ui.end_row();
                ui.label("After");
                let mut a = p.space_after.unwrap_or(def.after);
                if ui.add(egui::DragValue::new(&mut a).range(0.0..=200.0).speed(0.5).suffix(" pt")).changed() {
                    self.format_paras(&move |q| q.space_after = Some(a));
                }
                ui.end_row();
            });
        });
    }

    fn rb_references(&mut self, ui: &mut Ui) {
        group(ui, "Table of Contents", |ui| {
            let has = self.has_toc();
            big_menu(ui, Icon::Toc, "Table of Contents", "A list of the headings with their page numbers", |ui| {
                for (depth, label) in [(1u8, "Headings 1"), (2, "Headings 1 and 2"), (3, "Headings 1 to 3 (standard)"), (4, "Headings 1 to 4")] {
                    if ui.button(format!("{} table: {label}", if has { "Rebuild" } else { "Insert" })).clicked() {
                        self.toc_depth = depth;
                        self.insert_toc(ui.ctx(), depth);
                        ui.close();
                    }
                }
                ui.separator();
                if ui.add_enabled(has, egui::Button::new("Remove Table of Contents")).clicked() {
                    self.remove_toc();
                    ui.close();
                }
            });
            stack(ui, |ui| {
                if small_enabled(ui, has, Icon::Recalc, "Update Table", "Refresh the headings and page numbers").clicked() {
                    let d = self.toc_depth;
                    self.update_toc(ui.ctx(), d);
                }
            });
        });
        group(ui, "Captions", |ui| {
            stack(ui, |ui| {
                if small(ui, Icon::Picture, "Insert Caption", "Add a numbered caption below a figure or table").clicked() {
                    let n = self.doc.blocks.iter().filter_map(|b| b.para()).filter(|p| p.text().starts_with("Figure ")).count() + 1;
                    let mut p = Paragraph::new(&format!("Figure {n}: "));
                    p.runs[0].fmt.italic = true;
                    p.runs[0].fmt.size = Some(9.0);
                    p.runs[0].fmt.color = Some(affice_core::Color::rgb(0x44, 0x54, 0x6a));
                    self.insert_block(Block::Para(p));
                    // the caret goes to the paragraph after the inserted one; step back into the caption
                    if self.caret.p > 0 {
                        self.caret.p -= 1;
                        self.caret.ch = self.para_len(self.caret.p);
                        self.anchor = self.caret;
                    }
                }
            });
        });
    }

    fn rb_review(&mut self, ui: &mut Ui) {
        group(ui, "Proofing", |ui| {
            if big(ui, Icon::Spelling, "Spelling", "Check the spelling of the document (F7)").clicked() {
                self.open_spelling();
            }
            if big(ui, Icon::Glyph("123"), "Word Count", "Count words, characters and paragraphs").clicked() {
                self.dialog = Dialog::WordCount;
            }
        });
        group(ui, "Properties", |ui| {
            if big(ui, Icon::Info, "Document Info", "Title and author").clicked() {
                self.dialog = Dialog::PageSetup(Box::new(self.doc.settings.clone()));
            }
        });
    }

    fn rb_view(&mut self, ui: &mut Ui) {
        group(ui, "Show", |ui| {
            stack(ui, |ui| {
                ui.checkbox(&mut self.show_outline, "Navigation Pane");
            });
        });
        group(ui, "Zoom", |ui| {
            big_menu(ui, Icon::Zoom, "Zoom", "Zoom level", |ui| {
                for z in [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0] {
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
    }

    fn rb_table(&mut self, ui: &mut Ui) {
        group(ui, "Rows & Columns", |ui| {
            big_menu(ui, Icon::DeleteCells, "Delete", "Delete rows, columns or the table", |ui| {
                for (op, l) in [(TableOp::DeleteRow, "Delete Rows"), (TableOp::DeleteCol, "Delete Columns"), (TableOp::DeleteTable, "Delete Table")] {
                    if ui.button(l).clicked() {
                        self.table_op(op);
                        ui.close();
                    }
                }
            });
            if big(ui, Icon::InsertCells, "Insert Above", "Insert a row above").clicked() {
                self.table_op(TableOp::RowAbove);
            }
            stack(ui, |ui| {
                if small(ui, Icon::InsertCells, "Insert Below", "Insert a row below").clicked() {
                    self.table_op(TableOp::RowBelow);
                }
                if small(ui, Icon::InsertCells, "Insert Left", "Insert a column to the left").clicked() {
                    self.table_op(TableOp::ColLeft);
                }
                if small(ui, Icon::InsertCells, "Insert Right", "Insert a column to the right").clicked() {
                    self.table_op(TableOp::ColRight);
                }
            });
        });
        group(ui, "Table Style", |ui| {
            stack(ui, |ui| {
                if small(ui, Icon::Table, "Header Row", "Show the first row as a header").clicked() {
                    self.table_op(TableOp::ToggleHeader);
                }
                if small(ui, Icon::Borders, "Borders", "Show or hide the table borders").clicked() {
                    self.table_op(TableOp::ToggleBorders);
                }
            });
        });
    }
}

/// A grid for choosing a table size by pointing; returns (rows, cols) when clicked.
pub fn table_picker(ui: &mut Ui) -> Option<(usize, usize)> {
    let p = pal(ui.ctx());
    let id = ui.id().with("tp");
    let (cols, rows) = (10usize, 8usize);
    let cell = 16.0;
    let hover: (usize, usize) = ui.data(|d| d.get_temp(id)).unwrap_or((0, 0));
    ui.label(if hover.0 > 0 { format!("{} × {} Table", hover.1, hover.0) } else { "Insert Table".into() });
    let (rect, resp) = ui.allocate_exact_size(vec2(cols as f32 * (cell + 2.0), rows as f32 * (cell + 2.0)), Sense::click());
    let mut h = (0, 0);
    if let Some(pos) = resp.hover_pos() {
        let c = ((pos.x - rect.left()) / (cell + 2.0)) as usize + 1;
        let r = ((pos.y - rect.top()) / (cell + 2.0)) as usize + 1;
        h = (r.min(rows), c.min(cols));
    }
    ui.data_mut(|d| d.insert_temp(id, h));
    for r in 0..rows {
        for c in 0..cols {
            let cr = egui::Rect::from_min_size(rect.min + vec2(c as f32 * (cell + 2.0), r as f32 * (cell + 2.0)), vec2(cell, cell));
            let on = r < h.0 && c < h.1;
            ui.painter().rect_filled(cr, 0.0, if on { p.accent_soft } else { p.panel });
            ui.painter().rect_stroke(cr, 0.0, crate::theme::stroke(1.0, if on { p.accent } else { p.strong_line }), egui::StrokeKind::Inside);
        }
    }
    if resp.clicked() && h.0 > 0 {
        Some(h)
    } else {
        None
    }
}
