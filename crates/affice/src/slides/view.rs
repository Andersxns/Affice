//! Presentation editor UI: toolbar, menus, slide list, properties, canvas and the slide show.

use super::render::{self, Fx, Mode, Rc, PT};
use super::*;
use crate::doc::view::{dialog_buttons, modal};
use crate::images::ImageCache;
use crate::theme::{c32, pal, stroke, FONT_CHOICES};
use crate::widgets::{self, sep, style_toggle, toggle, tool, tool_enabled};
use affice_core::Color;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, Event, FontId, Key, Modifiers, Rect, Sense, Ui};

const SIZES: [f32; 17] = [10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 32.0, 36.0, 40.0, 44.0, 48.0, 54.0, 60.0, 72.0, 96.0];
const TEXT_ID: &str = "slide-text";
const CANVAS_ID: &str = "slides-canvas";
const SHAPES: [Geom; 12] = [
    Geom::Rect,
    Geom::RoundRect,
    Geom::Ellipse,
    Geom::Triangle,
    Geom::Diamond,
    Geom::Line,
    Geom::RightArrow,
    Geom::Chevron,
    Geom::Pentagon,
    Geom::Hexagon,
    Geom::Star5,
    Geom::WedgeRectCallout,
];

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
}

/// Animation groups: indices into `slide.animations`, each group starting on a click.
fn anim_groups(s: &Slide) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![];
    for (i, a) in s.animations.iter().enumerate() {
        if a.with_previous && !out.is_empty() {
            out.last_mut().unwrap().push(i);
        } else {
            out.push(vec![i]);
        }
    }
    out
}

fn handle_points(e: &Element, r: Rect) -> [egui::Pos2; 9] {
    let c = r.center();
    let rot = e.rot.to_radians();
    let at = |u: f32, v: f32| {
        let p = pos2(r.left() + u * r.width(), r.top() + v * r.height());
        let (s, co) = rot.sin_cos();
        let d = p - c;
        c + vec2(d.x * co - d.y * s, d.x * s + d.y * co)
    };
    let top = at(0.5, 0.0);
    let up = {
        let (s, co) = rot.sin_cos();
        vec2(s, -co)
    };
    [at(0.0, 0.0), at(0.5, 0.0), at(1.0, 0.0), at(1.0, 0.5), at(1.0, 1.0), at(0.5, 1.0), at(0.0, 1.0), at(0.0, 0.5), top + up * 22.0]
}

fn handle_cursor(h: u8, rot: f32) -> CursorIcon {
    // pick by the handle's direction after rotation
    let base = [315.0, 0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0][h as usize % 8];
    let a = ((base + rot) % 180.0 + 180.0) % 180.0;
    if !(22.5..157.5).contains(&a) {
        CursorIcon::ResizeVertical
    } else if a < 67.5 {
        CursorIcon::ResizeNeSw
    } else if a < 112.5 {
        CursorIcon::ResizeHorizontal
    } else {
        CursorIcon::ResizeNwSe
    }
}

impl SlidesTab {
    fn snap_c(&mut self, ctx: &egui::Context) {
        let id = egui::Id::new("slides-prop-snap");
        let now = ctx.input(|i| i.time);
        let last = ctx.data(|d| d.get_temp::<f64>(id)).unwrap_or(-10.0);
        if now - last > 1.0 {
            self.snapshot();
        }
        self.dirty = true;
        ctx.data_mut(|d| d.insert_temp(id, now));
    }

    fn sel_ph(&self) -> Option<Placeholder> {
        let id = self.edit.as_ref().map(|e| e.target.id()).or(self.sel.first().copied())?;
        find(&self.slide().elements, id).and_then(|e| e.placeholder)
    }

    // ------------------------------------------------------------ toolbar

    pub fn toolbar(&mut self, ui: &mut Ui) {
        let (run, para) = self.cur_run();
        let ph = self.sel_ph();
        let def = self.pres.default_run(ph);
        let ctx = ui.ctx().clone();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if tool_enabled(ui, !self.undo.is_empty(), "Undo", "Undo (Ctrl+Z)").clicked() {
                self.undo();
            }
            if tool_enabled(ui, !self.redo.is_empty(), "Redo", "Redo (Ctrl+Y)").clicked() {
                self.redo();
            }
            sep(ui);
            ui.menu_button("New Slide", |ui| {
                for l in Layout::ALL {
                    if ui.button(l.label()).clicked() {
                        self.add_slide(l);
                        ui.close();
                    }
                }
            });
            sep(ui);
            if toggle(ui, self.tool == Tool::TextBox, "Text Box", "Draw a text box").clicked() {
                self.tool = if self.tool == Tool::TextBox { Tool::Select } else { Tool::TextBox };
            }
            ui.menu_button(if matches!(self.tool, Tool::Shape(_)) { "Shape ●" } else { "Shape" }, |ui| self.shape_menu(ui));
            if tool(ui, "Image", "Insert a picture").clicked() {
                self.pick_image();
            }
            if tool(ui, "Table", "Insert a table").clicked() {
                self.dialog = Dialog::Table { rows: 3, cols: 3 };
            }
            if tool(ui, "Chart", "Insert a chart").clicked() {
                self.insert_chart();
            }
            sep(ui);
            let font = run.font.clone().unwrap_or(def.0.clone());
            egui::ComboBox::from_id_salt("sl-font").width(84.0).selected_text(&font).show_ui(ui, |ui| {
                for f in FONT_CHOICES {
                    if ui.selectable_label(font == *f, *f).clicked() {
                        let f = f.to_string();
                        self.format_text(move |r| r.font = Some(f.clone()));
                    }
                }
            });
            let size = run.size.unwrap_or(def.1);
            egui::ComboBox::from_id_salt("sl-size").width(40.0).selected_text(format!("{}", size.round())).show_ui(ui, |ui| {
                for s in SIZES {
                    if ui.selectable_label((size - s).abs() < 0.1, format!("{s}")).clicked() {
                        self.format_text(move |r| r.size = Some(s));
                    }
                }
            });
            sep(ui);
            if style_toggle(ui, run.bold, 'B', "Bold (Ctrl+B)").clicked() {
                let v = !run.bold;
                self.format_text(move |r| r.bold = v);
            }
            if style_toggle(ui, run.italic, 'I', "Italic (Ctrl+I)").clicked() {
                let v = !run.italic;
                self.format_text(move |r| r.italic = v);
            }
            if style_toggle(ui, run.underline, 'U', "Underline (Ctrl+U)").clicked() {
                let v = !run.underline;
                self.format_text(move |r| r.underline = v);
            }
            if style_toggle(ui, run.strike, 'S', "Strikethrough").clicked() {
                let v = !run.strike;
                self.format_text(move |r| r.strike = v);
            }
            let cur_col = run.color.map(|c| c.resolve(&self.pres.theme));
            if let Some(c) = widgets::color_pick(ui, "sl-color", "Color", cur_col, true, "Text colour") {
                self.format_text(move |r| r.color = c.map(Paint::Rgb));
            }
            sep(ui);
            for (a, l, tip) in [(HAlign::Left, "Left", "Align left"), (HAlign::Center, "Center", "Center"), (HAlign::Right, "Right", "Align right")] {
                if toggle(ui, para.align == a, l, tip).clicked() {
                    self.format_paras(move |p| p.align = a);
                }
            }
            let bullets = matches!(para.bullet, Some(Bullet::Char(_)));
            if toggle(ui, bullets, "Bullets", "Bulleted list").clicked() {
                self.format_paras(move |p| p.bullet = if bullets { None } else { Some(Bullet::Char("•".into())) });
            }
            let numbers = matches!(para.bullet, Some(Bullet::Number));
            if toggle(ui, numbers, "Numbers", "Numbered list").clicked() {
                self.format_paras(move |p| p.bullet = if numbers { None } else { Some(Bullet::Number) });
            }
            sep(ui);
            ui.menu_button("Arrange", |ui| self.arrange_menu(ui));
            sep(ui);
            if tool(ui, "Present", "Start the slide show from this slide (Shift+F5)").clicked() {
                self.start_show(&ctx, self.cur);
            }
        });
    }

    fn shape_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(170.0);
        for g in SHAPES {
            if ui.button(g.label()).clicked() {
                self.tool = Tool::Shape(g);
                self.finish_edit();
                ui.close();
            }
        }
        ui.separator();
        ui.menu_button("More shapes", |ui| {
            for g in Geom::ALL.iter().filter(|g| !SHAPES.contains(g)) {
                if ui.button(g.label()).clicked() {
                    self.tool = Tool::Shape(*g);
                    ui.close();
                }
            }
        });
    }

    fn arrange_menu(&mut self, ui: &mut Ui) {
        let has = !self.sel.is_empty();
        for (l, k) in [("Bring to Front", 0u8), ("Bring Forward", 1), ("Send Backward", 2), ("Send to Back", 3)] {
            if ui.add_enabled(has, egui::Button::new(l)).clicked() {
                self.arrange(k);
                ui.close();
            }
        }
        ui.separator();
        let one = self.sel.len() == 1;
        ui.label(egui::RichText::new(if one { "Align to slide" } else { "Align selected" }).small().color(pal(ui.ctx()).muted));
        for (l, k) in [("Left", 0u8), ("Center", 1), ("Right", 2), ("Top", 3), ("Middle", 4), ("Bottom", 5)] {
            if ui.add_enabled(has, egui::Button::new(l)).clicked() {
                self.align(k);
                ui.close();
            }
        }
        ui.separator();
        if ui.add_enabled(self.sel.len() > 1, egui::Button::new("Group").shortcut_text("Ctrl+G")).clicked() {
            self.group();
            ui.close();
        }
        if ui.add_enabled(has, egui::Button::new("Ungroup").shortcut_text("Ctrl+Shift+G")).clicked() {
            self.ungroup();
            ui.close();
        }
        ui.separator();
        if ui.add_enabled(has, egui::Button::new("Flip Horizontal")).clicked() {
            self.with_selected(|e| e.flip_h = !e.flip_h);
            ui.close();
        }
        if ui.add_enabled(has, egui::Button::new("Flip Vertical")).clicked() {
            self.with_selected(|e| e.flip_v = !e.flip_v);
            ui.close();
        }
        if ui.add_enabled(has, egui::Button::new("Rotate 90°")).clicked() {
            self.with_selected(|e| e.rot = (e.rot + 90.0) % 360.0);
            ui.close();
        }
    }

    fn pick_image(&mut self) {
        if let Some(path) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "gif", "bmp", "webp"]).pick_file() {
            match std::fs::read(&path) {
                Ok(b) => self.insert_image(b),
                Err(e) => self.message = e.to_string(),
            }
        }
    }

    // ------------------------------------------------------------ menus

    pub fn menu_edit(&mut self, ui: &mut Ui) {
        if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo").shortcut_text("Ctrl+Z")).clicked() {
            self.undo();
        }
        if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo").shortcut_text("Ctrl+Y")).clicked() {
            self.redo();
        }
        ui.separator();
        let has = !self.sel.is_empty() && self.edit.is_none();
        if ui.add_enabled(has, egui::Button::new("Cut").shortcut_text("Ctrl+X")).clicked() {
            let t = self.copy_sel();
            ui.ctx().copy_text(t);
            self.delete_sel();
        }
        if ui.add_enabled(has, egui::Button::new("Copy").shortcut_text("Ctrl+C")).clicked() {
            let t = self.copy_sel();
            ui.ctx().copy_text(t);
        }
        if ui.add_enabled(!self.clip.is_empty(), egui::Button::new("Paste").shortcut_text("Ctrl+V")).clicked() {
            self.paste_elements();
        }
        if ui.add_enabled(has, egui::Button::new("Duplicate").shortcut_text("Ctrl+D")).clicked() {
            self.duplicate_sel();
        }
        if ui.add_enabled(has, egui::Button::new("Delete").shortcut_text("Delete")).clicked() {
            self.delete_sel();
        }
        ui.separator();
        if ui.add(egui::Button::new("Select All").shortcut_text("Ctrl+A")).clicked() {
            self.finish_edit();
            self.sel = self.slide().elements.iter().map(|e| e.id).collect();
        }
    }

    pub fn menu_view(&mut self, ui: &mut Ui) {
        ui.checkbox(&mut self.show_notes, "Speaker Notes");
        ui.separator();
        if ui.radio(self.zoom.is_none(), "Fit to Window").clicked() {
            self.zoom = None;
            ui.close();
        }
        for z in [0.5f32, 0.75, 1.0, 1.5, 2.0] {
            if ui.radio(self.zoom == Some(z), format!("{:.0}%", z * 100.0)).clicked() {
                self.zoom = Some(z);
                ui.close();
            }
        }
        ui.separator();
        let ctx = ui.ctx().clone();
        if ui.add(egui::Button::new("Slide Show").shortcut_text("F5")).clicked() {
            self.start_show(&ctx, 0);
            ui.close();
        }
        if ui.add(egui::Button::new("From Current Slide").shortcut_text("Shift+F5")).clicked() {
            self.start_show(&ctx, self.cur);
            ui.close();
        }
    }

    pub fn menu_insert(&mut self, ui: &mut Ui) {
        ui.menu_button("New Slide", |ui| {
            for l in Layout::ALL {
                if ui.button(l.label()).clicked() {
                    self.add_slide(l);
                    ui.close();
                }
            }
        });
        if ui.button("Duplicate Slide").clicked() {
            self.duplicate_slide();
        }
        ui.separator();
        if ui.button("Text Box").clicked() {
            self.tool = Tool::TextBox;
        }
        ui.menu_button("Shape", |ui| self.shape_menu(ui));
        if ui.button("Image…").clicked() {
            self.pick_image();
        }
        if ui.button("Table…").clicked() {
            self.dialog = Dialog::Table { rows: 3, cols: 3 };
        }
        if ui.button("Chart").clicked() {
            self.insert_chart();
        }
        ui.separator();
        let mut n = self.pres.slide_numbers;
        if ui.checkbox(&mut n, "Slide Numbers").changed() {
            self.snapshot();
            self.pres.slide_numbers = n;
        }
    }

    pub fn menu_format(&mut self, ui: &mut Ui) {
        ui.menu_button("Text", |ui| {
            let (run, _) = self.cur_run();
            let def = self.pres.default_run(self.sel_ph()).1;
            if ui.add(egui::Button::new("Bold").shortcut_text("Ctrl+B")).clicked() {
                self.format_text(move |r| r.bold = !run.bold);
            }
            if ui.add(egui::Button::new("Italic").shortcut_text("Ctrl+I")).clicked() {
                self.format_text(move |r| r.italic = !run.italic);
            }
            if ui.add(egui::Button::new("Underline").shortcut_text("Ctrl+U")).clicked() {
                self.format_text(move |r| r.underline = !run.underline);
            }
            if ui.button("Strikethrough").clicked() {
                self.format_text(move |r| r.strike = !run.strike);
            }
            ui.separator();
            if ui.add(egui::Button::new("Bigger").shortcut_text("Ctrl+]")).clicked() {
                self.format_text(move |r| r.size = Some((r.size.unwrap_or(def) + 2.0).min(400.0)));
            }
            if ui.add(egui::Button::new("Smaller").shortcut_text("Ctrl+[")).clicked() {
                self.format_text(move |r| r.size = Some((r.size.unwrap_or(def) - 2.0).max(4.0)));
            }
            ui.separator();
            if ui.button("Clear Formatting").clicked() {
                self.format_text(|r| {
                    let t = std::mem::take(&mut r.text);
                    let link = r.link.take();
                    *r = TextRun { text: t, link, ..Default::default() };
                });
            }
        });
        ui.menu_button("Paragraph", |ui| {
            for (a, l) in [(HAlign::Left, "Align Left"), (HAlign::Center, "Center"), (HAlign::Right, "Align Right"), (HAlign::Justify, "Justify")] {
                if ui.button(l).clicked() {
                    self.format_paras(move |p| p.align = a);
                }
            }
            ui.separator();
            if ui.add(egui::Button::new("Increase List Level").shortcut_text("Tab")).clicked() {
                self.format_paras(|p| p.level = (p.level + 1).min(8));
            }
            if ui.add(egui::Button::new("Decrease List Level").shortcut_text("Shift+Tab")).clicked() {
                self.format_paras(|p| p.level = p.level.saturating_sub(1));
            }
            ui.separator();
            for (v, l) in [(1.0f32, "Single spacing"), (1.15, "1.15 spacing"), (1.5, "1.5 spacing"), (2.0, "Double spacing")] {
                if ui.button(l).clicked() {
                    self.format_paras(move |p| p.line = if v == 1.0 { None } else { Some(v) });
                }
            }
        });
        ui.menu_button("Arrange", |ui| self.arrange_menu(ui));
        ui.separator();
        ui.menu_button("Slide Layout", |ui| {
            let cur = self.slide().layout;
            for l in Layout::ALL {
                if ui.radio(cur == l, l.label()).clicked() {
                    self.set_layout(l);
                    ui.close();
                }
            }
        });
        ui.menu_button("Theme", |ui| {
            for t in m_themes() {
                if ui.radio(self.pres.theme.name == t.name, t.name.clone()).clicked() {
                    self.snapshot();
                    self.pres.theme = t;
                    ui.close();
                }
            }
        });
    }

    pub fn menu_tools(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if ui.add(egui::Button::new("Start Slide Show").shortcut_text("F5")).clicked() {
            self.start_show(&ctx, 0);
        }
        let hidden = self.slide().hidden;
        if ui.button(if hidden { "Show Slide" } else { "Hide Slide" }).clicked() {
            self.snapshot();
            self.slide_mut().hidden = !hidden;
        }
        if ui.button("Delete Slide").clicked() {
            self.delete_slide();
        }
    }

    // ------------------------------------------------------------ side panels

    pub fn side_panels(&mut self, ctx: &egui::Context, images: &mut ImageCache) {
        let p = pal(ctx);
        egui::SidePanel::left("slide-list")
            .resizable(true)
            .default_width(180.0)
            .width_range(120.0..=320.0)
            .frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::symmetric(6, 6)))
            .show(ctx, |ui| {
                let r = ui.max_rect().expand(6.0);
                ui.painter().vline(r.right() - 0.5, r.y_range(), stroke(1.0, p.hairline));
                self.slide_list(ui, images);
            });
        egui::SidePanel::right("slide-props")
            .resizable(true)
            .default_width(240.0)
            .width_range(200.0..=380.0)
            .frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::symmetric(10, 8)))
            .show(ctx, |ui| {
                let r = ui.max_rect().expand2(vec2(10.0, 8.0));
                ui.painter().vline(r.left() + 0.5, r.y_range(), stroke(1.0, p.hairline));
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.properties(ui));
            });
        if self.show_notes {
            egui::TopBottomPanel::bottom("slide-notes")
                .resizable(true)
                .default_height(90.0)
                .height_range(40.0..=300.0)
                .frame(egui::Frame::new().fill(p.field).inner_margin(egui::Margin::symmetric(10, 6)))
                .show(ctx, |ui| {
                    let r = ui.max_rect().expand2(vec2(10.0, 6.0));
                    ui.painter().hline(r.x_range(), r.top() + 0.5, stroke(1.0, p.hairline));
                    let mut notes = self.slide().notes.clone();
                    let resp = ui.add_sized(
                        ui.available_size(),
                        egui::TextEdit::multiline(&mut notes).frame(false).hint_text("Speaker notes").id(egui::Id::new("slide-notes-edit")),
                    );
                    if resp.changed() {
                        self.snap_c(ctx);
                        self.slide_mut().notes = notes;
                    }
                });
        }
    }

    fn slide_list(&mut self, ui: &mut Ui, images: &mut ImageCache) {
        let p = pal(ui.ctx());
        let w = (ui.available_width() - 26.0).max(40.0);
        let h = w * self.pres.height / self.pres.width;
        let drag_id = egui::Id::new("slide-drag");
        let mut action: Option<(usize, u8)> = None;
        let mut rects = vec![];
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for i in 0..self.pres.slides.len() {
                let (row, resp) = ui.allocate_exact_size(vec2(w + 24.0, h + 10.0), Sense::click_and_drag());
                rects.push(row);
                let thumb = Rect::from_min_size(pos2(row.left() + 22.0, row.top() + 4.0), vec2(w, h));
                let active = i == self.cur;
                let hidden = self.pres.slides[i].hidden;
                ui.painter().text(
                    pos2(row.left() + 14.0, thumb.top()),
                    Align2::RIGHT_TOP,
                    format!("{}", i + 1),
                    FontId::proportional(11.0),
                    if active { p.text } else { p.muted },
                );
                if ui.is_rect_visible(row) {
                    let mut painter = ui.painter().with_clip_rect(thumb);
                    if hidden {
                        painter.multiply_opacity(0.45);
                    }
                    let mut rc = Rc { pres: &self.pres, images, ctx: ui.ctx(), mode: Mode::Thumb };
                    render::paint_slide(&painter, &mut rc, &self.pres.slides[i], i + 1, thumb, &|_| Some(Fx::default()));
                }
                let border = if active {
                    stroke(2.0, p.accent)
                } else if resp.hovered() {
                    stroke(1.0, p.strong_line)
                } else {
                    stroke(1.0, p.hairline)
                };
                ui.painter().rect_stroke(thumb, 0.0, border, egui::StrokeKind::Outside);
                if hidden {
                    ui.painter().line_segment([pos2(row.left() + 4.0, thumb.top() + 14.0), pos2(row.left() + 16.0, thumb.top() + 2.0)], stroke(1.0, p.muted));
                }
                if resp.clicked() {
                    action = Some((i, 0));
                }
                if resp.drag_started() {
                    ui.ctx().data_mut(|d| d.insert_temp(drag_id, i));
                }
                resp.context_menu(|ui| {
                    for (l, k) in [
                        ("New Slide", 1u8),
                        ("Duplicate Slide", 2),
                        ("Delete Slide", 3),
                        (if hidden { "Show Slide" } else { "Hide Slide" }, 4),
                        ("Move Up", 5),
                        ("Move Down", 6),
                    ] {
                        if ui.button(l).clicked() {
                            action = Some((i, k));
                            ui.close();
                        }
                    }
                });
            }
        });
        // drag to reorder
        if let Some(from) = ui.ctx().data(|d| d.get_temp::<usize>(drag_id)) {
            let pos = ui.ctx().pointer_interact_pos();
            let target = pos.map(|p| rects.iter().position(|r| p.y < r.center().y).unwrap_or(rects.len()));
            if let (Some(t), Some(r)) = (target, rects.first()) {
                let y = rects.get(t).map(|r| r.top()).unwrap_or_else(|| rects.last().map(|r| r.bottom()).unwrap_or(r.top()));
                ui.painter().hline(r.x_range(), y, stroke(2.0, p.accent));
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                ui.ctx().data_mut(|d| d.remove::<usize>(drag_id));
                if let Some(t) = target {
                    let to = if t > from { t - 1 } else { t };
                    if to != from && from < self.pres.slides.len() {
                        self.finish_edit();
                        self.snapshot();
                        let s = self.pres.slides.remove(from);
                        self.pres.slides.insert(to.min(self.pres.slides.len()), s);
                        self.cur = to.min(self.pres.slides.len() - 1);
                        self.sel.clear();
                    }
                }
            }
        }
        if let Some((i, k)) = action {
            self.cur = i;
            match k {
                0 => {
                    self.go(i);
                    self.focus_next = true;
                }
                1 => self.add_slide(Layout::TitleAndContent),
                2 => self.duplicate_slide(),
                3 => self.delete_slide(),
                4 => {
                    self.snapshot();
                    let h = self.slide().hidden;
                    self.slide_mut().hidden = !h;
                }
                5 => self.move_slide(-1),
                _ => self.move_slide(1),
            }
        }
    }

    fn properties(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let sel: Vec<u64> = self.sel.clone();
        if sel.len() > 1 {
            widgets::heading(ui, &format!("{} objects", sel.len()));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (l, k) in [("Left", 0u8), ("Center", 1), ("Right", 2), ("Top", 3), ("Middle", 4), ("Bottom", 5)] {
                    if ui.button(l).clicked() {
                        self.align(k);
                    }
                }
            });
            ui.add_space(6.0);
            if ui.button("Group").clicked() {
                self.group();
            }
            return;
        }
        if let Some(&id) = sel.first() {
            if let Some(e) = find(&self.slide().elements, id).cloned() {
                self.element_props(ui, &ctx, e);
                return;
            }
        }
        self.slide_props(ui, &ctx);
    }

    fn element_props(&mut self, ui: &mut Ui, ctx: &egui::Context, e: Element) {
        let id = e.id;
        let kind = match &e.content {
            Content::Shape(s) if s.textbox => "Text box",
            Content::Shape(_) if e.placeholder.is_some() => "Placeholder",
            Content::Shape(_) => "Shape",
            Content::Picture(_) => "Picture",
            Content::Table(_) => "Table",
            Content::Chart(_) => "Chart",
            Content::Group(_) => "Group",
        };
        widgets::heading(ui, kind);
        ui.add_space(6.0);
        let mut g = (e.x, e.y, e.w, e.h, e.rot);
        let mut changed = false;
        egui::Grid::new("el-geom").num_columns(4).spacing([6.0, 4.0]).show(ui, |ui| {
            ui.label("X");
            changed |= widgets::num(ui, &mut g.0, -5000.0..=10000.0, 1.0, "").changed();
            ui.label("Y");
            changed |= widgets::num(ui, &mut g.1, -5000.0..=10000.0, 1.0, "").changed();
            ui.end_row();
            ui.label("W");
            changed |= widgets::num(ui, &mut g.2, 1.0..=10000.0, 1.0, "").changed();
            ui.label("H");
            changed |= widgets::num(ui, &mut g.3, 1.0..=10000.0, 1.0, "").changed();
            ui.end_row();
            ui.label("Angle");
            changed |= widgets::num(ui, &mut g.4, -360.0..=360.0, 1.0, "°").changed();
            ui.end_row();
        });
        if changed {
            self.snap_c(ctx);
            self.resize_el(id, g.0, g.1, g.2, g.3);
            if let Some(el) = find_mut(&mut self.pres.slides[self.cur].elements, id) {
                el.rot = g.4;
            }
        }
        ui.add_space(8.0);
        match &e.content {
            Content::Shape(sh) => self.shape_props(ui, ctx, id, sh.clone()),
            Content::Picture(pic) => {
                let mut crop = pic.crop;
                let mut ch = false;
                ui.label(egui::RichText::new("Crop").color(pal(ctx).muted));
                egui::Grid::new("crop").num_columns(2).show(ui, |ui| {
                    for (i, l) in ["Left", "Top", "Right", "Bottom"].iter().enumerate() {
                        ui.label(*l);
                        ch |= ui.add(egui::Slider::new(&mut crop[i], 0.0..=0.45).show_value(false)).changed();
                        ui.end_row();
                    }
                });
                if ch {
                    self.snap_c(ctx);
                    if let Some(Element { content: Content::Picture(p), .. }) = find_mut(&mut self.pres.slides[self.cur].elements, id) {
                        p.crop = crop;
                    }
                }
                let cur = pic.stroke.as_ref().map(|s| s.paint.resolve(&self.pres.theme));
                ui.horizontal(|ui| {
                    ui.label("Border");
                    if let Some(c) = widgets::color_pick(ui, "pic-border", "Colour", cur, true, "") {
                        self.snapshot();
                        if let Some(Element { content: Content::Picture(p), .. }) = find_mut(&mut self.pres.slides[self.cur].elements, id) {
                            p.stroke = c.map(|c| Stroke { paint: Paint::Rgb(c), width: 2.0, dash: Dash::Solid, head: Arrow::None, tail: Arrow::None });
                        }
                    }
                });
                if ui.button("Original proportions").clicked() {
                    if let Some(img) = crate::images::decode(&pic.data) {
                        let ar = img.size[1] as f32 / img.size[0] as f32;
                        self.snapshot();
                        self.resize_el(id, e.x, e.y, e.w, e.w * ar);
                    }
                }
            }
            Content::Table(t) => self.table_props(ui, ctx, id, t.clone()),
            Content::Chart(c) => self.chart_props(ui, ctx, id, c.clone()),
            Content::Group(_) => {
                if ui.button("Ungroup").clicked() {
                    self.ungroup();
                }
            }
        }
        // entrance animation
        ui.add_space(10.0);
        widgets::heading(ui, "Animation");
        ui.add_space(4.0);
        let anim = self.slide().animations.iter().find(|a| a.element == id).copied();
        let label = anim.map(|a| a.effect.label()).unwrap_or("None");
        let mut new: Option<Option<AnimEffect>> = None;
        egui::ComboBox::from_id_salt("anim").width(170.0).selected_text(label).show_ui(ui, |ui| {
            if ui.selectable_label(anim.is_none(), "None").clicked() {
                new = Some(None);
            }
            for a in AnimEffect::ALL {
                if ui.selectable_label(anim.map(|x| x.effect) == Some(a), a.label()).clicked() {
                    new = Some(Some(a));
                }
            }
        });
        if let Some(n) = new {
            self.snapshot();
            let s = self.slide_mut();
            match n {
                None => s.animations.retain(|a| a.element != id),
                Some(eff) => match s.animations.iter_mut().find(|a| a.element == id) {
                    Some(a) => a.effect = eff,
                    None => s.animations.push(Animation { element: id, effect: eff, with_previous: false, duration: 0.5 }),
                },
            }
        }
        if let Some(mut a) = anim {
            let mut ch = ui.checkbox(&mut a.with_previous, "Start with previous").changed();
            ui.horizontal(|ui| {
                ui.label("Duration");
                ch |= widgets::num(ui, &mut a.duration, 0.1..=10.0, 0.05, " s").changed();
            });
            if ch {
                self.snap_c(ctx);
                if let Some(x) = self.slide_mut().animations.iter_mut().find(|x| x.element == id) {
                    *x = a;
                }
            }
            let order = self.slide().animations.iter().position(|x| x.element == id).unwrap_or(0);
            ui.label(egui::RichText::new(format!("Order {} of {}", order + 1, self.slide().animations.len())).small().color(pal(ctx).muted));
        }
    }

    fn shape_props(&mut self, ui: &mut Ui, ctx: &egui::Context, id: u64, sh: Shape) {
        let theme = self.pres.theme.clone();
        let muted = pal(ctx).muted;
        let cur = self.cur;
        let edit = |t: &mut SlidesTab, f: &dyn Fn(&mut Shape)| {
            if let Some(Element { content: Content::Shape(s), .. }) = find_mut(&mut t.pres.slides[cur].elements, id) {
                f(s);
            }
        };
        if !sh.textbox || sh.fill != Fill::None || sh.stroke.is_some() {
            ui.horizontal(|ui| {
                ui.label("Shape");
                egui::ComboBox::from_id_salt("geom").width(130.0).selected_text(sh.geom.label()).show_ui(ui, |ui| {
                    for g in Geom::ALL {
                        if ui.selectable_label(sh.geom == g, g.label()).clicked() {
                            self.snapshot();
                            edit(self, &|s| {
                                s.geom = g;
                                s.custom.clear();
                            });
                        }
                    }
                });
            });
        }
        let fill_col = match &sh.fill {
            Fill::Solid(p) => Some(p.resolve(&theme)),
            Fill::Gradient(st, _) => st.first().map(|s| s.1.resolve(&theme)),
            _ => None,
        };
        ui.horizontal(|ui| {
            ui.label("Fill");
            if let Some(c) = widgets::color_pick(ui, "shape-fill", "Colour", fill_col, true, "Fill colour") {
                self.snapshot();
                edit(self, &|s| s.fill = c.map(|c| Fill::Solid(Paint::Rgb(c))).unwrap_or(Fill::None));
            }
            if ui.small_button("Theme").on_hover_text("Use the theme's accent colour").clicked() {
                self.snapshot();
                edit(self, &|s| s.fill = Fill::Solid(Paint::theme(ThemeSlot::Accent1)));
            }
        });
        let line_col = sh.stroke.as_ref().map(|s| s.paint.resolve(&theme));
        ui.horizontal(|ui| {
            ui.label("Line");
            if let Some(c) = widgets::color_pick(ui, "shape-line", "Colour", line_col, true, "Outline colour") {
                self.snapshot();
                edit(self, &|s| {
                    s.stroke = c.map(|c| {
                        let mut st =
                            s.stroke.clone().unwrap_or(Stroke { paint: Paint::Rgb(c), width: 1.5, dash: Dash::Solid, head: Arrow::None, tail: Arrow::None });
                        st.paint = Paint::Rgb(c);
                        st
                    })
                });
            }
        });
        if let Some(st) = &sh.stroke {
            let mut w = st.width;
            let mut dash = st.dash;
            let (mut head, mut tail) = (st.head == Arrow::Triangle, st.tail == Arrow::Triangle);
            let mut ch = false;
            ui.horizontal(|ui| {
                ui.label("Width");
                ch |= widgets::num(ui, &mut w, 0.25..=40.0, 0.1, " px").changed();
                egui::ComboBox::from_id_salt("dash")
                    .width(70.0)
                    .selected_text(match dash {
                        Dash::Solid => "Solid",
                        Dash::Dash => "Dashed",
                        Dash::Dot => "Dotted",
                    })
                    .show_ui(ui, |ui| {
                        for (d, l) in [(Dash::Solid, "Solid"), (Dash::Dash, "Dashed"), (Dash::Dot, "Dotted")] {
                            ch |= ui.selectable_value(&mut dash, d, l).changed();
                        }
                    });
            });
            if sh.geom == Geom::Line {
                ui.horizontal(|ui| {
                    ch |= ui.checkbox(&mut head, "Arrow at start").changed();
                    ch |= ui.checkbox(&mut tail, "at end").changed();
                });
            }
            if ch {
                self.snap_c(ctx);
                edit(self, &|s| {
                    if let Some(st) = &mut s.stroke {
                        st.width = w;
                        st.dash = dash;
                        st.head = if head { Arrow::Triangle } else { Arrow::None };
                        st.tail = if tail { Arrow::Triangle } else { Arrow::None };
                    }
                });
            }
        }
        if sh.geom != Geom::Line {
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Text").color(muted));
            let mut anchor = sh.text.anchor;
            let mut shrink = sh.text.shrink;
            let mut wrap = sh.text.wrap;
            let mut ch = false;
            ui.horizontal(|ui| {
                for (a, l) in [(VAlign::Top, "Top"), (VAlign::Middle, "Middle"), (VAlign::Bottom, "Bottom")] {
                    ch |= ui.selectable_value(&mut anchor, a, l).changed();
                }
            });
            ch |= ui.checkbox(&mut shrink, "Shrink text to fit").changed();
            ch |= ui.checkbox(&mut wrap, "Wrap text").changed();
            if ch {
                self.snapshot();
                edit(self, &|s| {
                    s.text.anchor = anchor;
                    s.text.shrink = shrink;
                    s.text.wrap = wrap;
                    if !shrink {
                        s.text.scale = 1.0;
                    }
                });
            }
        }
    }

    fn table_props(&mut self, ui: &mut Ui, _ctx: &egui::Context, id: u64, t: SlideTable) {
        let cur = self.cur;
        let (mut header, mut banded) = (t.header, t.banded);
        let a = ui.checkbox(&mut header, "Header row").changed();
        let b = ui.checkbox(&mut banded, "Banded rows").changed();
        let edit_cell = match self.edit.as_ref().map(|e| e.target) {
            Some(Target::Cell(i, r, c)) if i == id => Some((r, c)),
            _ => None,
        };
        let mut op: Option<u8> = None;
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (l, k) in [("Add row", 0u8), ("Add column", 1), ("Delete row", 2), ("Delete column", 3)] {
                if ui.button(l).clicked() {
                    op = Some(k);
                }
            }
        });
        if a || b || op.is_some() {
            self.finish_edit();
            self.snapshot();
            if let Some(Element { content: Content::Table(tb), h, w, .. }) = find_mut(&mut self.pres.slides[cur].elements, id) {
                tb.header = header;
                tb.banded = banded;
                let (r, c) = edit_cell.unwrap_or((tb.rows.len().saturating_sub(1), tb.cols.len().saturating_sub(1)));
                match op {
                    Some(0) => {
                        let rh = tb.rows.get(r).copied().unwrap_or(40.0);
                        let n = tb.cols.len();
                        tb.rows.insert(r + 1, rh);
                        tb.cells.insert(r + 1, (0..n).map(|_| Default::default()).collect());
                        *h += rh;
                    }
                    Some(1) => {
                        let cw = tb.cols.get(c).copied().unwrap_or(120.0);
                        tb.cols.insert(c + 1, cw);
                        for row in &mut tb.cells {
                            row.insert((c + 1).min(row.len()), Default::default());
                        }
                        *w += cw;
                    }
                    Some(2) if tb.rows.len() > 1 => {
                        *h -= tb.rows.remove(r);
                        tb.cells.remove(r);
                    }
                    Some(3) if tb.cols.len() > 1 => {
                        *w -= tb.cols.remove(c);
                        for row in &mut tb.cells {
                            if c < row.len() {
                                row.remove(c);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some((r, c)) = edit_cell {
            let cur_fill = t.cells.get(r).and_then(|x| x.get(c)).and_then(|c| c.fill).map(|p| p.resolve(&self.pres.theme));
            ui.horizontal(|ui| {
                ui.label("Cell fill");
                if let Some(col) = widgets::color_pick(ui, "cell-fill", "Colour", cur_fill, true, "") {
                    self.snapshot();
                    if let Some(Element { content: Content::Table(tb), .. }) = find_mut(&mut self.pres.slides[cur].elements, id) {
                        if let Some(cell) = tb.cells.get_mut(r).and_then(|x| x.get_mut(c)) {
                            cell.fill = col.map(Paint::Rgb);
                        }
                    }
                }
            });
        } else {
            ui.label(egui::RichText::new("Double-click a cell to type in it.").small().color(pal(ui.ctx()).muted));
        }
    }

    fn chart_props(&mut self, ui: &mut Ui, ctx: &egui::Context, id: u64, mut c: ChartData) {
        let mut ch = false;
        ui.horizontal(|ui| {
            ui.label("Type");
            egui::ComboBox::from_id_salt("sl-chart-kind").selected_text(c.kind.label()).show_ui(ui, |ui| {
                for k in ChartKind::ALL {
                    ch |= ui.selectable_value(&mut c.kind, k, k.label()).changed();
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label("Title");
            ch |= ui.add(egui::TextEdit::singleline(&mut c.title).desired_width(150.0)).changed();
        });
        ch |= ui.checkbox(&mut c.legend, "Legend").changed();
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Data").color(pal(ctx).muted));
        egui::ScrollArea::horizontal().id_salt("chart-data").show(ui, |ui| {
            egui::Grid::new("chart-grid").spacing([2.0, 2.0]).show(ui, |ui| {
                ui.label("");
                for s in c.series.iter_mut() {
                    ch |= ui.add(egui::TextEdit::singleline(&mut s.0).desired_width(56.0)).changed();
                }
                ui.end_row();
                for (i, cat) in c.categories.iter_mut().enumerate() {
                    ch |= ui.add(egui::TextEdit::singleline(cat).desired_width(56.0)).changed();
                    for s in c.series.iter_mut() {
                        if s.1.len() <= i {
                            s.1.resize(i + 1, 0.0);
                        }
                        let mut v = s.1[i];
                        if ui.add(egui::DragValue::new(&mut v).speed(0.1)).changed() {
                            s.1[i] = v;
                            ch = true;
                        }
                    }
                    ui.end_row();
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("+ Category").clicked() {
                c.categories.push(format!("Item {}", c.categories.len() + 1));
                for s in &mut c.series {
                    s.1.push(0.0);
                }
                ch = true;
            }
            if ui.small_button("− Category").clicked() && c.categories.len() > 1 {
                c.categories.pop();
                for s in &mut c.series {
                    s.1.truncate(c.categories.len());
                }
                ch = true;
            }
            if ui.small_button("+ Series").clicked() {
                c.series.push((format!("Series {}", c.series.len() + 1), vec![0.0; c.categories.len()]));
                ch = true;
            }
            if ui.small_button("− Series").clicked() && c.series.len() > 1 {
                c.series.pop();
                ch = true;
            }
        });
        if ch {
            self.snap_c(ctx);
            if let Some(Element { content: Content::Chart(d), .. }) = find_mut(&mut self.pres.slides[self.cur].elements, id) {
                *d = c;
            }
        }
    }

    fn slide_props(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let muted = pal(ctx).muted;
        widgets::heading(ui, &format!("Slide {}", self.cur + 1));
        ui.add_space(6.0);
        let layout = self.slide().layout;
        ui.horizontal(|ui| {
            ui.label("Layout");
            egui::ComboBox::from_id_salt("sl-layout").width(150.0).selected_text(layout.label()).show_ui(ui, |ui| {
                for l in Layout::ALL {
                    if ui.selectable_label(layout == l, l.label()).clicked() {
                        self.set_layout(l);
                    }
                }
            });
        });
        let bg = self.slide().background.clone();
        let bg_col = match self.pres.slide_background(self.slide()) {
            Fill::Solid(p) => Some(p.resolve(&self.pres.theme)),
            _ => None,
        };
        ui.horizontal(|ui| {
            ui.label("Background");
            if let Some(c) = widgets::color_pick(ui, "slide-bg", "Colour", bg_col, false, "") {
                self.snapshot();
                self.slide_mut().background = c.map(|c| Fill::Solid(Paint::Rgb(c)));
            }
            if bg.is_some() && ui.small_button("Reset").clicked() {
                self.snapshot();
                self.slide_mut().background = None;
            }
        });
        if bg.is_some() && ui.small_button("Apply background to all slides").clicked() {
            self.snapshot();
            if let Some(b) = bg.clone() {
                self.pres.background = b;
                for s in &mut self.pres.slides {
                    s.background = None;
                }
            }
        }
        let mut hidden = self.slide().hidden;
        if ui.checkbox(&mut hidden, "Hide in slide show").changed() {
            self.snapshot();
            self.slide_mut().hidden = hidden;
        }
        ui.add_space(10.0);
        widgets::heading(ui, "Transition");
        ui.add_space(4.0);
        let mut tr = self.slide().transition;
        let mut ch = false;
        egui::ComboBox::from_id_salt("sl-trans").width(150.0).selected_text(tr.kind.label()).show_ui(ui, |ui| {
            for k in TransitionKind::ALL {
                ch |= ui.selectable_value(&mut tr.kind, k, k.label()).changed();
            }
        });
        ui.horizontal(|ui| {
            ui.label("Duration");
            ch |= widgets::num(ui, &mut tr.duration, 0.1..=5.0, 0.05, " s").changed();
        });
        let mut auto = tr.auto_advance.is_some();
        let mut secs = tr.auto_advance.unwrap_or(5.0);
        ui.horizontal(|ui| {
            ch |= ui.checkbox(&mut auto, "Advance after").changed();
            ch |= widgets::num(ui, &mut secs, 0.5..=600.0, 0.1, " s").changed();
        });
        tr.auto_advance = auto.then_some(secs);
        if ch {
            self.snap_c(ctx);
            self.slide_mut().transition = tr;
        }
        if ui.small_button("Apply to all slides").clicked() {
            self.snapshot();
            for s in &mut self.pres.slides {
                s.transition = tr;
            }
        }
        ui.add_space(10.0);
        widgets::heading(ui, "Presentation");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Theme");
            egui::ComboBox::from_id_salt("sl-theme").width(130.0).selected_text(self.pres.theme.name.clone()).show_ui(ui, |ui| {
                for t in m_themes() {
                    if ui.selectable_label(self.pres.theme.name == t.name, t.name.clone()).clicked() {
                        self.snapshot();
                        self.pres.theme = t;
                    }
                }
            });
        });
        // theme colour row
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for s in [
                ThemeSlot::Background,
                ThemeSlot::Text,
                ThemeSlot::Accent1,
                ThemeSlot::Accent2,
                ThemeSlot::Accent3,
                ThemeSlot::Accent4,
                ThemeSlot::Accent5,
                ThemeSlot::Accent6,
            ] {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 12.0), Sense::hover());
                ui.painter().rect_filled(r, 1.0, c32(self.pres.theme.color(s)));
                ui.painter().rect_stroke(r, 1.0, stroke(1.0, pal(ctx).hairline), egui::StrokeKind::Inside);
            }
        });
        let wide = (self.pres.width / self.pres.height - 16.0 / 9.0).abs() < 0.05;
        ui.horizontal(|ui| {
            ui.label("Size");
            if ui.selectable_label(wide, "16:9").clicked() && !wide {
                self.set_slide_size(1280.0, 720.0);
            }
            let std = (self.pres.width / self.pres.height - 4.0 / 3.0).abs() < 0.05;
            if ui.selectable_label(std, "4:3").clicked() && !std {
                self.set_slide_size(960.0, 720.0);
            }
        });
        let mut footer = self.pres.footer.clone();
        ui.horizontal(|ui| {
            ui.label("Footer");
            if ui.add(egui::TextEdit::singleline(&mut footer).desired_width(150.0)).changed() {
                self.snap_c(ctx);
                self.pres.footer = footer.clone();
            }
        });
        let mut nums = self.pres.slide_numbers;
        if ui.checkbox(&mut nums, "Slide numbers").changed() {
            self.snapshot();
            self.pres.slide_numbers = nums;
        }
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Select an object to see its properties.").small().color(muted));
    }

    // ------------------------------------------------------------ status and dialogs

    pub fn status(&self, ui: &mut Ui) {
        ui.label(format!("Slide {} of {}", self.cur + 1, self.pres.slides.len()));
        sep(ui);
        ui.label(self.slide().layout.label());
        sep(ui);
        ui.label(self.pres.theme.name.clone());
        if let Some(z) = self.zoom {
            sep(ui);
            ui.label(format!("{:.0}%", z * 100.0));
        }
        if self.tool != Tool::Select {
            sep(ui);
            ui.label("Drag on the slide to draw; Esc cancels");
        }
        if !self.message.is_empty() {
            sep(ui);
            ui.colored_label(Color32::from_rgb(0xa3, 0x3b, 0x3b), &self.message);
        }
    }

    pub fn dialogs(&mut self, ctx: &egui::Context) {
        let mut close = false;
        let mut run = None;
        if let Dialog::Table { rows, cols } = &mut self.dialog {
            let ok = modal(ctx, "Insert Table", &mut close, |ui| {
                egui::Grid::new("tbl").num_columns(2).show(ui, |ui| {
                    ui.label("Rows");
                    ui.add(egui::DragValue::new(rows).range(1..=30));
                    ui.end_row();
                    ui.label("Columns");
                    ui.add(egui::DragValue::new(cols).range(1..=12));
                    ui.end_row();
                });
                dialog_buttons(ui, "Insert")
            });
            if ok {
                run = Some((*rows as usize, *cols as usize));
                close = true;
            }
        }
        if close {
            self.dialog = Dialog::None;
        }
        if let Some((r, c)) = run {
            self.insert_table(r, c);
        }
    }

    // ------------------------------------------------------------ canvas

    pub fn central(&mut self, ui: &mut Ui, images: &mut ImageCache) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let avail = ui.available_rect_before_wrap();
        ui.painter().rect_filled(avail, 0.0, p.desk);
        let fit = ((avail.width() - 48.0) / self.pres.width).min((avail.height() - 48.0) / self.pres.height).max(0.05);
        let k = self.zoom.unwrap_or(fit);
        let (sw, sh) = (self.pres.width * k, self.pres.height * k);
        let content = vec2((sw + 48.0).max(avail.width()), (sh + 48.0).max(avail.height()));
        egui::ScrollArea::both().id_salt("slide-scroll").auto_shrink([false, false]).show(ui, |ui| {
            let (rect, _) = ui.allocate_exact_size(content, Sense::hover());
            let slide_rect = Rect::from_center_size(rect.center(), vec2(sw, sh));
            let resp = ui.interact(rect, egui::Id::new(CANVAS_ID), Sense::click_and_drag());
            if self.focus_next {
                resp.request_focus();
                self.focus_next = false;
            }
            // shadow and slide
            ui.painter().rect_filled(slide_rect.translate(vec2(0.0, 2.0)).expand(1.0), 0.0, Color32::from_black_alpha(30));
            let skip = self.edit.as_ref().map(|e| e.target);
            {
                let mut rc = Rc { pres: &self.pres, images, ctx: &ctx, mode: Mode::Edit { skip } };
                render::paint_slide(ui.painter(), &mut rc, &self.pres.slides[self.cur], self.cur + 1, slide_rect, &|_| Some(Fx::default()));
            }
            ui.painter().rect_stroke(slide_rect, 0.0, stroke(1.0, p.strong_line), egui::StrokeKind::Outside);
            self.selection_overlay(ui, slide_rect, k);
            self.canvas_pointer(ui, &resp, slide_rect, k);
            self.text_editor(ui, slide_rect, k);
            if resp.has_focus() && self.edit.is_none() {
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true })
                });
                self.canvas_keys(ui);
            }
            if self.edit.is_none() {
                resp.context_menu(|ui| self.context_menu(ui));
            }
        });
    }

    fn el_rect(e: &Element, slide: Rect, k: f32) -> Rect {
        Rect::from_min_size(slide.min + vec2(e.x * k, e.y * k), vec2(e.w * k, e.h * k))
    }

    fn selection_overlay(&self, ui: &Ui, slide: Rect, k: f32) {
        let p = pal(ui.ctx());
        let painter = ui.painter();
        for (vert, v) in &self.guides {
            if *vert {
                let x = slide.left() + v * k;
                painter.vline(x, slide.y_range(), stroke(1.0, Color32::from_rgb(0xd0, 0x4a, 0x7a)));
            } else {
                let y = slide.top() + v * k;
                painter.hline(slide.x_range(), y, stroke(1.0, Color32::from_rgb(0xd0, 0x4a, 0x7a)));
            }
        }
        let single = self.sel.len() == 1;
        for id in &self.sel {
            let Some(e) = find(&self.slide().elements, *id) else { continue };
            let r = Self::el_rect(e, slide, k);
            let hp = handle_points(e, r);
            let outline = [hp[0], hp[2], hp[4], hp[6], hp[0]];
            let editing = self.edit.as_ref().map(|x| x.target.id() == *id).unwrap_or(false);
            if editing {
                painter.extend(egui::Shape::dashed_line(&outline, stroke(1.0, p.accent), 4.0, 3.0));
            } else {
                painter.add(egui::Shape::line(outline.to_vec(), stroke(1.0, p.accent)));
            }
            if single && !editing {
                painter.line_segment([hp[1], hp[8]], stroke(1.0, p.accent));
                painter.circle(hp[8], 4.5, Color32::WHITE, stroke(1.0, p.accent));
                for h in &hp[..8] {
                    painter.rect(Rect::from_center_size(*h, vec2(7.0, 7.0)), 0.0, Color32::WHITE, stroke(1.0, p.accent), egui::StrokeKind::Middle);
                }
            }
            if let (Some(Target::Cell(_, rr, cc)), Content::Table(t)) = (self.edit.as_ref().map(|x| x.target), &e.content) {
                if let Some(cr) = render::cell_rects(t, r).get(rr).and_then(|x| x.get(cc)) {
                    painter.rect_stroke(*cr, 0.0, stroke(2.0, p.accent), egui::StrokeKind::Inside);
                }
            }
        }
        if let Drag::Band { start } | Drag::Draw { start } = &self.drag {
            if let Some(pos) = ui.ctx().pointer_latest_pos() {
                let a = slide.min + start.to_vec2() * k;
                let r = Rect::from_two_pos(a, pos);
                if matches!(self.drag, Drag::Band { .. }) {
                    painter.rect(r, 0.0, p.accent_soft.gamma_multiply(0.4), stroke(1.0, p.accent), egui::StrokeKind::Middle);
                } else {
                    painter.rect_stroke(r, 0.0, stroke(1.0, p.accent), egui::StrokeKind::Middle);
                }
            }
        }
    }

    fn hit(&self, sp: egui::Pos2) -> Option<u64> {
        self.slide().elements.iter().rev().find(|e| e.contains(sp.x, sp.y)).map(|e| e.id)
    }

    fn cell_at(&self, id: u64, pos: egui::Pos2, slide: Rect, k: f32) -> Option<(usize, usize)> {
        let e = find(&self.slide().elements, id)?;
        let Content::Table(t) = &e.content else { return None };
        let rects = render::cell_rects(t, Self::el_rect(e, slide, k));
        for (r, row) in rects.iter().enumerate() {
            for (c, cr) in row.iter().enumerate() {
                let merged = t.cells.get(r).and_then(|x| x.get(c)).map(|c| c.merged).unwrap_or(false);
                if !merged && cr.contains(pos) {
                    return Some((r, c));
                }
            }
        }
        None
    }

    fn begin_for(&mut self, id: u64, pos: egui::Pos2, slide: Rect, k: f32, all: bool) {
        let e = find(&self.slide().elements, id);
        match e.map(|e| &e.content) {
            Some(Content::Shape(s)) if s.geom != Geom::Line => self.begin_text(Target::El(id), all),
            Some(Content::Table(_)) => {
                if let Some((r, c)) = self.cell_at(id, pos, slide, k) {
                    self.begin_text(Target::Cell(id, r, c), all);
                }
            }
            _ => {}
        }
    }

    fn canvas_pointer(&mut self, ui: &mut Ui, resp: &egui::Response, slide: Rect, k: f32) {
        let ctx = ui.ctx().clone();
        let Some(pos) = resp.interact_pointer_pos().or(resp.hover_pos()) else {
            return;
        };
        let sp = pos2((pos.x - slide.left()) / k, (pos.y - slide.top()) / k);
        let shift = ctx.input(|i| i.modifiers.shift);
        // handles of a single selection
        let handle = if self.sel.len() == 1 && self.edit.is_none() {
            find(&self.slide().elements, self.sel[0]).and_then(|e| {
                let hp = handle_points(e, Self::el_rect(e, slide, k));
                hp.iter().position(|h| h.distance(pos) < 6.0).map(|i| (e.id, i as u8, e.rot))
            })
        } else {
            None
        };
        let hit = self.hit(sp);
        if self.drag == Drag::None && resp.hovered() {
            if self.tool != Tool::Select {
                ctx.set_cursor_icon(CursorIcon::Crosshair);
            } else if let Some((_, h, rot)) = handle {
                ctx.set_cursor_icon(if h == 8 { CursorIcon::Grab } else { handle_cursor(h, rot) });
            } else if hit.is_some() {
                ctx.set_cursor_icon(CursorIcon::Move);
            }
        }
        let pressed = ctx.input(|i| i.pointer.primary_pressed()) && (resp.hovered() || resp.is_pointer_button_down_on());
        if pressed {
            resp.request_focus();
            if self.tool != Tool::Select {
                self.finish_edit();
                self.drag = Drag::Draw { start: sp };
            } else if let Some((id, h, _)) = handle {
                self.snapshot();
                if h == 8 {
                    self.drag = Drag::Rotate { id };
                } else if let Some(e) = find(&self.slide().elements, id) {
                    self.drag = Drag::Resize { id, handle: h, orig: (e.x, e.y, e.w, e.h), start: sp };
                }
            } else if let Some(id) = hit {
                let was_only = self.sel == [id];
                let editing_this = self.edit.as_ref().map(|e| e.target.id() == id).unwrap_or(false);
                if editing_this {
                    // a click on the border of the box being edited, or another cell of the table
                    if let Some(Target::Cell(..)) = self.edit.as_ref().map(|e| e.target) {
                        self.begin_for(id, pos, slide, k, false);
                        return;
                    }
                }
                self.finish_edit();
                if shift {
                    if let Some(i) = self.sel.iter().position(|x| *x == id) {
                        self.sel.remove(i);
                    } else {
                        self.sel.push(id);
                    }
                } else if !self.sel.contains(&id) {
                    self.sel = vec![id];
                }
                let orig = self.sel.iter().filter_map(|i| find(&self.slide().elements, *i)).map(|e| (e.id, e.x, e.y)).collect();
                self.drag = Drag::Move { start: sp, orig, moved: false };
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("slide-click-edit"), was_only && !shift));
            } else {
                self.finish_edit();
                if !shift {
                    self.sel.clear();
                }
                self.drag = Drag::Band { start: sp };
            }
        }
        if resp.dragged() || ctx.input(|i| i.pointer.primary_down()) {
            match self.drag.clone() {
                Drag::Move { start, orig, moved } => {
                    let mut d = sp - start;
                    if !moved && d.length() * k < 3.0 {
                        return;
                    }
                    if !moved {
                        self.snapshot();
                        if let Drag::Move { moved, .. } = &mut self.drag {
                            *moved = true;
                        }
                    }
                    // snapping to the slide's edges and centre, and to other objects
                    self.guides.clear();
                    let boxes: Vec<(f32, f32, f32, f32)> =
                        orig.iter().filter_map(|(id, ox, oy)| find(&self.slide().elements, *id).map(|e| (*ox, *oy, e.w, e.h))).collect();
                    if !boxes.is_empty() && !ctx.input(|i| i.modifiers.alt) {
                        let l = boxes.iter().map(|b| b.0).fold(f32::MAX, f32::min) + d.x;
                        let t = boxes.iter().map(|b| b.1).fold(f32::MAX, f32::min) + d.y;
                        let r = boxes.iter().map(|b| b.0 + b.2).fold(f32::MIN, f32::max) + d.x;
                        let b = boxes.iter().map(|b| b.1 + b.3).fold(f32::MIN, f32::max) + d.y;
                        let mut xs = vec![0.0, self.pres.width / 2.0, self.pres.width];
                        let mut ys = vec![0.0, self.pres.height / 2.0, self.pres.height];
                        for e in &self.slide().elements {
                            if self.sel.contains(&e.id) {
                                continue;
                            }
                            xs.extend([e.x, e.x + e.w / 2.0, e.x + e.w]);
                            ys.extend([e.y, e.y + e.h / 2.0, e.y + e.h]);
                        }
                        let tol = 6.0 / k;
                        let snap = |vals: [f32; 3], cands: &[f32]| -> Option<(f32, f32)> {
                            let mut best: Option<(f32, f32)> = None;
                            for v in vals {
                                for c in cands {
                                    let dd = c - v;
                                    if dd.abs() < tol && best.map(|b| dd.abs() < b.0.abs()).unwrap_or(true) {
                                        best = Some((dd, *c));
                                    }
                                }
                            }
                            best
                        };
                        if let Some((dx, at)) = snap([l, (l + r) / 2.0, r], &xs) {
                            d.x += dx;
                            self.guides.push((true, at));
                        }
                        if let Some((dy, at)) = snap([t, (t + b) / 2.0, b], &ys) {
                            d.y += dy;
                            self.guides.push((false, at));
                        }
                    }
                    let cur = self.cur;
                    for (id, ox, oy) in orig {
                        if let Some(e) = find_mut(&mut self.pres.slides[cur].elements, id) {
                            let (dx, dy) = (ox + d.x - e.x, oy + d.y - e.y);
                            super::shift(e, dx, dy);
                        }
                    }
                    self.dirty = true;
                }
                Drag::Resize { id, handle, orig, start } => {
                    let rot = find(&self.slide().elements, id).map(|e| e.rot).unwrap_or(0.0).to_radians();
                    let d = sp - start;
                    let (s, c) = (-rot).sin_cos();
                    let d = vec2(d.x * c - d.y * s, d.x * s + d.y * c);
                    let (mut x, mut y, mut w, mut h) = orig;
                    let left = matches!(handle, 0 | 6 | 7);
                    let right = matches!(handle, 2 | 3 | 4);
                    let top = matches!(handle, 0 | 1 | 2);
                    let bottom = matches!(handle, 4 | 5 | 6);
                    if left {
                        x += d.x;
                        w -= d.x;
                    }
                    if right {
                        w += d.x;
                    }
                    if top {
                        y += d.y;
                        h -= d.y;
                    }
                    if bottom {
                        h += d.y;
                    }
                    let is_pic = matches!(find(&self.slide().elements, id).map(|e| &e.content), Some(Content::Picture(_)));
                    let corner = matches!(handle, 0 | 2 | 4 | 6);
                    if corner && (shift ^ is_pic) {
                        let ar = orig.3 / orig.2.max(0.01);
                        let nh = w * ar;
                        if top {
                            y += h - nh;
                        }
                        h = nh;
                    }
                    let line = matches!(find(&self.slide().elements, id).map(|e| &e.content), Some(Content::Shape(s)) if s.geom == Geom::Line);
                    let min = if line { 0.5 } else { 4.0 };
                    if w < min {
                        if left {
                            x -= min - w;
                        }
                        w = min;
                    }
                    if h < min {
                        if top {
                            y -= min - h;
                        }
                        h = min;
                    }
                    self.resize_el(id, x, y, w, h);
                }
                Drag::Rotate { id } => {
                    if let Some(e) = find_mut(&mut self.pres.slides[self.cur].elements, id) {
                        let c = pos2(e.x + e.w / 2.0, e.y + e.h / 2.0);
                        let v = sp - c;
                        let mut a = v.y.atan2(v.x).to_degrees() + 90.0;
                        if shift {
                            a = (a / 15.0).round() * 15.0;
                        } else {
                            let r = (a / 90.0).round() * 90.0;
                            if (a - r).abs() < 3.0 {
                                a = r;
                            }
                        }
                        e.rot = (a + 360.0) % 360.0;
                        self.dirty = true;
                    }
                }
                _ => {}
            }
        }
        let released = resp.drag_stopped() || (self.drag != Drag::None && !ctx.input(|i| i.pointer.primary_down()));
        if released {
            let drag = std::mem::replace(&mut self.drag, Drag::None);
            self.guides.clear();
            match drag {
                Drag::Band { start } => {
                    let r = Rect::from_two_pos(start, sp);
                    if r.width() * k > 2.0 || r.height() * k > 2.0 {
                        let ids: Vec<u64> = self
                            .slide()
                            .elements
                            .iter()
                            .filter(|e| r.contains_rect(Rect::from_min_size(pos2(e.x, e.y), vec2(e.w, e.h))))
                            .map(|e| e.id)
                            .collect();
                        for id in ids {
                            if !self.sel.contains(&id) {
                                self.sel.push(id);
                            }
                        }
                    }
                }
                Drag::Draw { start } => {
                    let mut r = Rect::from_two_pos(start, sp);
                    let tiny = r.width() * k < 5.0 && r.height() * k < 5.0;
                    match self.tool {
                        Tool::TextBox => {
                            let w = if tiny { 420.0 } else { r.width().max(40.0) };
                            let e = self.new_textbox(start.x, start.y, w);
                            self.add_element(e);
                            let id = *self.sel.last().unwrap();
                            self.begin_text(Target::El(id), false);
                        }
                        Tool::Shape(g) => {
                            if tiny {
                                r = Rect::from_min_size(start, if g == Geom::Line { vec2(200.0, 0.0) } else { vec2(160.0, 110.0) });
                            }
                            if shift && g != Geom::Line {
                                let s = r.width().max(r.height());
                                r = Rect::from_min_size(r.min, vec2(s, s));
                            }
                            let mut e = self.new_shape(g, r.left(), r.top(), r.width().max(1.0), r.height().max(1.0));
                            if g == Geom::Line {
                                // the line runs from where the drag started to where it ended
                                e.flip_h = sp.x < start.x;
                                e.flip_v = sp.y < start.y;
                            }
                            self.add_element(e);
                        }
                        Tool::Select => {}
                    }
                    self.tool = Tool::Select;
                }
                Drag::Move { moved: false, .. } => {
                    let again = ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("slide-click-edit"))).unwrap_or(false);
                    if again && resp.clicked() && !resp.double_clicked() {
                        if let Some(id) = hit {
                            self.begin_for(id, pos, slide, k, false);
                        }
                    }
                }
                _ => {}
            }
        }
        if resp.double_clicked() {
            if let Some(id) = hit {
                self.begin_for(id, pos, slide, k, false);
            }
        }
    }

    fn text_editor(&mut self, ui: &mut Ui, slide: Rect, k: f32) {
        let Some(ed) = &self.edit else { return };
        let target = ed.target;
        let cur = self.cur;
        let Some(e) = find(&self.pres.slides[cur].elements, target.id()) else {
            self.edit = None;
            return;
        };
        let er = Self::el_rect(e, slide, k);
        let ph = e.placeholder;
        let (body, box_rect, table) = match (target, &e.content) {
            (Target::El(_), Content::Shape(s)) => (s.text.clone(), er, None),
            (Target::Cell(_, r, c), Content::Table(t)) => {
                let Some(cr) = render::cell_rects(t, er).get(r).and_then(|x| x.get(c)).copied() else {
                    self.edit = None;
                    return;
                };
                let header = t.header && r == 0;
                let col = if header {
                    Some(c32(if self.pres.theme.color(ThemeSlot::Background).is_dark() { self.pres.theme.color(ThemeSlot::Text) } else { Color::WHITE }))
                } else {
                    None
                };
                (t.cells[r][c].text.clone(), cr, Some((14.0, col, header)))
            }
            _ => {
                self.edit = None;
                return;
            }
        };
        let textbox = matches!(&e.content, Content::Shape(s) if s.textbox);
        let area = render::text_rect(&body, box_rect, k);
        let s = render::fit_scale(ui.painter(), &self.pres, &body, ph, area, k, table);
        let id = egui::Id::new(TEXT_ID);
        let ctx = ui.ctx().clone();
        // keys handled here rather than by the text field
        let (esc, tab, shift_tab, cmd_b, cmd_i, cmd_u, bigger, smaller) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::Escape),
                i.consume_key(Modifiers::NONE, Key::Tab),
                i.consume_key(Modifiers::SHIFT, Key::Tab),
                i.consume_key(Modifiers::COMMAND, Key::B),
                i.consume_key(Modifiers::COMMAND, Key::I),
                i.consume_key(Modifiers::COMMAND, Key::U),
                i.consume_key(Modifiers::COMMAND, Key::CloseBracket),
                i.consume_key(Modifiers::COMMAND, Key::OpenBracket),
            )
        });
        if esc {
            self.finish_edit();
            self.focus_next = true;
            return;
        }
        let (run, _) = self.cur_run();
        let def = self.pres.default_run(ph).1;
        if cmd_b {
            self.format_text(move |r| r.bold = !run.bold);
        }
        if cmd_i {
            self.format_text(move |r| r.italic = !run.italic);
        }
        if cmd_u {
            self.format_text(move |r| r.underline = !run.underline);
        }
        if bigger {
            self.format_text(move |r| r.size = Some((r.size.unwrap_or(def) + 2.0).min(400.0)));
        }
        if smaller {
            self.format_text(move |r| r.size = Some((r.size.unwrap_or(def) - 2.0).max(4.0)));
        }
        if let Target::Cell(tid, r, c) = target {
            if tab || shift_tab {
                // move between cells
                if let Some(Element { content: Content::Table(t), .. }) = find(&self.pres.slides[cur].elements, tid) {
                    let (nr, nc) = (t.rows.len(), t.cols.len());
                    let mut idx = (r * nc + c) as i64 + if shift_tab { -1 } else { 1 };
                    idx = idx.rem_euclid((nr * nc) as i64);
                    let (r2, c2) = (idx as usize / nc, idx as usize % nc);
                    self.begin_text(Target::Cell(tid, r2, c2), true);
                }
                return;
            }
        } else if tab || shift_tab {
            self.format_paras(move |p| p.level = if shift_tab { p.level.saturating_sub(1) } else { (p.level + 1).min(8) });
        }
        let body = target_body(&self.pres.slides[cur], target).cloned().unwrap_or(body);
        let pres = &self.pres;
        let ed = self.edit.as_mut().unwrap();
        let pending = ed.pending.clone();
        let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
            let mut b = body.clone();
            body_sync(&mut b, text.as_str(), pending.as_ref());
            let job = render::edit_job(pres, &b, ph, wrap, k, s, table);
            render::align_rows(ui.fonts_mut(|f| f.layout_job(job)), &b, wrap)
        };
        // place the field according to the vertical anchor
        let h = {
            let job = render::edit_job(pres, &body, ph, area.width(), k, s, table);
            ui.painter().layout_job(job).size().y
        };
        let top = match body.anchor {
            VAlign::Top => area.top(),
            VAlign::Middle => area.center().y - h / 2.0,
            VAlign::Bottom => area.bottom() - h,
        };
        let field = Rect::from_min_size(pos2(area.left(), top), vec2(area.width().max(8.0), h.max(8.0)));
        // on the frame of a click, egui takes focus away from widgets that were not under the pointer last
        // frame, so a freshly opened field asks for focus one frame later
        let clicking = ctx.input(|i| i.pointer.any_click() || i.pointer.any_pressed());
        if ed.focus && clicking {
            ctx.request_repaint();
        }
        if ed.focus && !clicking {
            let mut st = egui::text_edit::TextEditState::load(&ctx, id).unwrap_or_default();
            let (a, b) = ed.range;
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(a), egui::text::CCursor::new(b))));
            st.store(&ctx, id);
            ctx.memory_mut(|m| m.request_focus(id));
            ed.focus = false;
        }
        let out = ui
            .scope_builder(egui::UiBuilder::new().max_rect(field.expand2(vec2(0.0, 2.0))), |ui| {
                egui::TextEdit::multiline(&mut ed.text)
                    .id(id)
                    .frame(false)
                    .margin(egui::Margin::ZERO)
                    .desired_width(area.width())
                    .desired_rows(1)
                    .layouter(&mut layouter)
                    .lock_focus(true)
                    .show(ui)
            })
            .inner;
        if let Some(r) = out.cursor_range {
            ed.range = (r.secondary.index, r.primary.index);
        }
        // bullets in front of paragraphs
        let bullets = render::edit_bullets(&body);
        if !bullets.is_empty() {
            let defaults = render::run_defaults(pres, ph, table);
            let mut para = 0;
            let mut starts = vec![];
            let mut at_start = true;
            for row in &out.galley.rows {
                if at_start {
                    starts.push((para, row.pos.y + out.galley_pos.y, row.rect().height()));
                }
                at_start = row.row.ends_with_newline;
                if row.row.ends_with_newline {
                    para += 1;
                }
            }
            for (pi, label) in bullets {
                if let (Some((_, y, _)), Some(p)) = (starts.iter().find(|s| s.0 == pi), body.paras.get(pi)) {
                    let (_, bl) = render::indent_of(p);
                    let first = p.runs.first().cloned().unwrap_or_default();
                    let mut f = render::text_format(&first, &defaults, &pres.theme, PT * k * s, p.line);
                    f.underline = egui::Stroke::NONE;
                    let mut job = egui::text::LayoutJob::default();
                    job.append(&label, 0.0, f);
                    let g = ui.painter().layout_job(job);
                    ui.painter().galley(pos2(area.left() + bl * k, *y), g, Color32::BLACK);
                }
            }
        }
        let changed = out.response.changed();
        let gh = out.galley.size().y;
        if changed {
            self.sync_text();
            // text boxes grow with their text
            if textbox {
                if let Some(e) = find_mut(&mut self.pres.slides[cur].elements, target.id()) {
                    let need = gh / k + body.inset[1] + body.inset[3];
                    if need > e.h + 0.5 {
                        e.h = need;
                    }
                }
            }
        }
    }

    fn canvas_keys(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let events = ui.input(|i| i.events.clone());
        for ev in events {
            match ev {
                Event::Copy => {
                    let t = self.copy_sel();
                    ctx.copy_text(t);
                }
                Event::Cut => {
                    let t = self.copy_sel();
                    ctx.copy_text(t);
                    self.delete_sel();
                }
                Event::Paste(t) => {
                    let ours = !self.clip.is_empty() && self.clip.iter().filter_map(|e| e.text()).map(|t| t.text()).collect::<Vec<_>>().join("\n") == t;
                    if ours || t.is_empty() {
                        self.paste_elements();
                    } else {
                        self.paste_text(&t);
                    }
                }
                Event::Text(t) => {
                    if ui.input(|i| i.modifiers.command) {
                        continue;
                    }
                    if self.sel.len() == 1 {
                        let id = self.sel[0];
                        if matches!(find(&self.slide().elements, id).map(|e| &e.content), Some(Content::Shape(s)) if s.geom != Geom::Line) {
                            self.begin_text(Target::El(id), false);
                            if let Some(ed) = &mut self.edit {
                                ed.text.push_str(&t);
                                let n = ed.text.chars().count();
                                ed.range = (n, n);
                            }
                            self.sync_text();
                            return;
                        }
                    }
                }
                Event::Key { key, pressed: true, modifiers: m, .. } => self.canvas_key(&ctx, key, m),
                _ => {}
            }
        }
    }

    fn canvas_key(&mut self, ctx: &egui::Context, key: Key, m: Modifiers) {
        let cmd = m.command;
        let step = if m.shift { 10.0 } else { 1.0 };
        match key {
            Key::Delete | Key::Backspace => self.delete_sel(),
            Key::ArrowLeft if !self.sel.is_empty() => self.nudge(-step, 0.0),
            Key::ArrowRight if !self.sel.is_empty() => self.nudge(step, 0.0),
            Key::ArrowUp if !self.sel.is_empty() => self.nudge(0.0, -step),
            Key::ArrowDown if !self.sel.is_empty() => self.nudge(0.0, step),
            Key::ArrowUp | Key::ArrowLeft | Key::PageUp => {
                if self.cur > 0 {
                    self.go(self.cur - 1);
                }
            }
            Key::ArrowDown | Key::ArrowRight | Key::PageDown => {
                if self.cur + 1 < self.pres.slides.len() {
                    self.go(self.cur + 1);
                }
            }
            Key::Home if self.sel.is_empty() => self.go(0),
            Key::End if self.sel.is_empty() => self.go(self.pres.slides.len() - 1),
            Key::Escape => {
                self.sel.clear();
                self.tool = Tool::Select;
            }
            Key::Enter | Key::F2 if self.sel.len() == 1 => {
                let id = self.sel[0];
                if matches!(find(&self.slide().elements, id).map(|e| &e.content), Some(Content::Shape(s)) if s.geom != Geom::Line) {
                    self.begin_text(Target::El(id), true);
                }
            }
            Key::F5 => {
                let from = if m.shift { self.cur } else { 0 };
                self.start_show(ctx, from);
            }
            Key::A if cmd => self.sel = self.slide().elements.iter().map(|e| e.id).collect(),
            Key::D if cmd => self.duplicate_sel(),
            Key::G if cmd && m.shift => self.ungroup(),
            Key::G if cmd => self.group(),
            Key::M if cmd => self.add_slide(Layout::TitleAndContent),
            Key::Z if cmd && m.shift => self.redo(),
            Key::Z if cmd => self.undo(),
            Key::Y if cmd => self.redo(),
            Key::B if cmd => {
                let v = !self.cur_run().0.bold;
                self.format_text(move |r| r.bold = v);
            }
            Key::I if cmd => {
                let v = !self.cur_run().0.italic;
                self.format_text(move |r| r.italic = v);
            }
            Key::U if cmd => {
                let v = !self.cur_run().0.underline;
                self.format_text(move |r| r.underline = v);
            }
            _ => {}
        }
    }

    fn context_menu(&mut self, ui: &mut Ui) {
        let has = !self.sel.is_empty();
        if ui.add_enabled(has, egui::Button::new("Cut")).clicked() {
            let t = self.copy_sel();
            ui.ctx().copy_text(t);
            self.delete_sel();
            ui.close();
        }
        if ui.add_enabled(has, egui::Button::new("Copy")).clicked() {
            let t = self.copy_sel();
            ui.ctx().copy_text(t);
            ui.close();
        }
        if ui.add_enabled(!self.clip.is_empty(), egui::Button::new("Paste")).clicked() {
            self.paste_elements();
            ui.close();
        }
        if ui.add_enabled(has, egui::Button::new("Duplicate")).clicked() {
            self.duplicate_sel();
            ui.close();
        }
        if ui.add_enabled(has, egui::Button::new("Delete")).clicked() {
            self.delete_sel();
            ui.close();
        }
        ui.separator();
        ui.menu_button("Arrange", |ui| self.arrange_menu(ui));
        ui.separator();
        if ui.button("New Slide").clicked() {
            self.add_slide(Layout::TitleAndContent);
            ui.close();
        }
        ui.menu_button("Slide Layout", |ui| {
            for l in Layout::ALL {
                if ui.button(l.label()).clicked() {
                    self.set_layout(l);
                    ui.close();
                }
            }
        });
    }

    // ------------------------------------------------------------ slide show

    fn next_visible(&self, from: usize) -> Option<usize> {
        (from..self.pres.slides.len()).find(|i| !self.pres.slides[*i].hidden)
    }

    fn prev_visible(&self, from: usize) -> Option<usize> {
        (0..=from).rev().find(|i| !self.pres.slides[*i].hidden)
    }

    pub fn start_show(&mut self, ctx: &egui::Context, from: usize) {
        self.finish_edit();
        let Some(first) = self.next_visible(from).or_else(|| self.next_visible(0)) else {
            self.message = "Every slide is hidden".into();
            return;
        };
        let now = ctx.input(|i| i.time);
        self.show = Some(Show { slide: first, step: 0, since: now, step_since: now, prev: None, black: false, last_move: now });
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
    }

    fn end_show(&mut self, ctx: &egui::Context) {
        if let Some(s) = self.show.take() {
            self.cur = s.slide.min(self.pres.slides.len() - 1);
            self.sel.clear();
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        self.focus_next = true;
    }

    fn show_next(&mut self, ctx: &egui::Context, now: f64) {
        let n = self.pres.slides.len();
        let Some(sh) = &self.show else { return };
        if sh.slide >= n {
            self.end_show(ctx);
            return;
        }
        let groups = anim_groups(&self.pres.slides[sh.slide]).len();
        let slide = sh.slide;
        let step = sh.step;
        let next = self.next_visible(slide + 1);
        let sh = self.show.as_mut().unwrap();
        if step < groups {
            sh.step += 1;
            sh.step_since = now;
        } else {
            sh.prev = Some(slide);
            sh.slide = next.unwrap_or(n);
            sh.step = 0;
            sh.since = now;
            sh.step_since = now;
        }
    }

    fn show_prev(&mut self, now: f64) {
        let Some(sh) = &self.show else { return };
        let n = self.pres.slides.len();
        if sh.slide < n && sh.step > 0 {
            let sh = self.show.as_mut().unwrap();
            sh.step -= 1;
            sh.step_since = now - 10.0;
            return;
        }
        let from = sh.slide.min(n);
        if from == 0 {
            return;
        }
        if let Some(p) = self.prev_visible(from - 1) {
            let steps = anim_groups(&self.pres.slides[p]).len();
            let sh = self.show.as_mut().unwrap();
            sh.slide = p;
            sh.step = steps;
            sh.prev = None;
            sh.since = now - 10.0;
            sh.step_since = now - 10.0;
        }
    }

    pub fn show_ui(&mut self, ctx: &egui::Context, images: &mut ImageCache) {
        let now = ctx.input(|i| i.time);
        // input
        let (next, prev, esc, home, end, black, moved) = ctx.input(|i| {
            let k = |key| i.key_pressed(key);
            (
                k(Key::ArrowRight) || k(Key::ArrowDown) || k(Key::Space) || k(Key::Enter) || k(Key::PageDown) || k(Key::N) || i.pointer.primary_clicked(),
                k(Key::ArrowLeft) || k(Key::ArrowUp) || k(Key::Backspace) || k(Key::PageUp) || k(Key::P) || i.pointer.secondary_clicked(),
                k(Key::Escape),
                k(Key::Home),
                k(Key::End),
                k(Key::B) || k(Key::Period),
                i.pointer.delta().length() > 0.0,
            )
        });
        if esc {
            self.end_show(ctx);
            return;
        }
        if black {
            if let Some(s) = &mut self.show {
                s.black = !s.black;
            }
        } else if next {
            if self.show.as_ref().map(|s| s.black).unwrap_or(false) {
                self.show.as_mut().unwrap().black = false;
            } else {
                self.show_next(ctx, now);
            }
        } else if prev {
            self.show_prev(now);
        } else if home {
            if let Some(f) = self.next_visible(0) {
                let sh = self.show.as_mut().unwrap();
                sh.slide = f;
                sh.step = 0;
                sh.prev = None;
            }
        } else if end {
            if let Some(l) = self.prev_visible(self.pres.slides.len() - 1) {
                let steps = anim_groups(&self.pres.slides[l]).len();
                let sh = self.show.as_mut().unwrap();
                sh.slide = l;
                sh.step = steps;
                sh.prev = None;
            }
        }
        let Some(sh) = &mut self.show else { return };
        if moved {
            sh.last_move = now;
        }
        let n = self.pres.slides.len();
        let (slide_i, step, since, step_since, prev, is_black, last_move) = (sh.slide, sh.step, sh.since, sh.step_since, sh.prev, sh.black, sh.last_move);
        // auto-advance once everything on the slide is shown
        if slide_i < n {
            let s = &self.pres.slides[slide_i];
            let groups = anim_groups(s).len();
            if let Some(a) = s.transition.auto_advance {
                if step >= groups && !is_black {
                    let wait = (a as f64 - (now - since.max(step_since))).max(0.0);
                    if wait <= 0.0 {
                        self.show_next(ctx, now);
                    } else {
                        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait.min(1.0)));
                    }
                }
            }
        }
        let mut animating = false;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::BLACK)).show(ctx, |ui| {
            let full = ui.max_rect();
            if is_black {
                return;
            }
            if slide_i >= n {
                ui.painter().text(
                    full.center(),
                    Align2::CENTER_CENTER,
                    "End of slide show. Click to exit.",
                    FontId::proportional(16.0),
                    Color32::from_gray(160),
                );
                return;
            }
            let k = (full.width() / self.pres.width).min(full.height() / self.pres.height);
            let rect = Rect::from_center_size(full.center(), vec2(self.pres.width * k, self.pres.height * k));
            let slide = &self.pres.slides[slide_i];
            let groups = anim_groups(slide);
            // per-element visibility from the animation steps
            let fx_for = |id: u64| -> Option<Fx> {
                let Some(ai) = slide.animations.iter().position(|a| a.element == id) else { return Some(Fx::default()) };
                let gi = groups.iter().position(|g| g.contains(&ai)).unwrap_or(0);
                if gi >= step {
                    return None;
                }
                if gi + 1 < step {
                    return Some(Fx::default());
                }
                let a = &slide.animations[ai];
                let t = ((now - step_since) as f32 / a.duration.max(0.01)).clamp(0.0, 1.0);
                let e = ease(t);
                Some(match a.effect {
                    AnimEffect::Appear => Fx::default(),
                    AnimEffect::Fade => Fx { opacity: t, ..Default::default() },
                    AnimEffect::FlyIn => Fx { dy: (1.0 - e) * rect.height() * 0.6, opacity: t.min(1.0) * 0.6 + 0.4, ..Default::default() },
                    AnimEffect::Zoom => Fx { scale: 0.3 + 0.7 * e, opacity: t, ..Default::default() },
                    AnimEffect::Wipe => Fx { wipe: Some(e), ..Default::default() },
                })
            };
            if step > 0 {
                let longest = groups.get(step - 1).map(|g| g.iter().map(|i| slide.animations[*i].duration).fold(0.0f32, f32::max)).unwrap_or(0.0);
                animating |= now - step_since < longest as f64;
            }
            let tr = slide.transition;
            let tt = if prev.is_some() && tr.kind != TransitionKind::None { ((now - since) as f32 / tr.duration.max(0.01)).clamp(0.0, 1.0) } else { 1.0 };
            animating |= tt < 1.0;
            let te = ease(tt);
            let painter = ui.painter().clone();
            let mut rc = Rc { pres: &self.pres, images, ctx, mode: Mode::Show };
            if tt < 1.0 {
                if let Some(pi) = prev.filter(|p| *p < n) {
                    let pr = match tr.kind {
                        TransitionKind::Push => rect.translate(vec2(-te * rect.width(), 0.0)),
                        _ => rect,
                    };
                    render::paint_slide(&painter, &mut rc, &self.pres.slides[pi], pi + 1, pr, &|_| Some(Fx::default()));
                }
            }
            let mut p2 = painter.clone();
            let cur_rect = match tr.kind {
                _ if tt >= 1.0 => rect,
                TransitionKind::Push | TransitionKind::Cover => rect.translate(vec2((1.0 - te) * rect.width(), 0.0)),
                TransitionKind::Zoom => {
                    p2.multiply_opacity(te);
                    Rect::from_center_size(rect.center(), rect.size() * (0.6 + 0.4 * te))
                }
                TransitionKind::Fade => {
                    p2.multiply_opacity(te);
                    rect
                }
                TransitionKind::Wipe => {
                    p2 = p2.with_clip_rect(Rect::from_min_max(rect.min, pos2(rect.left() + rect.width() * te, rect.bottom())));
                    rect
                }
                TransitionKind::None => rect,
            };
            render::paint_slide(&p2, &mut rc, slide, slide_i + 1, cur_rect, &fx_for);
            if now - last_move < 2.5 {
                ui.painter().text(
                    full.right_bottom() - vec2(16.0, 14.0),
                    Align2::RIGHT_BOTTOM,
                    format!("{} / {}   Esc to exit", slide_i + 1, n),
                    FontId::proportional(12.0),
                    Color32::from_gray(120),
                );
                ctx.request_repaint_after(std::time::Duration::from_millis(500));
            } else {
                ctx.set_cursor_icon(CursorIcon::None);
            }
        });
        if animating {
            ctx.request_repaint();
        }
        if let Some(sh) = &mut self.show {
            if prev.is_some() && (now - since) as f32 > self.pres.slides.get(slide_i).map(|s| s.transition.duration).unwrap_or(0.0) {
                sh.prev = None;
            }
        }
    }
}

fn m_themes() -> Vec<affice_slides::model::Theme> {
    affice_slides::model::Theme::builtin()
}
