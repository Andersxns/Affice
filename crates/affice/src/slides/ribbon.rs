//! The Slides ribbon: Home, Insert, Design, Transitions, Animations, Slide Show and View, plus Shape
//! Format while something is selected.

use super::view::{m_themes, SIZES};
use super::{find, Dialog, SlidesTab, Tool};
use crate::icons::{self, Icon};
use crate::ribbon::{self, big, big_menu, big_toggle, group, row, small, small_enabled, small_menu, stack, text_toggle, toggle};
use crate::theme::{c32, pal, FONT_CHOICES};
use crate::widgets;
use affice_slides::model::*;
use eframe::egui::{self, vec2, Align2, FontId, Rect, RichText, Ui};

fn transition_icon(k: TransitionKind) -> Icon {
    match k {
        TransitionKind::None => Icon::NoEffect,
        TransitionKind::Fade => Icon::Fade,
        TransitionKind::Push => Icon::Push,
        TransitionKind::Wipe => Icon::Wipe,
        TransitionKind::Cover => Icon::Cover,
        TransitionKind::Zoom => Icon::ZoomIn,
    }
}

fn effect_tile(ui: &Ui, r: Rect, icon: Icon, label: &str) {
    let p = pal(ui.ctx());
    icons::paint(ui.painter(), Rect::from_center_size(egui::pos2(r.center().x, r.top() + 16.0), vec2(28.0, 28.0)), icon, &p, true);
    ui.painter().text(egui::pos2(r.center().x, r.bottom() - 8.0), Align2::CENTER_CENTER, label, FontId::proportional(11.0), p.text);
}

impl SlidesTab {
    pub fn ribbon_tabs(&self) -> Vec<(&'static str, bool)> {
        let mut v =
            vec![("Home", false), ("Insert", false), ("Design", false), ("Transitions", false), ("Animations", false), ("Slide Show", false), ("View", false)];
        if !self.sel.is_empty() {
            v.push(("Shape Format", true));
        }
        v
    }

    pub fn ribbon(&mut self, ui: &mut Ui, tab: &str) {
        match tab {
            "Insert" => self.rb_insert(ui),
            "Design" => self.rb_design(ui),
            "Transitions" => self.rb_transitions(ui),
            "Animations" => self.rb_animations(ui),
            "Slide Show" => self.rb_show(ui),
            "View" => self.rb_view(ui),
            "Shape Format" => self.rb_format(ui),
            _ => self.rb_home(ui),
        }
    }

    fn new_slide_menu(&mut self, ui: &mut Ui) {
        for l in Layout::ALL {
            if ui.button(l.label()).clicked() {
                self.add_slide(l);
                ui.close();
            }
        }
        ui.separator();
        if ui.button("Duplicate Slide").clicked() {
            self.duplicate_slide();
            ui.close();
        }
    }

    fn rb_home(&mut self, ui: &mut Ui) {
        let has = !self.sel.is_empty() && self.edit.is_none();
        group(ui, "Clipboard", |ui| {
            let paste = crate::ribbon::big_split(ui, Icon::Paste, "Paste", "Paste (Ctrl+V)", |ui| {
                if ui.add_enabled(has, egui::Button::new("Duplicate (Ctrl+D)")).clicked() {
                    self.duplicate_sel();
                    ui.close();
                }
            });
            if paste {
                if self.edit.is_some() || self.clip.is_empty() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                } else {
                    self.paste_elements();
                }
            }
            stack(ui, |ui| {
                if small_enabled(ui, has, Icon::Cut, "Cut", "Cut (Ctrl+X)").clicked() {
                    let t = self.copy_sel();
                    ui.ctx().copy_text(t);
                    self.delete_sel();
                }
                if small_enabled(ui, has, Icon::Copy, "Copy", "Copy (Ctrl+C)").clicked() {
                    let t = self.copy_sel();
                    ui.ctx().copy_text(t);
                }
                if let Some(sticky) = crate::ribbon::format_painter(ui, self.brush.is_some()) {
                    self.pick_brush(sticky);
                }
            });
        });
        group(ui, "Slides", |ui| {
            big_menu(ui, Icon::NewSlide, "New Slide", "Add a slide (Ctrl+M)", |ui| self.new_slide_menu(ui));
            stack(ui, |ui| {
                small_menu(ui, Some(Icon::Layout), "Layout", "Change the layout of this slide", |ui| {
                    let cur = self.slide().layout;
                    for l in Layout::ALL {
                        if ui.radio(cur == l, l.label()).clicked() {
                            self.set_layout(l);
                            ui.close();
                        }
                    }
                });
                if small(ui, Icon::Delete, "Delete", "Delete this slide").clicked() {
                    self.delete_slide();
                }
            });
        });
        let (run, para) = self.cur_run();
        let ph = self.sel_ph();
        let def = self.pres.default_run(ph);
        group(ui, "Font", |ui| {
            stack(ui, |ui| {
                row(ui, |ui| {
                    let font = run.font.clone().unwrap_or(def.0.clone());
                    ribbon::combo(ui, "sl-font", 110.0, &font, |ui| {
                        for f in FONT_CHOICES {
                            let (fam, _) = crate::theme::family(f, false, false);
                            if ui.selectable_label(font == *f, RichText::new(*f).family(fam).size(14.0)).clicked() {
                                let f = f.to_string();
                                self.format_text(move |r| r.font = Some(f.clone()));
                            }
                        }
                    });
                    let size = run.size.unwrap_or(def.1);
                    ribbon::combo(ui, "sl-size", 40.0, &format!("{}", size.round()), |ui| {
                        for s in SIZES {
                            if ui.selectable_label((size - s).abs() < 0.1, format!("{s}")).clicked() {
                                self.format_text(move |r| r.size = Some(s));
                            }
                        }
                    });
                    ui.add_space(2.0);
                    let d = def.1;
                    if toggle(ui, false, Icon::Glyph("A+"), "Increase font size (Ctrl+])").clicked() {
                        self.format_text(move |r| r.size = Some((r.size.unwrap_or(d) + 2.0).min(400.0)));
                    }
                    if toggle(ui, false, Icon::Glyph("A−"), "Decrease font size (Ctrl+[)").clicked() {
                        self.format_text(move |r| r.size = Some((r.size.unwrap_or(d) - 2.0).max(4.0)));
                    }
                    if toggle(ui, false, Icon::Clear, "Clear all formatting").clicked() {
                        self.format_text(|r| {
                            let t = std::mem::take(&mut r.text);
                            let link = r.link.take();
                            *r = TextRun { text: t, link, ..Default::default() };
                        });
                    }
                });
                row(ui, |ui| {
                    if text_toggle(ui, run.bold, RichText::new("B").strong(), "Bold (Ctrl+B)").clicked() {
                        let v = !run.bold;
                        self.format_text(move |r| r.bold = v);
                    }
                    if text_toggle(ui, run.italic, RichText::new("I").italics(), "Italic (Ctrl+I)").clicked() {
                        let v = !run.italic;
                        self.format_text(move |r| r.italic = v);
                    }
                    if text_toggle(ui, run.underline, RichText::new("U").underline(), "Underline (Ctrl+U)").clicked() {
                        let v = !run.underline;
                        self.format_text(move |r| r.underline = v);
                    }
                    if text_toggle(ui, run.strike, RichText::new("abc").strikethrough(), "Strikethrough").clicked() {
                        let v = !run.strike;
                        self.format_text(move |r| r.strike = v);
                    }
                    ui.add_space(4.0);
                    let cur_col = run.color.map(|c| c.resolve(&self.pres.theme));
                    if let Some(c) = widgets::color_pick(ui, "sl-color", "A", cur_col, true, "Font colour") {
                        self.format_text(move |r| r.color = c.map(Paint::Rgb));
                    }
                });
            });
        });
        group(ui, "Paragraph", |ui| {
            stack(ui, |ui| {
                row(ui, |ui| {
                    let bullets = matches!(para.bullet, Some(Bullet::Char(_)));
                    if toggle(ui, bullets, Icon::Bullets, "Bullets").clicked() {
                        self.format_paras(move |p| p.bullet = if bullets { None } else { Some(Bullet::Char("•".into())) });
                    }
                    let numbers = matches!(para.bullet, Some(Bullet::Number));
                    if toggle(ui, numbers, Icon::Numbering, "Numbering").clicked() {
                        self.format_paras(move |p| p.bullet = if numbers { None } else { Some(Bullet::Number) });
                    }
                    ui.add_space(4.0);
                    if toggle(ui, false, Icon::IndentLess, "Decrease list level (Shift+Tab)").clicked() {
                        self.format_paras(|p| p.level = p.level.saturating_sub(1));
                    }
                    if toggle(ui, false, Icon::IndentMore, "Increase list level (Tab)").clicked() {
                        self.format_paras(|p| p.level = (p.level + 1).min(8));
                    }
                });
                row(ui, |ui| {
                    for (a, icon, tip) in [
                        (HAlign::Left, Icon::AlignLeft, "Align left"),
                        (HAlign::Center, Icon::AlignCenter, "Center"),
                        (HAlign::Right, Icon::AlignRight, "Align right"),
                        (HAlign::Justify, Icon::Justify, "Justify"),
                    ] {
                        if toggle(ui, para.align == a, icon, tip).clicked() {
                            self.format_paras(move |p| p.align = a);
                        }
                    }
                    ui.add_space(4.0);
                    small_menu(ui, Some(Icon::LineSpacing), "", "Line spacing", |ui| {
                        for (v, l) in [(1.0f32, "1.0"), (1.15, "1.15"), (1.5, "1.5"), (2.0, "2.0"), (2.5, "2.5"), (3.0, "3.0")] {
                            if ui.button(l).clicked() {
                                self.format_paras(move |p| p.line = if v == 1.0 { None } else { Some(v) });
                                ui.close();
                            }
                        }
                    });
                });
            });
        });
        group(ui, "Drawing", |ui| {
            big_menu(ui, Icon::Shapes, "Shapes", "Draw a shape", |ui| self.shape_menu(ui));
            big_menu(ui, Icon::Arrange, "Arrange", "Order, align and group objects", |ui| self.arrange_menu(ui));
        });
        group(ui, "Editing", |ui| {
            stack(ui, |ui| {
                if small(ui, Icon::SelectAll, "Select All", "Select every object on the slide (Ctrl+A)").clicked() {
                    self.finish_edit();
                    self.sel = self.slide().elements.iter().map(|e| e.id).collect();
                }
            });
        });
    }

    fn rb_insert(&mut self, ui: &mut Ui) {
        group(ui, "Slides", |ui| {
            big_menu(ui, Icon::NewSlide, "New Slide", "Add a slide (Ctrl+M)", |ui| self.new_slide_menu(ui));
        });
        group(ui, "Tables", |ui| {
            big_menu(ui, Icon::Table, "Table", "Insert a table", |ui| {
                if let Some((r, c)) = crate::doc::ribbon::table_picker(ui) {
                    self.insert_table(r, c);
                    ui.close();
                }
                ui.separator();
                if ui.button("Insert Table…").clicked() {
                    self.dialog = Dialog::Table { rows: 3, cols: 3 };
                    ui.close();
                }
            });
        });
        group(ui, "Images", |ui| {
            if big(ui, Icon::Picture, "Pictures", "Insert a picture from a file").clicked() {
                self.pick_image();
            }
        });
        group(ui, "Illustrations", |ui| {
            big_menu(ui, Icon::Shapes, "Shapes", "Draw a shape", |ui| self.shape_menu(ui));
            if big(ui, Icon::ChartColumn, "Chart", "Insert a chart").clicked() {
                self.insert_chart();
            }
        });
        group(ui, "Text", |ui| {
            if big_toggle(ui, self.tool == Tool::TextBox, Icon::TextBox, "Text Box", "Draw a text box").clicked() {
                self.tool = if self.tool == Tool::TextBox { Tool::Select } else { Tool::TextBox };
            }
            big_menu(ui, Icon::PageSetup, "Header & Footer", "Footer text and slide numbers", |ui| self.footer_menu(ui));
        });
    }

    fn footer_menu(&mut self, ui: &mut Ui) {
        let mut nums = self.pres.slide_numbers;
        if ui.checkbox(&mut nums, "Slide number").changed() {
            self.snapshot();
            self.pres.slide_numbers = nums;
        }
        ui.label("Footer");
        let mut footer = self.pres.footer.clone();
        if ui.add(egui::TextEdit::singleline(&mut footer).desired_width(200.0)).changed() {
            let ctx = ui.ctx().clone();
            self.snap_c(&ctx);
            self.pres.footer = footer;
        }
    }

    fn rb_design(&mut self, ui: &mut Ui) {
        group(ui, "Themes", |ui| {
            let themes = m_themes();
            let idx: Vec<usize> = (0..themes.len()).collect();
            let cur = self.pres.theme.name.clone();
            let picked = ribbon::gallery(
                ui,
                "sl-themes",
                &idx,
                6,
                vec2(84.0, 62.0),
                |i| themes[i].name == cur,
                |i| themes[i].name.clone(),
                |ui, r, i| {
                    let t = &themes[i];
                    let painter = ui.painter_at(r);
                    let slide = Rect::from_min_size(r.min, vec2(r.width(), r.height()));
                    painter.rect_filled(slide, 0.0, c32(t.color(ThemeSlot::Background)));
                    painter.rect_stroke(slide, 0.0, crate::theme::stroke(1.0, pal(ui.ctx()).hairline), egui::StrokeKind::Inside);
                    let (fam, _) = crate::theme::family(&t.major_font, false, false);
                    painter.text(egui::pos2(r.left() + 8.0, r.top() + 20.0), Align2::LEFT_CENTER, "Aa", FontId::new(20.0, fam), c32(t.color(ThemeSlot::Text)));
                    for (k, s) in [ThemeSlot::Accent1, ThemeSlot::Accent2, ThemeSlot::Accent3, ThemeSlot::Accent4].iter().enumerate() {
                        let w = (r.width() - 16.0) / 4.0;
                        painter.rect_filled(
                            Rect::from_min_size(egui::pos2(r.left() + 8.0 + k as f32 * w, r.bottom() - 14.0), vec2(w - 1.0, 6.0)),
                            0.0,
                            c32(t.color(*s)),
                        );
                    }
                },
            );
            if let Some(i) = picked {
                self.snapshot();
                self.pres.theme = themes[i].clone();
            }
        });
        group(ui, "Customize", |ui| {
            big_menu(ui, Icon::PageSize, "Slide Size", "Widescreen or standard slides", |ui| {
                let wide = (self.pres.width / self.pres.height - 16.0 / 9.0).abs() < 0.05;
                if ui.radio(wide, "Widescreen (16:9)").clicked() && !wide {
                    self.set_slide_size(1280.0, 720.0);
                    ui.close();
                }
                let std = (self.pres.width / self.pres.height - 4.0 / 3.0).abs() < 0.05;
                if ui.radio(std, "Standard (4:3)").clicked() && !std {
                    self.set_slide_size(960.0, 720.0);
                    ui.close();
                }
            });
        });
    }

    fn rb_transitions(&mut self, ui: &mut Ui) {
        let mut tr = self.slide().transition;
        group(ui, "Transition to This Slide", |ui| {
            let picked = ribbon::gallery(
                ui,
                "sl-trans",
                &TransitionKind::ALL,
                6,
                vec2(62.0, 62.0),
                |k| k == tr.kind,
                |k| k.label().to_string(),
                |ui, r, k| effect_tile(ui, r, transition_icon(k), k.label()),
            );
            if let Some(k) = picked {
                self.snapshot();
                self.slide_mut().transition.kind = k;
                tr.kind = k;
            }
        });
        group(ui, "Timing", |ui| {
            let ctx = ui.ctx().clone();
            let mut ch = false;
            stack(ui, |ui| {
                row(ui, |ui| {
                    ui.label("Duration");
                    ch |= widgets::num(ui, &mut tr.duration, 0.1..=5.0, 0.05, " s").changed();
                });
                row(ui, |ui| {
                    let mut auto = tr.auto_advance.is_some();
                    let mut secs = tr.auto_advance.unwrap_or(5.0);
                    ch |= ui.checkbox(&mut auto, "After").changed();
                    ch |= widgets::num(ui, &mut secs, 0.5..=600.0, 0.1, " s").changed();
                    tr.auto_advance = auto.then_some(secs);
                });
                if small(ui, Icon::Transition, "Apply To All", "Use this transition on every slide").clicked() {
                    self.snapshot();
                    for s in &mut self.pres.slides {
                        s.transition = tr;
                    }
                }
            });
            if ch {
                self.snap_c(&ctx);
                self.slide_mut().transition = tr;
            }
        });
        group(ui, "Preview", |ui| {
            if big(ui, Icon::PresentCurrent, "Preview", "Play this slide in a slide show").clicked() {
                let ctx = ui.ctx().clone();
                self.start_show(&ctx, self.cur);
            }
        });
    }

    fn rb_animations(&mut self, ui: &mut Ui) {
        let id = self.sel.first().copied();
        let anim = id.and_then(|id| self.slide().animations.iter().find(|a| a.element == id).copied());
        group(ui, "Animation", |ui| {
            let items: Vec<Option<AnimEffect>> = std::iter::once(None).chain(AnimEffect::ALL.iter().map(|a| Some(*a))).collect();
            if id.is_none() {
                ui.add_enabled_ui(false, |ui| {
                    ui.label(RichText::new("Select an object on the slide\nto give it an entrance animation.").color(pal(ui.ctx()).muted));
                });
                return;
            }
            let picked = ribbon::gallery(
                ui,
                "sl-anim",
                &items,
                6,
                vec2(62.0, 62.0),
                |a| a == anim.map(|x| x.effect),
                |a| a.map(|x| x.label()).unwrap_or("None").to_string(),
                |ui, r, a| effect_tile(ui, r, if a.is_some() { Icon::Star } else { Icon::NoEffect }, a.map(|x| x.label()).unwrap_or("None")),
            );
            if let (Some(n), Some(id)) = (picked, id) {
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
        });
        group(ui, "Timing", |ui| {
            let ctx = ui.ctx().clone();
            ui.add_enabled_ui(anim.is_some(), |ui| {
                let mut a = anim.unwrap_or(Animation { element: 0, effect: AnimEffect::Appear, with_previous: false, duration: 0.5 });
                let mut ch = false;
                stack(ui, |ui| {
                    row(ui, |ui| {
                        ui.label("Start");
                        egui::ComboBox::from_id_salt("sl-anim-start")
                            .width(110.0)
                            .selected_text(if a.with_previous { "With Previous" } else { "On Click" })
                            .show_ui(ui, |ui| {
                                ch |= ui.selectable_value(&mut a.with_previous, false, "On Click").changed();
                                ch |= ui.selectable_value(&mut a.with_previous, true, "With Previous").changed();
                            });
                    });
                    row(ui, |ui| {
                        ui.label("Duration");
                        ch |= widgets::num(ui, &mut a.duration, 0.1..=10.0, 0.05, " s").changed();
                    });
                    if let Some(id) = id {
                        let n = self.slide().animations.len();
                        if let Some(pos) = self.slide().animations.iter().position(|x| x.element == id) {
                            row(ui, |ui| {
                                ui.label(RichText::new(format!("Order {} of {n}", pos + 1)).color(pal(ui.ctx()).muted));
                                if small_enabled(ui, pos > 0, Icon::Glyph("▲"), "", "Move earlier").clicked() {
                                    self.snapshot();
                                    self.slide_mut().animations.swap(pos, pos - 1);
                                }
                                if small_enabled(ui, pos + 1 < n, Icon::Glyph("▼"), "", "Move later").clicked() {
                                    self.snapshot();
                                    self.slide_mut().animations.swap(pos, pos + 1);
                                }
                            });
                        }
                    }
                });
                if ch {
                    self.snap_c(&ctx);
                    if let Some(id) = id {
                        if let Some(x) = self.slide_mut().animations.iter_mut().find(|x| x.element == id) {
                            x.with_previous = a.with_previous;
                            x.duration = a.duration;
                        }
                    }
                }
            });
        });
    }

    fn rb_show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        group(ui, "Start Slide Show", |ui| {
            if big(ui, Icon::Present, "From Beginning", "Start from the first slide (F5)").clicked() {
                self.start_show(&ctx, 0);
            }
            if big(ui, Icon::PresentCurrent, "From Current Slide", "Start from this slide (Shift+F5)").clicked() {
                self.start_show(&ctx, self.cur);
            }
        });
        group(ui, "Monitors", |ui| {
            if big_toggle(ui, self.use_presenter, Icon::Presenter, "Presenter View", "Present with the next slide, notes and a timer (Alt+F5)").clicked() {
                self.use_presenter = !self.use_presenter;
            }
        });
        group(ui, "Set Up", |ui| {
            let hidden = self.slide().hidden;
            if big_toggle(ui, hidden, Icon::Hide, "Hide Slide", "Skip this slide in the slide show").clicked() {
                self.snapshot();
                self.slide_mut().hidden = !hidden;
            }
        });
    }

    fn rb_view(&mut self, ui: &mut Ui) {
        group(ui, "Presentation Views", |ui| {
            if big_toggle(ui, !self.sorter, Icon::Present, "Normal", "Edit one slide at a time").clicked() {
                self.sorter = false;
                self.focus_next = true;
            }
            if big_toggle(ui, self.sorter, Icon::SlideSorter, "Slide Sorter", "See every slide at once to reorder them").clicked() {
                self.finish_edit();
                self.sel.clear();
                self.sorter = true;
            }
        });
        group(ui, "Show", |ui| {
            if big_toggle(ui, self.show_notes, Icon::Notes, "Notes", "Show the speaker notes under the slide").clicked() {
                self.show_notes = !self.show_notes;
            }
        });
        group(ui, "Zoom", |ui| {
            big_menu(ui, Icon::Zoom, "Zoom", "Zoom level", |ui| {
                for z in [0.5f32, 0.75, 1.0, 1.5, 2.0] {
                    if ui.radio(self.zoom == Some(z), format!("{:.0}%", z * 100.0)).clicked() {
                        self.zoom = Some(z);
                        ui.close();
                    }
                }
            });
            if big_toggle(ui, self.zoom.is_none(), Icon::Fit, "Fit to Window", "Fit the slide to the window").clicked() {
                self.zoom = None;
            }
        });
    }

    fn rb_format(&mut self, ui: &mut Ui) {
        let has = !self.sel.is_empty();
        group(ui, "Insert Shapes", |ui| {
            big_menu(ui, Icon::Shapes, "Shapes", "Draw a shape", |ui| self.shape_menu(ui));
            if big_toggle(ui, self.tool == Tool::TextBox, Icon::TextBox, "Text Box", "Draw a text box").clicked() {
                self.tool = if self.tool == Tool::TextBox { Tool::Select } else { Tool::TextBox };
            }
        });
        group(ui, "Arrange", |ui| {
            stack(ui, |ui| {
                if small_enabled(ui, has, Icon::Arrange, "Bring Forward", "Bring forward one step").clicked() {
                    self.arrange(1);
                }
                if small_enabled(ui, has, Icon::Arrange, "Send Backward", "Send back one step").clicked() {
                    self.arrange(2);
                }
                small_menu(ui, Some(Icon::Arrange), "Order", "", |ui| {
                    if ui.button("Bring to Front").clicked() {
                        self.arrange(0);
                        ui.close();
                    }
                    if ui.button("Send to Back").clicked() {
                        self.arrange(3);
                        ui.close();
                    }
                });
            });
            stack(ui, |ui| {
                small_menu(ui, Some(Icon::AlignLeft), "Align", "", |ui| {
                    for (l, k) in [("Align Left", 0u8), ("Align Center", 1), ("Align Right", 2), ("Align Top", 3), ("Align Middle", 4), ("Align Bottom", 5)] {
                        if ui.button(l).clicked() {
                            self.align(k);
                            ui.close();
                        }
                    }
                });
                small_menu(ui, Some(Icon::Group), "Group", "", |ui| {
                    if ui.add_enabled(self.sel.len() > 1, egui::Button::new("Group").shortcut_text("Ctrl+G")).clicked() {
                        self.group();
                        ui.close();
                    }
                    if ui.add(egui::Button::new("Ungroup").shortcut_text("Ctrl+Shift+G")).clicked() {
                        self.ungroup();
                        ui.close();
                    }
                });
                small_menu(ui, Some(Icon::Rotate), "Rotate", "", |ui| {
                    if ui.button("Rotate Right 90°").clicked() {
                        self.with_selected(|e| e.rot = (e.rot + 90.0) % 360.0);
                        ui.close();
                    }
                    if ui.button("Rotate Left 90°").clicked() {
                        self.with_selected(|e| e.rot = (e.rot + 270.0) % 360.0);
                        ui.close();
                    }
                    if ui.button("Flip Horizontal").clicked() {
                        self.with_selected(|e| e.flip_h = !e.flip_h);
                        ui.close();
                    }
                    if ui.button("Flip Vertical").clicked() {
                        self.with_selected(|e| e.flip_v = !e.flip_v);
                        ui.close();
                    }
                });
            });
        });
        group(ui, "Size", |ui| {
            if let Some(id) = self.sel.first().copied() {
                if let Some(e) = find(&self.slide().elements, id).cloned() {
                    let (mut w, mut h) = (e.w, e.h);
                    let ctx = ui.ctx().clone();
                    egui::Grid::new("sl-size").num_columns(2).spacing(vec2(6.0, 4.0)).show(ui, |ui| {
                        ui.label("Height");
                        let ch_h = widgets::num(ui, &mut h, 1.0..=5000.0, 1.0, " px").changed();
                        ui.end_row();
                        ui.label("Width");
                        let ch_w = widgets::num(ui, &mut w, 1.0..=5000.0, 1.0, " px").changed();
                        ui.end_row();
                        if ch_h || ch_w {
                            self.snap_c(&ctx);
                            self.resize_el(id, e.x, e.y, w, h);
                        }
                    });
                }
            }
        });
    }
}
