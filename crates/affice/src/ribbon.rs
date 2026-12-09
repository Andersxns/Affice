//! Ribbon building blocks: labelled groups, large and small buttons with icons, dropdown buttons,
//! icon toggles and preview galleries.

use crate::icons::{self, Icon};
use crate::theme::{pal, Palette};
use eframe::egui::{self, vec2, Align, Align2, Color32, FontId, Layout, Rect, Response, Sense, Ui, Vec2};

/// Height of the row of controls inside a group (three small buttons stacked).
pub const CONTENT: f32 = 70.0;
/// Height of the whole ribbon body, group labels included.
pub const BODY: f32 = 94.0;
const SMALL_H: f32 = 22.0;

fn font() -> FontId {
    FontId::proportional(12.0)
}

/// Paints the hover or pressed background of a ribbon button.
fn button_bg(ui: &Ui, rect: Rect, resp: &Response, on: bool, p: &Palette) {
    let fill = if on || resp.is_pointer_button_down_on() {
        Some(p.pressed)
    } else if resp.hovered() {
        Some(p.hover)
    } else {
        None
    };
    if let Some(f) = fill {
        ui.painter().rect_filled(rect, 1.0, f);
    }
    if on {
        ui.painter().rect_stroke(rect, 1.0, crate::theme::stroke(1.0, p.strong_line), egui::StrokeKind::Inside);
    }
}

fn caret(ui: &Ui, center: egui::Pos2, color: Color32) {
    let s = 2.5;
    ui.painter().add(egui::Shape::convex_polygon(
        vec![center + vec2(-s, -s * 0.6), center + vec2(s, -s * 0.6), center + vec2(0.0, s * 0.7)],
        color,
        egui::Stroke::NONE,
    ));
}

/// A labelled ribbon group. Controls are laid out left to right, top aligned; a separator follows.
/// With `launcher`, a small corner button opens the group's dialog; the second value says it was clicked.
pub fn group_l<R>(ui: &mut Ui, label: &str, launcher: bool, add: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let p = pal(ui.ctx());
    let label_w = ui.fonts_mut(|f| f.layout_no_wrap(label.into(), FontId::proportional(11.0), Color32::BLACK).size().x) + if launcher { 26.0 } else { 12.0 };
    let mut clicked = false;
    let inner = ui.vertical(|ui| {
        ui.set_min_width(label_w);
        ui.spacing_mut().item_spacing = vec2(1.0, 2.0);
        let r = ui.allocate_ui_with_layout(vec2(ui.available_width(), CONTENT), Layout::left_to_right(Align::Min), |ui| {
            ui.set_min_height(CONTENT);
            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
            add(ui)
        });
        r.inner
    });
    let rect = inner.response.rect;
    let lr = Rect::from_min_max(egui::pos2(rect.left(), rect.top() + CONTENT + 2.0), egui::pos2(rect.right(), rect.top() + BODY - 8.0));
    ui.painter().text(lr.center() - vec2(if launcher { 6.0 } else { 0.0 }, 0.0), Align2::CENTER_CENTER, label, FontId::proportional(11.0), p.muted);
    if launcher {
        let b = Rect::from_center_size(egui::pos2(lr.right() - 6.0, lr.center().y), Vec2::splat(12.0));
        let resp = ui.interact(b, ui.id().with(("launcher", label)), Sense::click()).on_hover_text(format!("More {} options", label.to_lowercase()));
        if resp.hovered() {
            ui.painter().rect_filled(b, 1.0, p.hover);
        }
        let st = crate::theme::stroke(1.0, p.muted);
        let (a, c) = (b.shrink(3.0).min, b.shrink(3.0).max);
        ui.painter().line_segment([egui::pos2(a.x, a.y), egui::pos2(a.x, c.y)], st);
        ui.painter().line_segment([egui::pos2(a.x, a.y), egui::pos2(c.x, a.y)], st);
        ui.painter().line_segment([egui::pos2(a.x + 2.0, a.y + 2.0), egui::pos2(c.x, c.y)], st);
        ui.painter().line_segment([egui::pos2(c.x - 3.0, c.y), egui::pos2(c.x, c.y)], st);
        ui.painter().line_segment([egui::pos2(c.x, c.y - 3.0), egui::pos2(c.x, c.y)], st);
        clicked = resp.clicked();
    }
    // separator
    let (sr, _) = ui.allocate_exact_size(vec2(9.0, BODY - 10.0), Sense::hover());
    ui.painter().vline(sr.center().x, sr.y_range().shrink(4.0), crate::theme::stroke(1.0, p.hairline));
    (inner.inner, clicked)
}

pub fn group<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    group_l(ui, label, false, add).0
}

/// A column of up to three small controls.
pub fn stack<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        add(ui)
    })
    .inner
}

/// A row inside a stack.
pub fn row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(1.0, 0.0);
        ui.set_height(SMALL_H);
        add(ui)
    })
    .inner
}

fn big_raw(ui: &mut Ui, icon: Icon, label: &str, enabled: bool, on: bool, dropdown: bool) -> Response {
    let p = pal(ui.ctx());
    let wrap = ui.fonts_mut(|f| {
        let one = f.layout_no_wrap(label.into(), font(), p.text);
        if one.size().x <= 64.0 || !label.contains(' ') {
            vec![label.to_string()]
        } else {
            // split at the space nearest the middle
            let mid = label.len() / 2;
            let at = label.match_indices(' ').map(|(i, _)| i).min_by_key(|i| (*i as i64 - mid as i64).abs()).unwrap_or(0);
            vec![label[..at].to_string(), label[at + 1..].to_string()]
        }
    });
    let widest = wrap.iter().map(|l| ui.fonts_mut(|f| f.layout_no_wrap(l.clone(), font(), p.text).size().x)).fold(0.0, f32::max);
    let w = (widest + 12.0).max(42.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, CONTENT), sense);
    button_bg(ui, rect, &resp, on, &p);
    let ir = Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + 20.0), Vec2::splat(32.0));
    icons::paint(ui.painter(), ir, icon, &p, enabled);
    let tc = if enabled { p.text } else { p.muted.gamma_multiply(0.7) };
    let mut y = rect.top() + 44.0;
    for (i, l) in wrap.iter().enumerate() {
        let r = ui.painter().text(egui::pos2(rect.center().x, y), Align2::CENTER_TOP, l, font(), tc);
        if dropdown && i == wrap.len() - 1 && wrap.len() == 2 {
            caret(ui, egui::pos2(r.right() + 6.0, r.center().y), tc);
        }
        y += 13.0;
    }
    if dropdown && wrap.len() == 1 {
        caret(ui, egui::pos2(rect.center().x, y + 5.0), tc);
    }
    resp
}

/// A large button: a 32-pixel icon above its label.
pub fn big(ui: &mut Ui, icon: Icon, label: &str, tip: &str) -> Response {
    big_raw(ui, icon, label, true, false, false).on_hover_text(tip)
}

pub fn big_toggle(ui: &mut Ui, on: bool, icon: Icon, label: &str, tip: &str) -> Response {
    big_raw(ui, icon, label, true, on, false).on_hover_text(tip)
}

/// A split button: the icon half runs the command, the label half opens a menu of variants.
pub fn big_split(ui: &mut Ui, icon: Icon, label: &str, tip: &str, add: impl FnOnce(&mut Ui)) -> bool {
    let p = pal(ui.ctx());
    let tw = ui.fonts_mut(|f| f.layout_no_wrap(label.into(), font(), p.text).size().x);
    let w = (tw + 12.0).max(42.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, CONTENT), Sense::hover());
    let top = Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.top() + 40.0));
    let bottom = Rect::from_min_max(egui::pos2(rect.left(), top.bottom()), rect.max);
    let rt = ui.interact(top, ui.id().with((label, "split-top")), Sense::click()).on_hover_text(tip);
    let rb = ui.interact(bottom, ui.id().with((label, "split-bottom")), Sense::click()).on_hover_text(format!("{label} options"));
    if rt.hovered() || rb.hovered() {
        ui.painter().rect_stroke(rect, 1.0, crate::theme::stroke(1.0, p.hairline), egui::StrokeKind::Inside);
    }
    button_bg(ui, top, &rt, false, &p);
    button_bg(ui, bottom, &rb, false, &p);
    icons::paint(ui.painter(), Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + 20.0), Vec2::splat(32.0)), icon, &p, true);
    ui.painter().text(egui::pos2(rect.center().x, rect.top() + 44.0), Align2::CENTER_TOP, label, font(), p.text);
    caret(ui, egui::pos2(rect.center().x, rect.top() + 62.0), p.text);
    egui::Popup::menu(&rb).show(|ui| {
        ui.set_min_width(160.0);
        add(ui)
    });
    rt.clicked()
}

/// A large button that opens a menu.
pub fn big_menu(ui: &mut Ui, icon: Icon, label: &str, tip: &str, add: impl FnOnce(&mut Ui)) {
    let resp = big_raw(ui, icon, label, true, false, true).on_hover_text(tip);
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(160.0);
        add(ui)
    });
}

fn small_raw(ui: &mut Ui, icon: Option<Icon>, label: &str, enabled: bool, on: bool, dropdown: bool) -> Response {
    let p = pal(ui.ctx());
    let tw = if label.is_empty() { 0.0 } else { ui.fonts_mut(|f| f.layout_no_wrap(label.into(), font(), p.text).size().x) + 4.0 };
    let w = 4.0 + if icon.is_some() { 18.0 } else { 0.0 } + tw + if dropdown { 10.0 } else { 0.0 } + 2.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(w.max(SMALL_H + 2.0), SMALL_H), sense);
    button_bg(ui, rect, &resp, on, &p);
    let mut x = rect.left() + 4.0;
    if icon.is_none() && label.is_empty() {
        x = rect.center().x - 8.0;
    }
    if let Some(i) = icon {
        icons::paint(ui.painter(), Rect::from_min_size(egui::pos2(x, rect.center().y - 8.0), Vec2::splat(16.0)), i, &p, enabled);
        x += 18.0;
    }
    let tc = if enabled { p.text } else { p.muted.gamma_multiply(0.7) };
    if !label.is_empty() {
        let r = ui.painter().text(egui::pos2(x + 2.0, rect.center().y), Align2::LEFT_CENTER, label, font(), tc);
        x = r.right() + 2.0;
    }
    if dropdown {
        caret(ui, egui::pos2(x + 4.0, rect.center().y), tc);
    }
    resp
}

/// A small button: a 16-pixel icon and an optional label.
pub fn small(ui: &mut Ui, icon: Icon, label: &str, tip: &str) -> Response {
    let r = small_raw(ui, Some(icon), label, true, false, false);
    if tip.is_empty() {
        r
    } else {
        r.on_hover_text(tip)
    }
}

pub fn small_enabled(ui: &mut Ui, enabled: bool, icon: Icon, label: &str, tip: &str) -> Response {
    let r = small_raw(ui, Some(icon), label, enabled, false, false);
    if tip.is_empty() || !enabled {
        r
    } else {
        r.on_hover_text(tip)
    }
}

/// A small icon button that stays pressed while `on`.
pub fn toggle(ui: &mut Ui, on: bool, icon: Icon, tip: &str) -> Response {
    small_raw(ui, Some(icon), "", true, on, false).on_hover_text(tip)
}

/// A small button with a label that stays pressed while `on`.
pub fn small_toggle(ui: &mut Ui, on: bool, icon: Icon, label: &str, tip: &str) -> Response {
    small_raw(ui, Some(icon), label, true, on, false).on_hover_text(tip)
}

/// Format Painter: click to copy formatting once, double-click to keep painting until Esc.
pub fn format_painter(ui: &mut Ui, on: bool) -> Option<bool> {
    let r = small_toggle(
        ui,
        on,
        Icon::FormatPainter,
        "Format Painter",
        "Copy formatting from one place and apply it to another. Double-click to apply it to several places; Esc stops.",
    );
    if r.double_clicked() {
        Some(true)
    } else if r.clicked() {
        Some(false)
    } else {
        None
    }
}

/// A small toggle showing styled text (B, I, U, …) instead of an icon.
pub fn text_toggle(ui: &mut Ui, on: bool, text: egui::RichText, tip: &str) -> Response {
    let p = pal(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(SMALL_H + 2.0, SMALL_H), Sense::click());
    button_bg(ui, rect, &resp, on, &p);
    let galley =
        egui::WidgetText::from(text.size(13.0).color(p.text)).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, p.text);
    resp.on_hover_text(tip)
}

/// A small button that opens a menu.
pub fn small_menu(ui: &mut Ui, icon: Option<Icon>, label: &str, tip: &str, add: impl FnOnce(&mut Ui)) {
    let resp = small_raw(ui, icon, label, true, false, true);
    let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(150.0);
        add(ui)
    });
}

/// A row of preview tiles; `paint` draws each item, the selected one is outlined.
/// Items past `shown` are reached through the "More" button below the arrows.
pub fn gallery<T: Copy>(
    ui: &mut Ui,
    id: &str,
    items: &[T],
    shown: usize,
    tile: Vec2,
    selected: impl Fn(T) -> bool,
    label: impl Fn(T) -> String,
    paint: impl Fn(&Ui, Rect, T),
) -> Option<T> {
    let p = pal(ui.ctx());
    let mut out = None;
    let first = ui.data(|d| d.get_temp::<usize>(egui::Id::new(("gallery", id)))).unwrap_or(0).min(items.len().saturating_sub(shown));
    let frame_w = tile.x * shown.min(items.len()) as f32 + 4.0 + 16.0;
    let (frame, _) = ui.allocate_exact_size(vec2(frame_w, CONTENT), Sense::hover());
    ui.painter().rect_filled(frame, 1.0, p.panel);
    ui.painter().rect_stroke(frame, 1.0, crate::theme::stroke(1.0, p.hairline), egui::StrokeKind::Inside);
    let top = frame.top() + (CONTENT - tile.y) / 2.0;
    for (k, &it) in items.iter().enumerate().skip(first).take(shown) {
        let r = Rect::from_min_size(egui::pos2(frame.left() + 2.0 + (k - first) as f32 * tile.x, top), tile);
        let resp = ui.interact(r, ui.id().with(("gal", id, k)), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 1.0, p.hover);
        }
        paint(ui, r.shrink(3.0), it);
        if selected(it) {
            ui.painter().rect_stroke(r.shrink(1.0), 1.0, crate::theme::stroke(1.5, p.accent), egui::StrokeKind::Inside);
        }
        if resp.on_hover_text(label(it)).clicked() {
            out = Some(it);
        }
    }
    // scroll and "more" buttons on the right
    let col = Rect::from_min_max(egui::pos2(frame.right() - 16.0, frame.top()), frame.max);
    ui.painter().vline(col.left(), col.y_range(), crate::theme::stroke(1.0, p.hairline));
    let h = col.height() / 3.0;
    for (i, dir) in [-1i32, 1, 0].into_iter().enumerate() {
        let r = Rect::from_min_size(egui::pos2(col.left(), col.top() + i as f32 * h), vec2(16.0, h));
        let resp = ui.interact(r, ui.id().with(("galbtn", id, i)), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r.shrink(1.0), 0.0, p.hover);
        }
        let c = r.center();
        let col_c = p.text;
        match dir {
            -1 => {
                ui.painter().add(egui::Shape::convex_polygon(vec![c + vec2(-3.0, 1.5), c + vec2(3.0, 1.5), c + vec2(0.0, -2.0)], col_c, egui::Stroke::NONE));
                if resp.clicked() {
                    ui.data_mut(|d| d.insert_temp(egui::Id::new(("gallery", id)), first.saturating_sub(shown)));
                }
            }
            1 => {
                caret(ui, c, col_c);
                if resp.clicked() {
                    ui.data_mut(|d| d.insert_temp(egui::Id::new(("gallery", id)), (first + shown).min(items.len().saturating_sub(shown))));
                }
            }
            _ => {
                ui.painter().hline(c.x - 3.0..=c.x + 3.0, c.y - 3.0, crate::theme::stroke(1.0, col_c));
                caret(ui, c + vec2(0.0, 1.0), col_c);
                let resp = resp.on_hover_text("More");
                egui::Popup::menu(&resp).show(|ui| {
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        egui::Grid::new(("galmore", id)).spacing(vec2(2.0, 2.0)).show(ui, |ui| {
                            for (k, &it) in items.iter().enumerate() {
                                let (r, resp) = ui.allocate_exact_size(tile, Sense::click());
                                if resp.hovered() {
                                    ui.painter().rect_filled(r, 1.0, p.hover);
                                }
                                paint(ui, r.shrink(3.0), it);
                                if selected(it) {
                                    ui.painter().rect_stroke(r.shrink(1.0), 1.0, crate::theme::stroke(1.5, p.accent), egui::StrokeKind::Inside);
                                }
                                if resp.on_hover_text(label(it)).clicked() {
                                    out = Some(it);
                                    ui.close();
                                }
                                if k % 4 == 3 {
                                    ui.end_row();
                                }
                            }
                        });
                    });
                });
            }
        }
    }
    out
}

/// A font or size combo sized for the ribbon.
pub fn combo(ui: &mut Ui, id: &str, width: f32, text: &str, add: impl FnOnce(&mut Ui)) {
    egui::ComboBox::from_id_salt(id).width(width).height(320.0).selected_text(text).show_ui(ui, add);
}

/// A zoom slider for the status bar (10% to 400%, 100% in the middle). Returns the new zoom.
pub fn zoom_slider(ui: &mut Ui, zoom: f32, label: &str) -> Option<f32> {
    let p = pal(ui.ctx());
    let mut out = None;
    let to_t = |z: f32| if z <= 1.0 { (z - 0.1) / 0.9 * 0.5 } else { 0.5 + (z - 1.0) / 3.0 * 0.5 };
    let from_t = |t: f32| if t <= 0.5 { 0.1 + t / 0.5 * 0.9 } else { 1.0 + (t - 0.5) / 0.5 * 3.0 };
    let pm = |ui: &mut Ui, s: &str| {
        let (r, resp) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 1.0, p.hover);
        }
        ui.painter().text(r.center(), Align2::CENTER_CENTER, s, FontId::proportional(14.0), p.text);
        resp.clicked()
    };
    // laid out right to left
    let lr = ui.add(egui::Label::new(egui::RichText::new(label).size(11.5)).sense(Sense::click())).on_hover_text("Zoom level");
    if lr.clicked() {
        out = Some(1.0);
    }
    if pm(ui, "+") {
        out = Some(((zoom * 10.0).round() / 10.0 + 0.1).min(4.0));
    }
    let (r, resp) = ui.allocate_exact_size(vec2(100.0, 18.0), Sense::click_and_drag());
    ui.painter().hline(r.x_range(), r.center().y, crate::theme::stroke(1.0, p.strong_line));
    ui.painter().vline(r.center().x, r.center().y - 4.0..=r.center().y + 4.0, crate::theme::stroke(1.0, p.strong_line));
    let tx = r.left() + to_t(zoom.clamp(0.1, 4.0)) * r.width();
    ui.painter().rect_filled(Rect::from_center_size(egui::pos2(tx, r.center().y), vec2(4.0, 12.0)), 1.0, p.text);
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - r.left()) / r.width()).clamp(0.0, 1.0);
            let mut z = from_t(t);
            if (z - 1.0).abs() < 0.04 {
                z = 1.0;
            }
            out = Some((z * 100.0).round() / 100.0);
        }
    }
    if pm(ui, "−") {
        out = Some(((zoom * 10.0).round() / 10.0 - 0.1).max(0.1));
    }
    out
}
