//! Slide Sorter view: every slide as a thumbnail in a grid, to reorder, hide, copy or delete.

use super::render::{self, Fx, Mode, Rc};
use super::SlidesTab;
use crate::images::ImageCache;
use crate::theme::{pal, stroke};
use affice_slides::model::Layout;
use eframe::egui::{self, pos2, vec2, Align2, FontId, Key, Rect, Sense, Ui};

impl SlidesTab {
    pub fn sorter_ui(&mut self, ui: &mut Ui, images: &mut ImageCache) {
        let ctx = ui.ctx().clone();
        let p = pal(&ctx);
        let avail = ui.available_rect_before_wrap();
        ui.painter().rect_filled(avail, 0.0, p.desk);
        let zoom = self.zoom.unwrap_or(1.0).clamp(0.5, 2.0);
        let w = 220.0 * zoom;
        let h = w * self.pres.height / self.pres.width;
        let gap = vec2(34.0, 40.0);
        let cols = (((avail.width() - 40.0 + gap.x) / (w + gap.x)).floor() as usize).max(1);
        let n = self.pres.slides.len();
        let drag_id = egui::Id::new("sorter-drag");
        let mut action: Option<(usize, u8)> = None;
        let mut cells = vec![];
        egui::ScrollArea::vertical().id_salt("sorter").auto_shrink([false, false]).show(ui, |ui| {
            let rows = n.div_ceil(cols);
            let total = vec2(avail.width(), 30.0 + rows as f32 * (h + gap.y) + 20.0);
            let (area, bg) = ui.allocate_exact_size(total, Sense::click());
            if bg.clicked() {
                bg.request_focus();
            }
            let left = area.left() + ((area.width() - (cols as f32 * (w + gap.x) - gap.x)) / 2.0).max(20.0);
            for i in 0..n {
                let (r, c) = (i / cols, i % cols);
                let thumb = Rect::from_min_size(pos2(left + c as f32 * (w + gap.x), area.top() + 30.0 + r as f32 * (h + gap.y)), vec2(w, h));
                cells.push(thumb);
                let resp = ui.interact(thumb.expand(6.0), egui::Id::new(("sorter-slide", i)), Sense::click_and_drag());
                let hidden = self.pres.slides[i].hidden;
                if ui.is_rect_visible(thumb) {
                    ui.painter().rect_filled(thumb.translate(vec2(0.0, 2.0)).expand(1.0), 0.0, egui::Color32::from_black_alpha(30));
                    let mut painter = ui.painter().with_clip_rect(thumb);
                    if hidden {
                        painter.multiply_opacity(0.45);
                    }
                    let mut rc = Rc { pres: &self.pres, images, ctx: &ctx, mode: Mode::Thumb };
                    render::paint_slide(&painter, &mut rc, &self.pres.slides[i], i + 1, thumb, &|_| Some(Fx::default()));
                }
                let active = i == self.cur;
                if active {
                    ui.painter().rect_stroke(thumb.expand(3.0), 2.0, stroke(3.0, p.accent), egui::StrokeKind::Outside);
                } else if resp.hovered() {
                    ui.painter().rect_stroke(thumb.expand(3.0), 2.0, stroke(2.0, p.strong_line), egui::StrokeKind::Outside);
                } else {
                    ui.painter().rect_stroke(thumb, 0.0, stroke(1.0, p.hairline), egui::StrokeKind::Outside);
                }
                let label = if hidden { format!("{}  (hidden)", i + 1) } else { format!("{}", i + 1) };
                ui.painter().text(
                    thumb.left_bottom() + vec2(0.0, 8.0),
                    Align2::LEFT_TOP,
                    label,
                    FontId::proportional(12.0),
                    if active { p.text } else { p.muted },
                );
                if self.pres.slides[i].transition.kind != affice_slides::model::TransitionKind::None {
                    ui.painter().text(thumb.right_bottom() + vec2(0.0, 8.0), Align2::RIGHT_TOP, "★", FontId::proportional(12.0), p.muted);
                }
                if resp.double_clicked() {
                    action = Some((i, 9));
                } else if resp.clicked() {
                    action = Some((i, 0));
                    resp.request_focus();
                }
                if resp.drag_started() {
                    ctx.data_mut(|d| d.insert_temp(drag_id, i));
                }
                resp.context_menu(|ui| {
                    for (l, k) in [("New Slide", 1u8), ("Duplicate Slide", 2), ("Delete Slide", 3), (if hidden { "Show Slide" } else { "Hide Slide" }, 4)] {
                        if ui.button(l).clicked() {
                            action = Some((i, k));
                            ui.close();
                        }
                    }
                });
            }
            // drag to reorder: a bar marks where the slide will land
            if let Some(from) = ctx.data(|d| d.get_temp::<usize>(drag_id)) {
                let target = ctx.pointer_interact_pos().map(|pos| {
                    cells
                        .iter()
                        .enumerate()
                        .min_by(|a, b| a.1.center().distance(pos).total_cmp(&b.1.center().distance(pos)))
                        .map(|(i, r)| if pos.x > r.center().x { i + 1 } else { i })
                        .unwrap_or(n)
                });
                if let Some(t) = target {
                    let x_rect = if t < n { cells[t] } else { cells[n - 1].translate(vec2(w + gap.x, 0.0)) };
                    let x = x_rect.left() - gap.x / 2.0;
                    ui.painter().vline(x, x_rect.y_range().expand(4.0), stroke(3.0, p.accent));
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                if !ui.input(|i| i.pointer.primary_down()) {
                    ctx.data_mut(|d| d.remove::<usize>(drag_id));
                    if let Some(t) = target {
                        let to = if t > from { t - 1 } else { t };
                        if to != from {
                            self.snapshot();
                            let s = self.pres.slides.remove(from);
                            self.pres.slides.insert(to.min(self.pres.slides.len()), s);
                            self.cur = to.min(self.pres.slides.len() - 1);
                        }
                    }
                }
            }
        });
        // keyboard
        if self.edit.is_none() && !ctx.wants_keyboard_input() {
            let (l, r, u, d, del, enter) = ctx.input(|i| {
                (
                    i.key_pressed(Key::ArrowLeft),
                    i.key_pressed(Key::ArrowRight),
                    i.key_pressed(Key::ArrowUp),
                    i.key_pressed(Key::ArrowDown),
                    i.key_pressed(Key::Delete),
                    i.key_pressed(Key::Enter),
                )
            });
            let cur = self.cur as i64;
            let mv = if l {
                -1
            } else if r {
                1
            } else if u {
                -(cols as i64)
            } else if d {
                cols as i64
            } else {
                0
            };
            if mv != 0 {
                self.cur = (cur + mv).clamp(0, n as i64 - 1) as usize;
            }
            if del && n > 1 {
                action = Some((self.cur, 3));
            }
            if enter {
                action = Some((self.cur, 9));
            }
        }
        if let Some((i, k)) = action {
            self.cur = i;
            self.sel.clear();
            match k {
                1 => self.add_slide(Layout::TitleAndContent),
                2 => self.duplicate_slide(),
                3 => self.delete_slide(),
                4 => {
                    self.snapshot();
                    let h = self.slide().hidden;
                    self.slide_mut().hidden = !h;
                }
                9 => {
                    self.sorter = false;
                    self.focus_next = true;
                }
                _ => {}
            }
        }
    }
}
