//! Proofing: spelling marks under misspelled words, the right-click menu with suggestions, and the
//! Spelling pane (Review ▸ Spelling).

use super::layout;
use super::{DocTab, Pos};
use crate::spell;
use crate::theme::pal;
use eframe::egui::{self, pos2, Color32, Rect, RichText, Stroke};

/// Misspellings found in the document, for one generation of it.
#[derive(Default)]
pub struct SpellState {
    pub on: bool,
    pub pane: bool,
    generation: Option<u64>,
    /// Paragraph, first char, end char.
    pub bad: Vec<(usize, usize, usize)>,
    /// The word right-clicked: paragraph, range, word and suggestions.
    menu: Option<(usize, usize, usize, String, Vec<String>)>,
    /// The error shown in the pane, with its suggestions.
    current: Option<(usize, usize, usize, String, Vec<String>)>,
    choice: usize,
}

impl SpellState {
    pub fn new() -> SpellState {
        SpellState { on: true, ..Default::default() }
    }
}

impl DocTab {
    fn para_text(&self, i: usize) -> String {
        self.refs.get(i).and_then(|r| layout::para(&self.doc, *r)).map(|p| p.text()).unwrap_or_default()
    }

    /// Re-checks the document when it changed since the last check.
    pub fn update_spelling(&mut self) {
        if !(self.spell.on || self.spell.pane) || !spell::ready() || self.spell.generation == Some(self.generation) {
            return;
        }
        let mut bad = Vec::new();
        for i in 0..self.refs.len() {
            let t = self.para_text(i);
            for (a, b, w) in spell::words(&t) {
                if spell::is_wrong(&w) {
                    bad.push((i, a, b));
                }
            }
        }
        self.spell.bad = bad;
        self.spell.generation = Some(self.generation);
    }

    /// Forces a fresh check (after a word is added or ignored).
    fn recheck(&mut self) {
        self.spell.generation = None;
        self.update_spelling();
    }

    /// Wavy red lines under misspelled words that are on screen.
    pub fn paint_spelling(&self, painter: &egui::Painter, origin: egui::Vec2, visible: Rect) {
        if !self.spell.on {
            return;
        }
        let Some((_, _, l)) = &self.cache else { return };
        for &(p, a, b) in &self.spell.bad {
            // the word being typed is not marked until it is finished
            if !self.has_sel() && self.caret.p == p && self.caret.ch == b {
                continue;
            }
            for r in l.range_rects(p, a, b) {
                let r = r.translate(origin);
                if r.intersects(visible) {
                    squiggle(painter, r);
                }
            }
        }
    }

    fn bad_at(&self, pos: Pos) -> Option<(usize, usize, usize)> {
        self.spell.bad.iter().copied().find(|&(p, a, b)| p == pos.p && pos.ch >= a && pos.ch <= b)
    }

    fn replace_range(&mut self, p: usize, a: usize, b: usize, with: &str) {
        self.anchor = Pos { p, ch: a };
        self.caret = Pos { p, ch: b };
        self.type_text(with);
    }

    /// The right-click menu of the page: spelling suggestions when over a marked word, then the clipboard.
    pub fn canvas_menu(&mut self, resp: &egui::Response, origin: egui::Vec2) {
        if resp.secondary_clicked() {
            self.spell.menu = None;
            if let Some(pos) = resp.interact_pointer_pos() {
                let (p, ch) = self.lay().hit(pos - origin);
                let at = Pos { p, ch };
                let inside = self.has_sel() && {
                    let (s, e) = self.sel();
                    (s.p, s.ch) <= (p, ch) && (p, ch) <= (e.p, e.ch)
                };
                if !inside {
                    self.caret = at;
                    self.anchor = at;
                }
                if let Some((p, a, b)) = self.bad_at(at).filter(|_| self.spell.on) {
                    let word: String = self.para_text(p).chars().skip(a).take(b - a).collect();
                    let sugg = spell::suggest(&word, 6);
                    self.spell.menu = Some((p, a, b, word, sugg));
                }
            }
        }
        resp.context_menu(|ui| {
            ui.set_min_width(180.0);
            if let Some((p, a, b, word, sugg)) = self.spell.menu.clone() {
                if sugg.is_empty() {
                    ui.label(RichText::new("(No suggestions)").color(pal(ui.ctx()).muted));
                }
                for s in &sugg {
                    if ui.button(RichText::new(s).strong()).clicked() {
                        self.replace_range(p, a, b, s);
                        self.spell.menu = None;
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Ignore All").clicked() {
                    spell::ignore(&word);
                    self.recheck();
                    ui.close();
                }
                if ui.button("Add to Dictionary").clicked() {
                    spell::add(&word);
                    self.recheck();
                    ui.close();
                }
                ui.separator();
            }
            let has = self.has_sel();
            if ui.add_enabled(has, egui::Button::new("Cut")).clicked() {
                if let Some(t) = self.cut() {
                    ui.ctx().copy_text(t);
                }
                ui.close();
            }
            if ui.add_enabled(has, egui::Button::new("Copy")).clicked() {
                if let Some(t) = self.copy() {
                    ui.ctx().copy_text(t);
                }
                ui.close();
            }
            if ui.button("Paste").clicked() {
                self.refocus(ui.ctx());
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                ui.close();
            }
            ui.separator();
            if ui.button("Link…").clicked() {
                self.open_link_dialog();
                ui.close();
            }
            if ui.button("Select All").clicked() {
                self.select_all();
                ui.close();
            }
        });
    }

    /// The first misspelling at or after the caret, wrapping to the start.
    fn next_error(&self) -> Option<(usize, usize, usize)> {
        let c = (self.caret.p, self.caret.ch);
        self.spell.bad.iter().copied().find(|&(p, _, b)| (p, b) > c).or_else(|| self.spell.bad.first().copied())
    }

    fn show_error(&mut self, e: Option<(usize, usize, usize)>) {
        self.spell.current = e.map(|(p, a, b)| {
            let word: String = self.para_text(p).chars().skip(a).take(b - a).collect();
            let sugg = spell::suggest(&word, 8);
            (p, a, b, word, sugg)
        });
        self.spell.choice = 0;
        if let Some((p, a, b, ..)) = &self.spell.current {
            self.anchor = Pos { p: *p, ch: *a };
            self.caret = Pos { p: *p, ch: *b };
            self.scroll_to_caret = true;
        }
    }

    /// Review ▸ Spelling: walks through the misspellings one at a time.
    pub fn open_spelling(&mut self) {
        self.spell.pane = true;
        self.recheck();
        let e = self.next_error();
        self.show_error(e);
    }

    pub fn spelling_pane(&mut self, ctx: &egui::Context) {
        if !self.spell.pane {
            return;
        }
        let p = pal(ctx);
        egui::SidePanel::right("doc-spelling")
            .resizable(false)
            .exact_width(260.0)
            .frame(egui::Frame::new().fill(p.panel).inner_margin(12).stroke(crate::theme::stroke(1.0, p.hairline)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Spelling").size(18.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new("✕").frame_when_inactive(false)).on_hover_text("Close").clicked() {
                            self.spell.pane = false;
                            self.spell.current = None;
                            self.refocus(ui.ctx());
                        }
                    });
                });
                ui.add_space(8.0);
                if !spell::ready() {
                    ui.label(RichText::new("Loading the dictionary…").color(p.muted));
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                    return;
                }
                // the document may have changed under the pane
                if let Some((cp, ca, cb, w, _)) = &self.spell.current {
                    let now: String = self.para_text(*cp).chars().skip(*ca).take(cb - ca).collect();
                    if &now != w || !self.spell.bad.contains(&(*cp, *ca, *cb)) {
                        self.spell.current = None;
                    }
                }
                let Some((cp, ca, cb, word, sugg)) = self.spell.current.clone() else {
                    if self.spell.bad.is_empty() {
                        ui.label("The spelling check is complete. No misspellings were found.");
                    } else {
                        ui.label(format!("{} possible misspellings.", self.spell.bad.len()));
                        if ui.button("Go to the next one").clicked() {
                            let e = self.next_error();
                            self.show_error(e);
                        }
                    }
                    ui.add_space(12.0);
                    ui.checkbox(&mut self.spell.on, "Check spelling as you type");
                    return;
                };
                ui.label(RichText::new("Not in dictionary").color(p.muted));
                ui.label(RichText::new(&word).size(16.0).color(Color32::from_rgb(0xc4, 0x2b, 0x1c)));
                // the sentence around it
                let text = self.para_text(cp);
                let chars: Vec<char> = text.chars().collect();
                let from = ca.saturating_sub(40);
                let to = (cb + 40).min(chars.len());
                let before: String = chars[from..ca].iter().collect();
                let after: String = chars[cb..to].iter().collect();
                let mut job = egui::text::LayoutJob::default();
                let f = egui::TextFormat { color: p.text, font_id: egui::FontId::proportional(13.0), ..Default::default() };
                job.append(&format!("{}{before}", if from > 0 { "…" } else { "" }), 0.0, f.clone());
                job.append(&word, 0.0, egui::TextFormat { underline: Stroke::new(1.5_f32, Color32::from_rgb(0xc4, 0x2b, 0x1c)), ..f.clone() });
                job.append(&format!("{after}{}", if to < chars.len() { "…" } else { "" }), 0.0, f);
                ui.add_space(4.0);
                egui::Frame::new().fill(p.window).inner_margin(8).stroke(crate::theme::stroke(1.0, p.hairline)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(job);
                });
                ui.add_space(10.0);
                ui.label(RichText::new("Suggestions").color(p.muted));
                if sugg.is_empty() {
                    ui.label(RichText::new("(No suggestions)").color(p.muted));
                }
                let mut change_to: Option<String> = None;
                for (i, s) in sugg.iter().enumerate() {
                    let r = ui.selectable_label(self.spell.choice == i, s);
                    if r.clicked() {
                        self.spell.choice = i;
                    }
                    if r.double_clicked() {
                        change_to = Some(s.clone());
                    }
                }
                ui.add_space(10.0);
                let chosen = sugg.get(self.spell.choice).cloned();
                let mut next = false;
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(chosen.is_some(), egui::Button::new("Change")).clicked() {
                        change_to = chosen.clone();
                    }
                    if ui.add_enabled(chosen.is_some(), egui::Button::new("Change All")).clicked() {
                        let to = chosen.clone().unwrap_or_default();
                        let mut hits: Vec<(usize, usize, usize)> = self
                            .spell
                            .bad
                            .iter()
                            .copied()
                            .filter(|&(p, a, b)| self.para_text(p).chars().skip(a).take(b - a).collect::<String>() == word)
                            .collect();
                        // back to front so earlier offsets stay valid
                        hits.sort();
                        for (p, a, b) in hits.into_iter().rev() {
                            self.replace_range(p, a, b, &to);
                        }
                        self.recheck();
                        next = true;
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Ignore Once").clicked() {
                        self.caret = Pos { p: cp, ch: cb };
                        self.anchor = self.caret;
                        let c = (cp, cb);
                        let e = self.spell.bad.iter().copied().find(|&(p, _, b)| (p, b) > c);
                        self.show_error(e);
                    }
                    if ui.button("Ignore All").clicked() {
                        spell::ignore(&word);
                        self.recheck();
                        next = true;
                    }
                    if ui.button("Add to Dictionary").clicked() {
                        spell::add(&word);
                        self.recheck();
                        next = true;
                    }
                });
                if let Some(s) = change_to {
                    self.replace_range(cp, ca, cb, &s);
                    self.recheck();
                    next = true;
                }
                if next {
                    let e = self.next_error();
                    self.show_error(e);
                }
                ui.add_space(14.0);
                ui.checkbox(&mut self.spell.on, "Check spelling as you type");
            });
    }
}

/// A wavy underline along the bottom of `r`.
fn squiggle(painter: &egui::Painter, r: Rect) {
    let y = r.bottom() - 1.0;
    let step = 2.0;
    let mut pts = Vec::new();
    let mut x = r.left();
    let mut up = false;
    while x <= r.right() {
        pts.push(pos2(x, if up { y - 1.5 } else { y + 0.5 }));
        x += step;
        up = !up;
    }
    if pts.len() > 1 {
        painter.add(egui::Shape::line(pts, Stroke::new(1.0_f32, Color32::from_rgb(0xd1, 0x34, 0x38))));
    }
}
