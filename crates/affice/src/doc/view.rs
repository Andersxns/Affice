//! Document view: the paged canvas, keyboard and mouse input, toolbar, menus and dialogs.

use super::layout::{self, page_top, DocLayout, PRef, GAP, PX_PER_PT};
use super::{DocTab, EditKind, Pos, TableOp};
use crate::images::ImageCache;
use crate::theme::{c32, pal, FONT_CHOICES};
use crate::widgets::{self, sep, style_toggle, toggle, tool, tool_enabled};
use affice_docs::model::*;
use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Event, Key, Modifiers, Rect, Sense, Ui};

pub enum Dialog {
    None,
    PageSetup(Box<DocSettings>),
    Table { rows: usize, cols: usize, header: bool },
    Link { text: String, url: String },
    ImageSize { block: usize, w: f32, h: f32, keep: bool, ratio: f32, alt: String },
    WordCount,
}

const SIZES: [f32; 16] = [8.0, 9.0, 10.0, 10.5, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 32.0, 36.0, 48.0, 72.0];

impl DocTab {
    fn k(&self) -> f32 {
        self.zoom * PX_PER_PT
    }

    fn layout_now(&mut self, ctx: &egui::Context) {
        let k = self.k();
        let stale = match &self.cache {
            Some((g, z, _)) => *g != self.generation || (*z - k).abs() > 1e-4,
            None => true,
        };
        if stale {
            let l = ctx.fonts_mut(|f| layout::layout(&self.doc, k, f));
            self.cache = Some((self.generation, k, l));
        }
    }

    fn lay(&self) -> &DocLayout {
        &self.cache.as_ref().unwrap().2
    }

    // ---------------------------------------------------------------- toolbar

    pub fn toolbar(&mut self, ui: &mut Ui) {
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
            let cur_style = self.cur_para().map(|p| p.style).unwrap_or_default();
            egui::ComboBox::from_id_salt("doc-style").width(96.0).selected_text(cur_style.label()).show_ui(ui, |ui| {
                for s in ParaStyle::ALL.iter() {
                    if ui.selectable_label(*s == cur_style, s.label()).clicked() {
                        self.set_style(*s);
                        acted = true;
                    }
                }
            });
            let fmt = self.caret_fmt();
            let def = self.doc.settings.style_set.def(cur_style);
            let font = fmt.font.clone().unwrap_or(def.font.clone());
            egui::ComboBox::from_id_salt("doc-font").width(92.0).selected_text(&font).show_ui(ui, |ui| {
                for f in FONT_CHOICES {
                    if ui.selectable_label(font == *f, *f).clicked() {
                        let f = f.to_string();
                        self.format_chars(&move |c| c.font = Some(f.clone()));
                        acted = true;
                    }
                }
            });
            let size = fmt.size.unwrap_or(def.size);
            egui::ComboBox::from_id_salt("doc-size").width(44.0).selected_text(format!("{size}")).show_ui(ui, |ui| {
                for s in SIZES {
                    if ui.selectable_label((size - s).abs() < 0.01, format!("{s}")).clicked() {
                        self.format_chars(&move |c| c.size = Some(s));
                        acted = true;
                    }
                }
            });
            sep(ui);
            if style_toggle(ui, fmt.bold || def.bold, 'B', "Bold (Ctrl+B)").clicked() {
                self.toggle(|f| f.bold, |f, v| f.bold = v);
                acted = true;
            }
            if style_toggle(ui, fmt.italic || def.italic, 'I', "Italic (Ctrl+I)").clicked() {
                self.toggle(|f| f.italic, |f, v| f.italic = v);
                acted = true;
            }
            if style_toggle(ui, fmt.underline, 'U', "Underline (Ctrl+U)").clicked() {
                self.toggle(|f| f.underline, |f, v| f.underline = v);
                acted = true;
            }
            if style_toggle(ui, fmt.strike, 'S', "Strikethrough").clicked() {
                self.toggle(|f| f.strike, |f, v| f.strike = v);
                acted = true;
            }
            if let Some(c) = widgets::color_pick(ui, "doc-color", "Color", fmt.color, true, "Text colour") {
                self.format_chars(&move |f| f.color = c);
                acted = true;
            }
            if let Some(c) = widgets::color_pick(ui, "doc-hl", "Highlight", fmt.highlight, true, "Highlight colour") {
                self.format_chars(&move |f| f.highlight = c);
                acted = true;
            }
            sep(ui);
            let align = self.cur_para().and_then(|p| p.align).unwrap_or(def.align);
            for (a, label, tip) in [
                (Align::Left, "Left", "Align left (Ctrl+L)"),
                (Align::Center, "Center", "Center (Ctrl+E)"),
                (Align::Right, "Right", "Align right (Ctrl+R)"),
                (Align::Justify, "Justify", "Justify (Ctrl+J)"),
            ] {
                if toggle(ui, align == a, label, tip).clicked() {
                    self.format_paras(&move |p| p.align = Some(a));
                    acted = true;
                }
            }
            sep(ui);
            let list = self.cur_para().and_then(|p| p.list.map(|l| l.kind));
            if toggle(ui, list == Some(ListKind::Bullet), "Bullets", "Bulleted list").clicked() {
                self.toggle_list(ListKind::Bullet);
                acted = true;
            }
            if toggle(ui, list == Some(ListKind::Number), "Numbers", "Numbered list").clicked() {
                self.toggle_list(ListKind::Number);
                acted = true;
            }
            if tool(ui, "Outdent", "Decrease indent (Shift+Tab)").clicked() {
                self.indent(-1);
                acted = true;
            }
            if tool(ui, "Indent", "Increase indent (Tab)").clicked() {
                self.indent(1);
                acted = true;
            }
            sep(ui);
            if tool(ui, "Table", "Insert table").clicked() {
                self.dialog = Dialog::Table { rows: 3, cols: 3, header: true };
            }
            if tool(ui, "Image", "Insert image").clicked() {
                self.pick_image();
                acted = true;
            }
            if tool(ui, "Link", "Insert link (Ctrl+K)").clicked() {
                self.open_link_dialog();
            }
        });
        if acted {
            self.refocus(ui.ctx());
        }
    }

    pub fn refocus(&self, ctx: &egui::Context) {
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("doc-canvas")));
    }

    fn pick_image(&mut self) {
        if let Some(path) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "gif", "bmp", "webp"]).pick_file() {
            if let Ok(data) = std::fs::read(path) {
                self.insert_image(data);
            }
        }
    }

    fn open_link_dialog(&mut self) {
        let text = self.selected_text();
        let (a, _) = self.sel();
        let url = self.refs.get(a.p).and_then(|r| layout::para(&self.doc, *r)).and_then(|p| p.fmt_at(a.ch + 1).link).unwrap_or_default();
        self.dialog = Dialog::Link { text, url };
    }

    // ---------------------------------------------------------------- menus

    pub fn menu_edit(&mut self, ui: &mut Ui) {
        if ui.add_enabled(self.can_undo(), egui::Button::new("Undo").shortcut_text("Ctrl+Z")).clicked() {
            self.undo();
        }
        if ui.add_enabled(self.can_redo(), egui::Button::new("Redo").shortcut_text("Ctrl+Y")).clicked() {
            self.redo();
        }
        ui.separator();
        if ui.add(egui::Button::new("Cut").shortcut_text("Ctrl+X")).clicked() {
            if let Some(t) = self.cut() {
                ui.ctx().copy_text(t);
            }
        }
        if ui.add(egui::Button::new("Copy").shortcut_text("Ctrl+C")).clicked() {
            if let Some(t) = self.copy() {
                ui.ctx().copy_text(t);
            }
        }
        if ui.add(egui::Button::new("Paste").shortcut_text("Ctrl+V")).clicked() {
            self.refocus(ui.ctx());
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        if ui.add(egui::Button::new("Select All").shortcut_text("Ctrl+A")).clicked() {
            self.select_all();
            self.refocus(ui.ctx());
        }
        ui.separator();
        if ui.add(egui::Button::new("Find and Replace…").shortcut_text("Ctrl+F")).clicked() {
            self.find.open = true;
            self.find.focus = true;
        }
    }

    pub fn menu_view(&mut self, ui: &mut Ui) {
        if ui.checkbox(&mut self.show_outline, "Outline").clicked() {
            ui.close();
        }
        ui.separator();
        for z in [0.5, 0.75, 1.0, 1.25, 1.5, 2.0] {
            if ui.radio(((self.zoom - z) as f32).abs() < 0.01, format!("{:.0}%", z * 100.0)).clicked() {
                self.zoom = z;
                ui.close();
            }
        }
    }

    pub fn menu_insert(&mut self, ui: &mut Ui) {
        if ui.button("Table…").clicked() {
            self.dialog = Dialog::Table { rows: 3, cols: 3, header: true };
        }
        if ui.button("Image…").clicked() {
            ui.close();
            self.pick_image();
        }
        if ui.add(egui::Button::new("Link…").shortcut_text("Ctrl+K")).clicked() {
            self.open_link_dialog();
        }
        ui.separator();
        if ui.add(egui::Button::new("Page Break").shortcut_text("Ctrl+Enter")).clicked() {
            self.insert_block(Block::PageBreak);
        }
        if ui.button("Horizontal Line").clicked() {
            self.insert_block(Block::Rule);
        }
        ui.separator();
        if ui.button("Date").clicked() {
            self.type_text(&crate::settings::today());
        }
        ui.menu_button("Symbol", |ui| {
            egui::Grid::new("syms").show(ui, |ui| {
                for (i, s) in [
                    "©", "®", "™", "§", "¶", "†", "‡", "•", "…", "—", "–", "°", "±", "×", "÷", "≠", "≤", "≥", "∞", "€", "£", "¥", "¢", "→", "←", "↑", "↓", "✓",
                    "α", "β", "π", "Σ",
                ]
                .iter()
                .enumerate()
                {
                    if ui.button(*s).clicked() {
                        self.type_text(s);
                        ui.close();
                    }
                    if i % 8 == 7 {
                        ui.end_row();
                    }
                }
            });
        });
        ui.separator();
        if ui.button("Checklist").clicked() {
            self.toggle_checklist();
        }
    }

    pub fn menu_format(&mut self, ui: &mut Ui) {
        ui.menu_button("Paragraph Style", |ui| {
            for s in ParaStyle::ALL.iter() {
                if ui.button(s.label()).clicked() {
                    self.set_style(*s);
                    ui.close();
                }
            }
        });
        ui.menu_button("Text", |ui| {
            if ui.add(egui::Button::new("Bold").shortcut_text("Ctrl+B")).clicked() {
                self.toggle(|f| f.bold, |f, v| f.bold = v);
            }
            if ui.add(egui::Button::new("Italic").shortcut_text("Ctrl+I")).clicked() {
                self.toggle(|f| f.italic, |f, v| f.italic = v);
            }
            if ui.add(egui::Button::new("Underline").shortcut_text("Ctrl+U")).clicked() {
                self.toggle(|f| f.underline, |f, v| f.underline = v);
            }
            if ui.button("Strikethrough").clicked() {
                self.toggle(|f| f.strike, |f, v| f.strike = v);
            }
            if ui.button("Code").clicked() {
                self.toggle(|f| f.code, |f, v| f.code = v);
            }
            if ui.button("Superscript").clicked() {
                let on = self.caret_fmt().script <= 0;
                self.format_chars(&move |f| f.script = if on { 1 } else { 0 });
            }
            if ui.button("Subscript").clicked() {
                let on = self.caret_fmt().script >= 0;
                self.format_chars(&move |f| f.script = if on { -1 } else { 0 });
            }
            ui.separator();
            if ui.button("UPPERCASE").clicked() {
                self.change_case(true);
            }
            if ui.button("lowercase").clicked() {
                self.change_case(false);
            }
        });
        ui.menu_button("Line Spacing", |ui| {
            for (v, l) in [(1.0, "Single"), (1.15, "1.15"), (1.5, "1.5"), (2.0, "Double")] {
                if ui.button(l).clicked() {
                    self.format_paras(&move |p| p.line_height = Some(v));
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Add space before").clicked() {
                self.format_paras(&|p| p.space_before = Some(12.0));
            }
            if ui.button("Remove space before").clicked() {
                self.format_paras(&|p| p.space_before = Some(0.0));
            }
            if ui.button("Add space after").clicked() {
                self.format_paras(&|p| p.space_after = Some(12.0));
            }
            if ui.button("Remove space after").clicked() {
                self.format_paras(&|p| p.space_after = Some(0.0));
            }
        });
        ui.menu_button("Lists", |ui| {
            if ui.button("Bulleted").clicked() {
                self.toggle_list(ListKind::Bullet);
            }
            if ui.button("Numbered").clicked() {
                self.toggle_list(ListKind::Number);
            }
            if ui.button("Checklist").clicked() {
                self.toggle_checklist();
            }
        });
        ui.menu_button("Document Styles", |ui| {
            for s in [StyleSet::Standard, StyleSet::Classic, StyleSet::Modern, StyleSet::Academic] {
                if ui.radio(self.doc.settings.style_set == s, s.label()).clicked() {
                    self.snapshot(EditKind::Other);
                    self.doc.settings.style_set = s;
                    self.changed();
                    ui.close();
                }
            }
        });
        if ui.button("Clear Formatting").clicked() {
            self.clear_format();
        }
        ui.separator();
        if ui.button("Page Setup…").clicked() {
            self.dialog = Dialog::PageSetup(Box::new(self.doc.settings.clone()));
        }
        ui.separator();
        let in_table = self.cur_cell().is_some();
        ui.add_enabled_ui(in_table, |ui| {
            ui.menu_button("Table", |ui| {
                for (op, l) in [
                    (TableOp::RowAbove, "Insert Row Above"),
                    (TableOp::RowBelow, "Insert Row Below"),
                    (TableOp::ColLeft, "Insert Column Left"),
                    (TableOp::ColRight, "Insert Column Right"),
                    (TableOp::DeleteRow, "Delete Row"),
                    (TableOp::DeleteCol, "Delete Column"),
                    (TableOp::ToggleHeader, "Header Row"),
                    (TableOp::ToggleBorders, "Borders"),
                    (TableOp::DeleteTable, "Delete Table"),
                ] {
                    if ui.button(l).clicked() {
                        self.table_op(op);
                        ui.close();
                    }
                }
            });
        });
    }

    pub fn menu_tools(&mut self, ui: &mut Ui) {
        if ui.button("Word Count").clicked() {
            self.dialog = Dialog::WordCount;
        }
    }

    fn change_case(&mut self, upper: bool) {
        if !self.has_sel() {
            return;
        }
        self.snapshot(EditKind::Other);
        let (a, b) = self.sel();
        for i in a.p..=b.p {
            let r = self.refs[i];
            if let Some(p) = layout::para_mut(&mut self.doc, r) {
                let from = if i == a.p { a.ch } else { 0 };
                let to = if i == b.p { b.ch } else { p.len() };
                let mut off = 0;
                for run in &mut p.runs {
                    let n = run.text.chars().count();
                    let s = from.max(off);
                    let e = to.min(off + n);
                    if s < e {
                        let chars: Vec<char> = run.text.chars().collect();
                        let mid: String = chars[s - off..e - off].iter().collect();
                        let mid = if upper { mid.to_uppercase() } else { mid.to_lowercase() };
                        run.text = chars[..s - off].iter().collect::<String>() + &mid + &chars[e - off..].iter().collect::<String>();
                    }
                    off += n;
                }
            }
        }
        self.changed();
    }

    // ---------------------------------------------------------------- side panels

    pub fn side_panels(&mut self, ctx: &egui::Context) {
        if self.find.open {
            egui::TopBottomPanel::top("doc-find")
                .frame(egui::Frame::new().fill(pal(ctx).panel).inner_margin(egui::Margin::symmetric(8, 4)).stroke(crate::theme::stroke(1.0, pal(ctx).hairline)))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Find");
                        let r = ui.add(egui::TextEdit::singleline(&mut self.find.query).desired_width(180.0));
                        if self.find.focus {
                            r.request_focus();
                            self.find.focus = false;
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            self.find_next(ui.input(|i| i.modifiers.shift));
                            r.request_focus();
                        }
                        ui.label("Replace with");
                        ui.add(egui::TextEdit::singleline(&mut self.find.replace).desired_width(150.0));
                        ui.checkbox(&mut self.find.match_case, "Match case");
                        if ui.button("Previous").clicked() {
                            self.find_next(true);
                        }
                        if ui.button("Next").clicked() {
                            self.find_next(false);
                        }
                        if ui.button("Replace").clicked() {
                            self.replace_one();
                        }
                        if ui.button("Replace All").clicked() {
                            self.replace_all();
                        }
                        ui.label(egui::RichText::new(&self.find.message).color(pal(ui.ctx()).muted));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if tool(ui, "Close", "Close (Esc)").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                                self.find.open = false;
                                self.refocus(ui.ctx());
                            }
                        });
                    });
                });
        }
        if self.show_outline {
            egui::SidePanel::left("doc-outline")
                .resizable(true)
                .default_width(200.0)
                .frame(egui::Frame::new().fill(pal(ctx).panel).inner_margin(8).stroke(crate::theme::stroke(1.0, pal(ctx).hairline)))
                .show(ctx, |ui| {
                    widgets::heading(ui, "Outline");
                    ui.add_space(4.0);
                    let items = self.doc.outline();
                    if items.is_empty() {
                        ui.label(egui::RichText::new("Headings appear here.").color(pal(ui.ctx()).muted));
                    }
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for (b, level, text) in items {
                            ui.horizontal(|ui| {
                                ui.add_space(level.saturating_sub(1) as f32 * 12.0);
                                if ui.add(egui::Label::new(text).sense(Sense::click()).truncate()).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    self.go_to_block(b);
                                    self.refocus(ui.ctx());
                                }
                            });
                        }
                    });
                });
        }
    }

    // ---------------------------------------------------------------- status

    pub fn status(&self, ui: &mut Ui) {
        let (words, chars) = self.doc.word_count();
        let page = self.cache.as_ref().and_then(|(_, _, l)| l.caret(self.caret.p, self.caret.ch).map(|r| l.page_of_y(r.center().y) + 1)).unwrap_or(1);
        let pages = self.cache.as_ref().map(|c| c.2.pages).unwrap_or(1);
        ui.label(format!("Page {page} of {pages}"));
        sep(ui);
        ui.label(format!("{words} words, {chars} characters"));
        if self.has_sel() {
            let t = self.selected_text();
            sep(ui);
            ui.label(format!("{} selected", t.split_whitespace().count()));
        }
    }

    // ---------------------------------------------------------------- dialogs

    pub fn dialogs(&mut self, ctx: &egui::Context) {
        let mut close = false;
        let mut apply: Option<Box<dyn FnOnce(&mut DocTab)>> = None;
        match &mut self.dialog {
            Dialog::None => {}
            Dialog::WordCount => {
                let (w, c) = self.doc.word_count();
                let paras = self.doc.blocks.iter().filter(|b| matches!(b, Block::Para(p) if !p.is_empty())).count();
                let pages = self.cache.as_ref().map(|c| c.2.pages).unwrap_or(1);
                let no_space = self.doc.plain_text().chars().filter(|c| !c.is_whitespace()).count();
                modal(ctx, "Word Count", &mut close, |ui| {
                    egui::Grid::new("wc").num_columns(2).spacing([24.0, 4.0]).show(ui, |ui| {
                        widgets::row(ui, "Pages", |ui| {
                            ui.label(pages.to_string());
                        });
                        widgets::row(ui, "Words", |ui| {
                            ui.label(w.to_string());
                        });
                        widgets::row(ui, "Characters", |ui| {
                            ui.label(c.to_string());
                        });
                        widgets::row(ui, "Characters (no spaces)", |ui| {
                            ui.label(no_space.to_string());
                        });
                        widgets::row(ui, "Paragraphs", |ui| {
                            ui.label(paras.to_string());
                        });
                    });
                    false
                });
            }
            Dialog::Table { rows, cols, header } => {
                let (r, c, h) = (rows, cols, header);
                let ok = modal(ctx, "Insert Table", &mut close, |ui| {
                    egui::Grid::new("tbl").num_columns(2).show(ui, |ui| {
                        widgets::row(ui, "Columns", |ui| {
                            ui.add(egui::DragValue::new(c).range(1..=20));
                        });
                        widgets::row(ui, "Rows", |ui| {
                            ui.add(egui::DragValue::new(r).range(1..=200));
                        });
                        widgets::row(ui, "", |ui| {
                            ui.checkbox(h, "Header row");
                        });
                    });
                    dialog_buttons(ui, "Insert")
                });
                if ok {
                    let (r, c, h) = (*r, *c, *h);
                    apply = Some(Box::new(move |t| t.insert_table(r, c, h)));
                    close = true;
                }
            }
            Dialog::Link { text, url } => {
                let (t, u) = (text, url);
                let ok = modal(ctx, "Link", &mut close, |ui| {
                    egui::Grid::new("lnk").num_columns(2).show(ui, |ui| {
                        widgets::row(ui, "Text", |ui| {
                            ui.add(egui::TextEdit::singleline(t).desired_width(260.0));
                        });
                        widgets::row(ui, "Address", |ui| {
                            ui.add(egui::TextEdit::singleline(u).desired_width(260.0).hint_text("https://"));
                        });
                    });
                    dialog_buttons(ui, "Apply")
                });
                if ok {
                    let (t, u) = (t.clone(), u.trim().to_string());
                    apply = Some(Box::new(move |d| d.apply_link(&t, &u)));
                    close = true;
                }
            }
            Dialog::ImageSize { block, w, h, keep, ratio, alt } => {
                let b = *block;
                let ok = modal(ctx, "Image", &mut close, |ui| {
                    egui::Grid::new("img").num_columns(2).show(ui, |ui| {
                        widgets::row(ui, "Width", |ui| {
                            if widgets::num(ui, w, 8.0..=2000.0, 1.0, " pt").changed() && *keep {
                                *h = *w / *ratio;
                            }
                        });
                        widgets::row(ui, "Height", |ui| {
                            if widgets::num(ui, h, 8.0..=2000.0, 1.0, " pt").changed() && *keep {
                                *w = *h * *ratio;
                            }
                        });
                        widgets::row(ui, "", |ui| {
                            ui.checkbox(keep, "Keep proportions");
                        });
                        widgets::row(ui, "Description", |ui| {
                            ui.add(egui::TextEdit::singleline(alt).desired_width(220.0));
                        });
                    });
                    dialog_buttons(ui, "Apply")
                });
                if ok {
                    let (w, h, alt) = (*w, *h, alt.clone());
                    apply = Some(Box::new(move |d| {
                        d.snapshot(EditKind::Other);
                        if let Some(Block::Image(img)) = d.doc.blocks.get_mut(b) {
                            img.width = w;
                            img.height = h;
                            img.alt = alt;
                        }
                        d.changed();
                    }));
                    close = true;
                }
            }
            Dialog::PageSetup(s) => {
                let ok = modal(ctx, "Page Setup", &mut close, |ui| {
                    page_setup_ui(ui, s);
                    dialog_buttons(ui, "Apply")
                });
                if ok {
                    let s = (**s).clone();
                    apply = Some(Box::new(move |d| {
                        d.snapshot(EditKind::Other);
                        d.doc.settings = s;
                        d.changed();
                    }));
                    close = true;
                }
            }
        }
        if close {
            self.dialog = Dialog::None;
            self.refocus(ctx);
        }
        if let Some(f) = apply {
            f(self);
        }
    }

    fn apply_link(&mut self, text: &str, url: &str) {
        self.snapshot(EditKind::Other);
        let link = if url.is_empty() { None } else { Some(url.to_string()) };
        if !self.has_sel() || self.selected_text() != text {
            let t = if text.is_empty() { url.to_string() } else { text.to_string() };
            if t.is_empty() {
                return;
            }
            let start = self.sel().0;
            self.insert_text_raw(&t);
            self.anchor = start;
        }
        let l = link.clone();
        let (a, b) = self.sel();
        for i in a.p..=b.p {
            let r = self.refs[i];
            if let Some(p) = layout::para_mut(&mut self.doc, r) {
                let from = if i == a.p { a.ch } else { 0 };
                let to = if i == b.p { b.ch } else { p.len() };
                p.format_range(from, to, &|f| f.link = l.clone());
            }
        }
        self.anchor = self.caret;
        self.changed();
    }

    // ---------------------------------------------------------------- canvas

    pub fn canvas(&mut self, ui: &mut Ui, images: &mut ImageCache) {
        let ctx = ui.ctx().clone();
        self.layout_now(&ctx);
        let p = pal(&ctx);
        let (page_w, page_h, pages) = {
            let l = self.lay();
            (l.page_w, l.page_h, l.pages)
        };
        let pad = 24.0;
        let id = egui::Id::new("doc-canvas");
        let mut scroll_target: Option<Rect> = None;
        let area = egui::ScrollArea::both().id_salt("doc-scroll").auto_shrink([false, false]);
        area.show_viewport(ui, |ui, viewport| {
            let total = vec2((page_w + pad * 2.0).max(ui.available_width()), pages as f32 * (page_h + GAP) - GAP + pad * 2.0);
            let (rect, _) = ui.allocate_exact_size(total, Sense::hover());
            let resp = ui.interact(rect, id, Sense::click_and_drag());
            if self.focus_next {
                resp.request_focus();
                self.focus_next = false;
            }
            let origin = rect.min.to_vec2() + vec2(((rect.width() - page_w) / 2.0).max(pad), pad);
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 0.0, p.desk);
            let visible = viewport.translate(rect.min.to_vec2());
            let l = &self.cache.as_ref().unwrap().2;
            let page_fill = self.doc.settings.page_color.map(c32).unwrap_or(Color32::WHITE);
            for pg in 0..l.pages {
                let r = Rect::from_min_size(pos2(0.0, page_top(l, pg)), vec2(page_w, page_h)).translate(origin);
                if !r.intersects(visible) {
                    continue;
                }
                painter.rect_filled(r.translate(vec2(0.0, 1.0)).expand(1.0), 0.0, Color32::from_black_alpha(28));
                painter.rect_filled(r, 0.0, page_fill);
                painter.rect_stroke(r, 0.0, crate::theme::stroke(1.0, Color32::from_gray(200)), egui::StrokeKind::Outside);
                if !self.doc.settings.watermark.is_empty() {
                    let g = painter.layout_no_wrap(
                        self.doc.settings.watermark.clone(),
                        egui::FontId::new(72.0 * l.k, crate::theme::family("Carlito", true, false).0),
                        Color32::from_black_alpha(22),
                    );
                    let angle = -0.6f32;
                    let c = r.center();
                    let half = g.size() / 2.0;
                    let rot = egui::emath::Rot2::from_angle(angle);
                    let pos = c - rot * half;
                    painter.add(egui::epaint::TextShape::new(pos, g, Color32::BLACK).with_angle(angle));
                }
            }
            // selection highlight
            let k = l.k;
            if self.has_sel() {
                let (a, b) = self.sel();
                for i in a.p..=b.p {
                    let len = self.para_len(i);
                    let from = if i == a.p { a.ch } else { 0 };
                    let to = if i == b.p { b.ch } else { len + 1 };
                    for r in l.range_rects(i, from, to) {
                        let r = r.translate(origin);
                        if r.intersects(visible) {
                            painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(0x2f, 0x5d, 0x8a, 60));
                        }
                    }
                }
            }
            for d in &l.decos {
                match d {
                    layout::Deco::Fill(r, c) => {
                        painter.rect_filled(r.translate(origin), 0.0, *c);
                    }
                    layout::Deco::Line(a, b, s) => {
                        painter.line_segment([*a + origin, *b + origin], *s);
                    }
                    layout::Deco::Image(bi, r) => {
                        let r = r.translate(origin);
                        if !r.intersects(visible) {
                            continue;
                        }
                        if let Some(Block::Image(img)) = self.doc.blocks.get(*bi) {
                            match images.get(&ctx, &img.data) {
                                Some(tex) => {
                                    painter.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                }
                                None => {
                                    painter.rect_stroke(r, 0.0, crate::theme::stroke(1.0, Color32::GRAY), egui::StrokeKind::Inside);
                                }
                            }
                            if self.selected_image == Some(*bi) {
                                painter.rect_stroke(r, 0.0, crate::theme::stroke(1.5, p.accent), egui::StrokeKind::Outside);
                                painter.rect_filled(Rect::from_center_size(r.right_bottom(), vec2(8.0, 8.0)), 0.0, p.accent);
                            }
                        }
                    }
                    layout::Deco::Galley(pos, g) => {
                        painter.galley(*pos + origin, g.clone(), Color32::BLACK);
                    }
                }
            }
            for pb in &l.paras {
                let first = pb.frags.first().unwrap();
                let last = pb.frags.last().unwrap();
                let top = first.top + origin.y;
                let bottom = last.top + (last.g1 - last.g0) + origin.y;
                if bottom < visible.top() - 50.0 || top > visible.bottom() + 50.0 {
                    continue;
                }
                layout::paint_para(&painter, origin, pb, k);
            }
            // caret
            let focused = resp.has_focus();
            if let Some(cr) = l.caret(self.caret.p, self.caret.ch) {
                let cr = cr.translate(origin);
                if self.scroll_to_caret {
                    scroll_target = Some(cr.expand2(vec2(40.0, 30.0)));
                }
                if focused && self.selected_image.is_none() {
                    let t = ctx.input(|i| i.time);
                    let on = ((t - self.last_blink) * 2.0) as i64 % 2 == 0;
                    if on {
                        painter.line_segment([cr.center_top(), cr.center_bottom()], crate::theme::stroke(1.5, Color32::from_gray(20)));
                    }
                    ctx.request_repaint_after(std::time::Duration::from_millis(500));
                    ctx.output_mut(|o| o.ime = Some(egui::output::IMEOutput { rect, cursor_rect: cr }));
                }
            }
            self.handle_pointer(ui, &resp, origin, rect);
            if resp.has_focus() {
                ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false }));
                self.handle_keys(ui, visible.height());
            }
            if let Some(t) = scroll_target.take() {
                ui.scroll_to_rect(t, None);
                self.scroll_to_caret = false;
            }
        });
    }

    fn handle_pointer(&mut self, ui: &mut Ui, resp: &egui::Response, origin: egui::Vec2, _rect: Rect) {
        let ctx = ui.ctx().clone();
        let Some(pos) = resp.interact_pointer_pos().or(resp.hover_pos()) else { return };
        let cpos = pos - origin;
        let l = &self.cache.as_ref().unwrap().2;
        let over_image = l.images.iter().find(|(_, r)| r.contains(cpos)).map(|(b, r)| (*b, *r));
        let sel_rect = self.selected_image.and_then(|b| l.images.iter().find(|(bb, _)| *bb == b)).map(|(_, r)| *r);
        let on_handle = sel_rect.map(|r| Rect::from_center_size(r.right_bottom(), vec2(12.0, 12.0)).contains(cpos)).unwrap_or(false);
        let hit = l.hit(cpos);
        if on_handle {
            ctx.set_cursor_icon(CursorIcon::ResizeNwSe);
        } else if over_image.is_none() && resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::Text);
        }
        let k = l.k;
        // image resize drag
        if resp.drag_started() && on_handle {
            self.snapshot(EditKind::Other);
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("img-resize"), true));
        }
        let resizing = ctx.data(|d| d.get_temp::<bool>(egui::Id::new("img-resize"))).unwrap_or(false);
        if resizing {
            if resp.dragged() {
                if let Some(b) = self.selected_image {
                    if let Some(r) = sel_rect {
                        let content_w = self.doc.settings.page.content_width_pt();
                        if let Some(Block::Image(img)) = self.doc.blocks.get_mut(b) {
                            let ratio = img.width / img.height.max(1.0);
                            let new_w = ((cpos.x - r.left()) / k).clamp(16.0, content_w);
                            img.width = new_w;
                            img.height = new_w / ratio;
                            self.generation += 1;
                            self.dirty = true;
                        }
                    }
                }
            }
            if resp.drag_stopped() {
                ctx.data_mut(|d| d.remove::<bool>(egui::Id::new("img-resize")));
            }
            return;
        }
        if resp.double_clicked() {
            if let Some((b, _)) = over_image {
                if let Some(Block::Image(img)) = self.doc.blocks.get(b) {
                    self.dialog =
                        Dialog::ImageSize { block: b, w: img.width, h: img.height, keep: true, ratio: img.width / img.height.max(1.0), alt: img.alt.clone() };
                }
                return;
            }
            let (p, ch) = hit;
            let (a, b) = self.word_at(Pos { p, ch });
            self.anchor = Pos { p, ch: a };
            self.caret = Pos { p, ch: b };
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("doc-dbl"), ctx.input(|i| i.time)));
            return;
        }
        if resp.is_pointer_button_down_on() && ctx.input(|i| i.pointer.primary_pressed()) {
            resp.request_focus();
            self.last_blink = ctx.input(|i| i.time);
            if let Some((b, _)) = over_image {
                self.selected_image = Some(b);
                return;
            }
            self.selected_image = None;
            let (p, ch) = hit;
            let now = ctx.input(|i| i.time);
            let dbl = ctx.data(|d| d.get_temp::<f64>(egui::Id::new("doc-dbl"))).unwrap_or(-10.0);
            if now - dbl < 0.45 {
                // triple click: select the paragraph
                self.anchor = Pos { p, ch: 0 };
                self.caret = Pos { p, ch: self.para_len(p) };
                return;
            }
            let shift = ctx.input(|i| i.modifiers.shift);
            self.caret = Pos { p, ch };
            if !shift {
                self.anchor = self.caret;
            }
            self.pending = None;
            self.desired_x = None;
            if ctx.input(|i| i.modifiers.command) {
                if let Some(link) = self.cur_para().and_then(|pp| pp.fmt_at(ch + 1).link) {
                    ctx.open_url(egui::OpenUrl::new_tab(link));
                }
            }
        } else if resp.dragged() && self.selected_image.is_none() {
            let (p, ch) = hit;
            self.caret = Pos { p, ch };
            self.last_blink = ctx.input(|i| i.time);
        }
    }

    fn vertical(&mut self, dy: f32, extend: bool) {
        let l = &self.cache.as_ref().unwrap().2;
        let Some(cr) = l.caret(self.caret.p, self.caret.ch) else { return };
        let x = *self.desired_x.get_or_insert(cr.center().x);
        let y = if dy < 0.0 { cr.top() + dy } else { cr.bottom() + dy };
        let (p, ch) = l.hit(pos2(x, y));
        let new = Pos { p, ch };
        // hitting the same spot means we are at the first/last line: go to the edge
        if new == self.caret {
            if dy < 0.0 {
                self.caret.ch = 0;
            } else {
                self.caret.ch = self.para_len(self.caret.p);
            }
        } else {
            self.caret = new;
        }
        if !extend {
            self.anchor = self.caret;
        }
        self.scroll_to_caret = true;
    }

    fn line_edge(&mut self, end: bool, extend: bool) {
        let l = &self.cache.as_ref().unwrap().2;
        if let Some(pb) = l.paras.get(self.caret.p) {
            let (ri, start) = layout::row_of(&pb.galley, self.caret.ch);
            let row = &pb.galley.rows[ri];
            let mut ch = if end { start + row.char_count_excluding_newline() } else { start };
            if end && !row.ends_with_newline && ri + 1 < pb.galley.rows.len() && ch > start {
                // stay before the wrapping space
                ch -= 1;
            }
            self.caret.ch = ch;
        }
        if !extend {
            self.anchor = self.caret;
        }
        self.desired_x = None;
    }

    fn handle_keys(&mut self, ui: &mut Ui, view_h: f32) {
        let ctx = ui.ctx().clone();
        let events = ui.input(|i| i.events.clone());
        let mut moved = false;
        for ev in events {
            let before = (self.caret, self.anchor);
            match ev {
                Event::Text(t) => {
                    if self.selected_image.is_some() {
                        continue;
                    }
                    if ui.input(|i| i.modifiers.command && !i.modifiers.alt) {
                        continue;
                    }
                    self.type_text(&t);
                    self.auto_format();
                }
                Event::Ime(egui::ImeEvent::Commit(t)) => self.type_text(&t),
                Event::Copy => {
                    if let Some(t) = self.copy() {
                        ctx.copy_text(t);
                    }
                }
                Event::Cut => {
                    if let Some(t) = self.cut() {
                        ctx.copy_text(t);
                    }
                }
                Event::Paste(t) => self.paste(&t),
                Event::Key { key, pressed: true, modifiers: m, .. } => {
                    self.key(key, m, view_h, &ctx);
                }
                _ => {}
            }
            if (self.caret, self.anchor) != before {
                moved = true;
            }
        }
        if moved {
            self.last_blink = ctx.input(|i| i.time);
            self.layout_now(&ctx);
        }
    }

    /// Markdown-style shortcuts at the start of a paragraph: "# ", "- ", "1. ", "> ".
    fn auto_format(&mut self) {
        if self.has_sel() || !matches!(self.cur_ref(), PRef::Block(_)) {
            return;
        }
        let Some(p) = self.cur_para() else { return };
        if p.style != ParaStyle::Normal || p.list.is_some() {
            return;
        }
        let text = p.text();
        if self.caret.ch != text.chars().count() {
            return;
        }
        let rule: Option<(usize, Box<dyn Fn(&mut Paragraph)>)> = match text.as_str() {
            "# " => Some((2, Box::new(|p| p.style = ParaStyle::H1))),
            "## " => Some((3, Box::new(|p| p.style = ParaStyle::H2))),
            "### " => Some((4, Box::new(|p| p.style = ParaStyle::H3))),
            "- " | "* " => Some((2, Box::new(|p| p.list = Some(ListInfo { kind: ListKind::Bullet, level: 0 })))),
            "1. " | "1) " => Some((3, Box::new(|p| p.list = Some(ListInfo { kind: ListKind::Number, level: 0 })))),
            "> " => Some((2, Box::new(|p| p.style = ParaStyle::Quote))),
            "[] " | "[ ] " => Some((text.chars().count(), Box::new(|p| p.checked = Some(false)))),
            _ => None,
        };
        if let Some((n, f)) = rule {
            self.snapshot(EditKind::Other);
            let r = self.cur_ref();
            if let Some(p) = layout::para_mut(&mut self.doc, r) {
                p.delete(0, n);
                f(p);
            }
            self.caret.ch = 0;
            self.anchor = self.caret;
            self.changed();
        }
    }

    fn key(&mut self, key: Key, m: Modifiers, view_h: f32, ctx: &egui::Context) {
        let cmd = m.command;
        let shift = m.shift;
        if let Some(b) = self.selected_image {
            match key {
                Key::Delete | Key::Backspace => {
                    self.snapshot(EditKind::Other);
                    self.doc.blocks.remove(b);
                    self.selected_image = None;
                    self.changed();
                }
                Key::Escape => self.selected_image = None,
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => {
                    self.selected_image = None;
                    self.go_to_block(b);
                }
                _ => {}
            }
            return;
        }
        match key {
            Key::Enter if cmd => self.insert_block(Block::PageBreak),
            Key::Enter if shift => self.soft_break(),
            Key::Enter => self.enter(),
            Key::Backspace => self.backspace(cmd || m.alt),
            Key::Delete => self.delete_forward(cmd || m.alt),
            Key::Tab => {
                if !self.tab_cell(shift) {
                    let is_list = self.cur_para().map(|p| p.list.is_some()).unwrap_or(false);
                    if is_list || self.caret.ch == 0 || shift {
                        self.indent(if shift { -1 } else { 1 });
                    } else {
                        self.type_text("\t");
                    }
                }
            }
            Key::ArrowLeft => self.move_h(-1, cmd || m.alt, shift),
            Key::ArrowRight => self.move_h(1, cmd || m.alt, shift),
            Key::ArrowUp => {
                self.layout_now(ctx);
                self.vertical(-3.0, shift)
            }
            Key::ArrowDown => {
                self.layout_now(ctx);
                self.vertical(3.0, shift)
            }
            Key::Home if cmd => self.doc_edge(false, shift),
            Key::End if cmd => self.doc_edge(true, shift),
            Key::Home => {
                self.layout_now(ctx);
                self.line_edge(false, shift)
            }
            Key::End => {
                self.layout_now(ctx);
                self.line_edge(true, shift)
            }
            Key::PageUp => {
                self.layout_now(ctx);
                self.vertical(-view_h * 0.9, shift)
            }
            Key::PageDown => {
                self.layout_now(ctx);
                self.vertical(view_h * 0.9, shift)
            }
            Key::Escape => {
                self.anchor = self.caret;
            }
            Key::A if cmd => self.select_all(),
            Key::Z if cmd && shift => self.redo(),
            Key::Z if cmd => self.undo(),
            Key::Y if cmd => self.redo(),
            Key::B if cmd => self.toggle(|f| f.bold, |f, v| f.bold = v),
            Key::I if cmd => self.toggle(|f| f.italic, |f, v| f.italic = v),
            Key::U if cmd => self.toggle(|f| f.underline, |f, v| f.underline = v),
            Key::K if cmd => self.open_link_dialog(),
            Key::L if cmd && shift => self.toggle_list(ListKind::Bullet),
            Key::L if cmd => self.format_paras(&|p| p.align = Some(Align::Left)),
            Key::E if cmd => self.format_paras(&|p| p.align = Some(Align::Center)),
            Key::R if cmd => self.format_paras(&|p| p.align = Some(Align::Right)),
            Key::J if cmd => self.format_paras(&|p| p.align = Some(Align::Justify)),
            Key::F if cmd => {
                self.find.open = true;
                self.find.focus = true;
                if self.has_sel() {
                    self.find.query = self.selected_text();
                }
            }
            Key::G if cmd => {
                self.find_next(shift);
            }
            Key::Num0 if cmd && m.alt => self.set_style(ParaStyle::Normal),
            Key::Num1 if cmd && m.alt => self.set_style(ParaStyle::H1),
            Key::Num2 if cmd && m.alt => self.set_style(ParaStyle::H2),
            Key::Num3 if cmd && m.alt => self.set_style(ParaStyle::H3),
            Key::Plus | Key::Equals if cmd => self.zoom = (self.zoom + 0.1).min(3.0),
            Key::Minus if cmd => self.zoom = (self.zoom - 0.1).max(0.3),
            _ => {}
        }
    }
}

/// A centred modal window; returns the result of `body` (true = confirmed).
pub fn modal(ctx: &egui::Context, title: &str, close: &mut bool, body: impl FnOnce(&mut Ui) -> bool) -> bool {
    let mut open = true;
    let mut ok = false;
    let m = egui::Modal::new(egui::Id::new(("modal", title))).frame(egui::Frame::popup(&ctx.style()).inner_margin(14)).show(ctx, |ui| {
        ui.set_min_width(300.0);
        widgets::heading(ui, title);
        ui.add_space(8.0);
        ok = body(ui);
    });
    if m.should_close() || ctx.input(|i| i.key_pressed(Key::Escape)) {
        open = false;
    }
    if ui_cancelled(ctx) {
        open = false;
    }
    if !open {
        *close = true;
    }
    ok
}

fn ui_cancelled(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("dialog-cancel"))).unwrap_or(false)
}

/// OK / Cancel row at the bottom of a dialog. Returns true for OK (or Enter).
pub fn dialog_buttons(ui: &mut Ui, ok: &str) -> bool {
    ui.add_space(10.0);
    let mut res = false;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if ui.button("Cancel").clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("dialog-cancel"), true));
        }
        let b = egui::Button::new(egui::RichText::new(ok).color(Color32::WHITE)).fill(pal(ui.ctx()).accent);
        if ui.add(b).clicked() || ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift) {
            res = true;
        }
    });
    res
}

fn page_setup_ui(ui: &mut Ui, s: &mut DocSettings) {
    egui::Grid::new("page").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
        widgets::row(ui, "Paper", |ui| {
            let cur = PAPER_SIZES.iter().find(|p| p.id == s.page.size).map(|p| p.label).unwrap_or("Custom");
            egui::ComboBox::from_id_salt("paper").selected_text(cur).show_ui(ui, |ui| {
                for p in PAPER_SIZES {
                    if ui.selectable_label(p.id == s.page.size, p.label).clicked() {
                        s.page.size = p.id.into();
                        s.page.width = p.width;
                        s.page.height = p.height;
                    }
                }
            });
        });
        widgets::row(ui, "Orientation", |ui| {
            ui.radio_value(&mut s.page.landscape, false, "Portrait");
            ui.radio_value(&mut s.page.landscape, true, "Landscape");
        });
        widgets::row(ui, "Margins", |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    for (name, m) in MARGIN_PRESETS {
                        if ui.button(*name).clicked() {
                            s.page.margins = m.clone();
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Top");
                    widgets::num(ui, &mut s.page.margins.top, 0.0..=4.0, 0.01, " in");
                    ui.label("Bottom");
                    widgets::num(ui, &mut s.page.margins.bottom, 0.0..=4.0, 0.01, " in");
                });
                ui.horizontal(|ui| {
                    ui.label("Left");
                    widgets::num(ui, &mut s.page.margins.left, 0.0..=4.0, 0.01, " in");
                    ui.label("Right");
                    widgets::num(ui, &mut s.page.margins.right, 0.0..=4.0, 0.01, " in");
                });
            });
        });
        widgets::row(ui, "Header", |ui| {
            hf_ui(ui, "h", &mut s.header);
        });
        widgets::row(ui, "Footer", |ui| {
            hf_ui(ui, "f", &mut s.footer);
        });
        widgets::row(ui, "", |ui| {
            ui.checkbox(&mut s.different_first_page, "No header or footer on the first page");
        });
        widgets::row(ui, "Page colour", |ui| {
            if let Some(c) = widgets::color_pick(ui, "pagecolor", "Colour", s.page_color, true, "") {
                s.page_color = c;
            }
        });
        widgets::row(ui, "Watermark", |ui| {
            ui.add(egui::TextEdit::singleline(&mut s.watermark).desired_width(200.0).hint_text("e.g. DRAFT"));
        });
        widgets::row(ui, "Title", |ui| {
            ui.add(egui::TextEdit::singleline(&mut s.title).desired_width(260.0));
        });
        widgets::row(ui, "Author", |ui| {
            ui.add(egui::TextEdit::singleline(&mut s.author).desired_width(260.0));
        });
    });
    ui.label(egui::RichText::new("Fields: {PAGE}, {PAGES}, {DATE}, {TITLE}").small().color(pal(ui.ctx()).muted));
}

fn hf_ui(ui: &mut Ui, id: &str, hf: &mut HeaderFooter) {
    ui.horizontal(|ui| {
        ui.push_id(id, |ui| {
            ui.add(egui::TextEdit::singleline(&mut hf.left).desired_width(110.0).hint_text("Left"));
            ui.add(egui::TextEdit::singleline(&mut hf.center).desired_width(110.0).hint_text("Center"));
            ui.add(egui::TextEdit::singleline(&mut hf.right).desired_width(110.0).hint_text("Right"));
        });
    });
}
