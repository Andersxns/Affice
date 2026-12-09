//! Presentation editor: state and editing operations. Drawing is in `render`, the UI in `view`.

mod presenter;
pub mod render;
mod ribbon;
mod sorter;
pub mod view;

use affice_slides::model::*;
use eframe::egui::Pos2;
use std::path::PathBuf;

/// What a text edit is working on: a shape's text or one table cell.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
    El(u64),
    Cell(u64, usize, usize),
}

impl Target {
    pub fn id(self) -> u64 {
        match self {
            Target::El(i) | Target::Cell(i, ..) => i,
        }
    }
}

pub struct TextEditing {
    pub target: Target,
    pub text: String,
    pub focus: bool,
    /// Formatting for the next typed text (after a format command with no selection).
    pub pending: Option<TextRun>,
    pub snapshotted: bool,
    /// Last known selection, in characters.
    pub range: (usize, usize),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Select,
    Shape(Geom),
    TextBox,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Drag {
    None,
    Move { start: Pos2, orig: Vec<(u64, f32, f32)>, moved: bool },
    Resize { id: u64, handle: u8, orig: (f32, f32, f32, f32), start: Pos2 },
    Rotate { id: u64 },
    Band { start: Pos2 },
    Draw { start: Pos2 },
}

pub enum Dialog {
    None,
    Table { rows: u32, cols: u32 },
}

pub struct Show {
    pub slide: usize,
    pub step: usize,
    /// Time the current slide appeared (for transitions and auto-advance).
    pub since: f64,
    /// Time the current animation step started.
    pub step_since: f64,
    pub prev: Option<usize>,
    pub black: bool,
    pub last_move: f64,
    /// Presenter View: current and next slide, notes and a timer, on this screen.
    pub presenter: bool,
    /// When the timer started, and when it was paused.
    pub started: f64,
    pub paused: Option<f64>,
}

pub struct SlidesTab {
    pub pres: Presentation,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub cur: usize,
    pub sel: Vec<u64>,
    pub undo: Vec<Presentation>,
    pub redo: Vec<Presentation>,
    pub edit: Option<TextEditing>,
    pub tool: Tool,
    pub drag: Drag,
    pub clip: Vec<Element>,
    /// None fits the slide to the window.
    pub zoom: Option<f32>,
    /// The zoom that fits the slide in the window, from the last frame.
    pub fit_zoom: f32,
    pub show: Option<Show>,
    pub dialog: Dialog,
    pub guides: Vec<(bool, f32)>,
    pub focus_next: bool,
    pub show_notes: bool,
    pub message: String,
    /// Format Painter: fill, outline and text format picked up from a shape, and whether it stays on.
    pub brush: Option<(SlideBrush, bool)>,
    /// Slide Show > Use Presenter View.
    pub use_presenter: bool,
    /// View > Slide Sorter.
    pub sorter: bool,
}

#[derive(Clone)]
pub struct SlideBrush {
    pub shape: Option<(Fill, Option<affice_slides::model::Stroke>)>,
    pub run: Option<TextRun>,
}

pub fn find(els: &[Element], id: u64) -> Option<&Element> {
    for e in els {
        if e.id == id {
            return Some(e);
        }
        if let Content::Group(g) = &e.content {
            if let Some(f) = find(g, id) {
                return Some(f);
            }
        }
    }
    None
}

pub fn find_mut(els: &mut [Element], id: u64) -> Option<&mut Element> {
    for e in els {
        if e.id == id {
            return Some(e);
        }
        if let Content::Group(g) = &mut e.content {
            if let Some(f) = find_mut(g, id) {
                return Some(f);
            }
        }
    }
    None
}

fn renumber(p: &mut Presentation, e: &mut Element) {
    e.id = p.id();
    if let Content::Group(g) = &mut e.content {
        for c in g {
            renumber(p, c);
        }
    }
}

fn shift(e: &mut Element, dx: f32, dy: f32) {
    e.x += dx;
    e.y += dy;
    if let Content::Group(g) = &mut e.content {
        for c in g {
            shift(c, dx, dy);
        }
    }
}

fn scale_el(e: &mut Element, ox: f32, oy: f32, sx: f32, sy: f32) {
    e.x = ox + (e.x - ox) * sx;
    e.y = oy + (e.y - oy) * sy;
    e.w *= sx;
    e.h *= sy;
    match &mut e.content {
        Content::Group(g) => {
            for c in g {
                scale_el(c, ox, oy, sx, sy);
            }
        }
        Content::Table(t) => {
            for c in &mut t.cols {
                *c *= sx;
            }
            for r in &mut t.rows {
                *r *= sy;
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- text bodies by character offset

/// Paragraph and offset in it for a character offset in the body text (paragraphs joined by '\n').
pub fn locate(body: &TextBody, mut off: usize) -> (usize, usize) {
    for (i, p) in body.paras.iter().enumerate() {
        let n = p.len();
        if off <= n || i + 1 == body.paras.len() {
            return (i, off.min(n));
        }
        off -= n + 1;
    }
    (0, 0)
}

pub fn body_delete(body: &mut TextBody, from: usize, to: usize) {
    if to <= from {
        return;
    }
    let (pa, la) = locate(body, from);
    let (pb, lb) = locate(body, to);
    if pa == pb {
        body.paras[pa].delete(la, lb);
        return;
    }
    let na = body.paras[pa].len();
    body.paras[pa].delete(la, na);
    let tail = body.paras[pb].split(lb);
    body.paras[pa].runs.extend(tail.runs);
    body.paras[pa].normalize();
    body.paras.drain(pa + 1..=pb);
}

pub fn body_insert(body: &mut TextBody, off: usize, text: &str, fmt: &TextRun) {
    if body.paras.is_empty() {
        body.paras.push(TextPara::default());
    }
    let (pi, l) = locate(body, off);
    let pieces: Vec<&str> = text.split('\n').collect();
    body.paras[pi].insert(l, pieces[0], fmt);
    if pieces.len() == 1 {
        return;
    }
    let at = l + pieces[0].chars().count();
    let mut tail = body.paras[pi].split(at);
    let proto = body.paras[pi].clone_format();
    let mut new = Vec::new();
    for mid in &pieces[1..pieces.len() - 1] {
        let mut p = proto.clone();
        p.insert(0, mid, fmt);
        new.push(p);
    }
    tail.insert(0, pieces[pieces.len() - 1], fmt);
    new.push(tail);
    for (k, p) in new.into_iter().enumerate() {
        body.paras.insert(pi + 1 + k, p);
    }
}

pub fn fmt_at(body: &TextBody, off: usize) -> TextRun {
    let (pi, l) = locate(body, off);
    body.paras.get(pi).map(|p| p.fmt_at(l)).unwrap_or_default()
}

/// Brings `body` in line with `new` by replacing the part that changed. Returns false if nothing changed.
pub fn body_sync(body: &mut TextBody, new: &str, pending: Option<&TextRun>) -> bool {
    let old = body.text();
    if old == new {
        return false;
    }
    let o: Vec<char> = old.chars().collect();
    let n: Vec<char> = new.chars().collect();
    let mut p = 0;
    while p < o.len() && p < n.len() && o[p] == n[p] {
        p += 1;
    }
    let mut s = 0;
    while s < o.len() - p && s < n.len() - p && o[o.len() - 1 - s] == n[n.len() - 1 - s] {
        s += 1;
    }
    let ins: String = n[p..n.len() - s].iter().collect();
    let fmt = pending.cloned().unwrap_or_else(|| fmt_at(body, p));
    body_delete(body, p, o.len() - s);
    if !ins.is_empty() {
        body_insert(body, p, &ins, &fmt);
    }
    if body.paras.is_empty() {
        body.paras.push(TextPara::default());
    }
    true
}

pub fn body_format(body: &mut TextBody, from: usize, to: usize, f: &dyn Fn(&mut TextRun)) {
    let (pa, la) = locate(body, from);
    let (pb, lb) = locate(body, to);
    for pi in pa..=pb {
        let p = &mut body.paras[pi];
        let a = if pi == pa { la } else { 0 };
        let b = if pi == pb { lb } else { p.len() };
        p.format_range(a, b, f);
    }
}

fn body_format_all(body: &mut TextBody, f: &dyn Fn(&mut TextRun)) {
    for p in &mut body.paras {
        if p.runs.is_empty() {
            // remember the formatting on an empty paragraph with an empty run
            let mut r = TextRun::default();
            f(&mut r);
            p.runs.push(r);
        } else {
            for r in &mut p.runs {
                f(r);
            }
        }
    }
}

fn bodies_mut(e: &mut Element, out: &mut dyn FnMut(&mut TextBody)) {
    match &mut e.content {
        Content::Shape(s) => out(&mut s.text),
        Content::Table(t) => {
            for row in &mut t.cells {
                for c in row {
                    out(&mut c.text);
                }
            }
        }
        Content::Group(g) => {
            for c in g {
                bodies_mut(c, out);
            }
        }
        _ => {}
    }
}

pub fn target_body<'a>(slide: &'a Slide, t: Target) -> Option<&'a TextBody> {
    let e = find(&slide.elements, t.id())?;
    match (t, &e.content) {
        (Target::El(_), Content::Shape(s)) => Some(&s.text),
        (Target::Cell(_, r, c), Content::Table(tb)) => tb.cells.get(r).and_then(|row| row.get(c)).map(|c| &c.text),
        _ => None,
    }
}

pub fn target_body_mut(slide: &mut Slide, t: Target) -> Option<&mut TextBody> {
    let e = find_mut(&mut slide.elements, t.id())?;
    match (t, &mut e.content) {
        (Target::El(_), Content::Shape(s)) => Some(&mut s.text),
        (Target::Cell(_, r, c), Content::Table(tb)) => tb.cells.get_mut(r).and_then(|row| row.get_mut(c)).map(|c| &mut c.text),
        _ => None,
    }
}

impl SlidesTab {
    pub fn new(pres: Presentation, path: Option<PathBuf>) -> Self {
        SlidesTab {
            pres,
            path,
            dirty: false,
            cur: 0,
            sel: vec![],
            undo: vec![],
            redo: vec![],
            edit: None,
            tool: Tool::Select,
            drag: Drag::None,
            clip: vec![],
            zoom: None,
            fit_zoom: 1.0,
            show: None,
            dialog: Dialog::None,
            guides: vec![],
            focus_next: true,
            show_notes: true,
            message: String::new(),
            brush: None,
            use_presenter: false,
            sorter: false,
        }
    }

    pub fn title(&self) -> String {
        match &self.path {
            Some(p) => p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
            None => "Untitled presentation".into(),
        }
    }

    pub fn showing(&self) -> bool {
        self.show.is_some()
    }

    /// Format Painter button: picks up the selected shape's formatting, or puts the brush down.
    pub fn pick_brush(&mut self, sticky: bool) {
        if self.brush.as_ref().is_some_and(|b| b.1 == sticky || !sticky) {
            self.brush = None;
            return;
        }
        let Some(e) = self.sel.first().and_then(|id| find(&self.slide().elements, *id)) else { return };
        let shape = match &e.content {
            Content::Shape(s) => Some((s.fill.clone(), s.stroke.clone())),
            _ => None,
        };
        let run = e.text().and_then(|t| t.paras.iter().flat_map(|p| p.runs.iter()).find(|r| !r.text.trim().is_empty())).map(|r| TextRun {
            text: String::new(),
            link: None,
            ..r.clone()
        });
        self.brush = Some((SlideBrush { shape, run }, sticky));
    }

    /// Paints the picked-up formatting onto the shape `id`.
    pub fn apply_brush(&mut self, id: u64) {
        let Some((b, sticky)) = self.brush.clone() else { return };
        self.snapshot();
        if let Some(e) = find_mut(&mut self.slide_mut().elements, id) {
            if let (Content::Shape(s), Some((fill, stroke))) = (&mut e.content, &b.shape) {
                s.fill = fill.clone();
                s.stroke = stroke.clone();
            }
            if let (Some(t), Some(r)) = (e.text_mut(), &b.run) {
                for p in &mut t.paras {
                    for x in &mut p.runs {
                        let (text, link) = (std::mem::take(&mut x.text), x.link.take());
                        *x = TextRun { text, link, ..r.clone() };
                    }
                }
            }
        }
        self.sel = vec![id];
        self.dirty = true;
        if !sticky {
            self.brush = None;
        }
    }

    pub fn slide(&self) -> &Slide {
        &self.pres.slides[self.cur]
    }

    pub fn slide_mut(&mut self) -> &mut Slide {
        &mut self.pres.slides[self.cur]
    }

    // ------------------------------------------------------------ history

    pub fn snapshot(&mut self) {
        self.undo.push(self.pres.clone());
        if self.undo.len() > 60 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
    }

    fn after_history(&mut self) {
        if self.pres.slides.is_empty() {
            let s = self.pres.new_slide(Layout::Blank);
            self.pres.slides.push(s);
        }
        self.cur = self.cur.min(self.pres.slides.len() - 1);
        let ids: Vec<u64> = self.sel.clone();
        self.sel = ids.into_iter().filter(|i| find(&self.slide().elements, *i).is_some()).collect();
        self.edit = None;
        self.dirty = true;
    }

    pub fn undo(&mut self) {
        self.finish_edit();
        if let Some(p) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.pres, p));
            self.after_history();
        }
    }

    pub fn redo(&mut self) {
        self.finish_edit();
        if let Some(p) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.pres, p));
            self.after_history();
        }
    }

    // ------------------------------------------------------------ slides

    pub fn go(&mut self, i: usize) {
        self.finish_edit();
        self.cur = i.min(self.pres.slides.len() - 1);
        self.sel.clear();
    }

    pub fn add_slide(&mut self, layout: Layout) {
        self.finish_edit();
        self.snapshot();
        let s = self.pres.new_slide(layout);
        let at = (self.cur + 1).min(self.pres.slides.len());
        self.pres.slides.insert(at, s);
        self.cur = at;
        self.sel.clear();
    }

    pub fn duplicate_slide(&mut self) {
        self.finish_edit();
        self.snapshot();
        let mut s = self.slide().clone();
        let mut els = std::mem::take(&mut s.elements);
        let mut map = Vec::new();
        for e in &mut els {
            let old = e.id;
            renumber(&mut self.pres, e);
            map.push((old, e.id));
        }
        for a in &mut s.animations {
            if let Some((_, n)) = map.iter().find(|(o, _)| *o == a.element) {
                a.element = *n;
            }
        }
        s.elements = els;
        self.pres.slides.insert(self.cur + 1, s);
        self.cur += 1;
        self.sel.clear();
    }

    pub fn delete_slide(&mut self) {
        self.finish_edit();
        if self.pres.slides.len() <= 1 {
            self.snapshot();
            let s = self.pres.new_slide(Layout::Blank);
            self.pres.slides[0] = s;
            return;
        }
        self.snapshot();
        self.pres.slides.remove(self.cur);
        self.cur = self.cur.min(self.pres.slides.len() - 1);
        self.sel.clear();
    }

    pub fn move_slide(&mut self, d: i32) {
        let to = self.cur as i32 + d;
        if to < 0 || to as usize >= self.pres.slides.len() {
            return;
        }
        self.finish_edit();
        self.snapshot();
        self.pres.slides.swap(self.cur, to as usize);
        self.cur = to as usize;
    }

    pub fn set_layout(&mut self, layout: Layout) {
        self.snapshot();
        let fresh = self.pres.new_slide(layout);
        let old = std::mem::take(&mut self.slide_mut().elements);
        // keep existing placeholder text where the new layout has a placeholder of the same kind
        let mut keep: Vec<Element> = old.iter().filter(|e| e.placeholder.is_none()).cloned().collect();
        let mut olds: Vec<Element> = old.into_iter().filter(|e| e.placeholder.is_some()).collect();
        let mut out = Vec::new();
        for mut ph in fresh.elements {
            let kind = ph.placeholder;
            let title = |p: Option<Placeholder>| matches!(p, Some(Placeholder::Title | Placeholder::CenterTitle));
            if let Some(i) = olds.iter().position(|o| o.placeholder == kind || (title(o.placeholder) && title(kind))) {
                let o = olds.remove(i);
                if let (Some(src), Some(dst)) = (o.text(), ph.text_mut()) {
                    if !src.is_empty() {
                        let proto = dst.paras.first().cloned().unwrap_or_default();
                        dst.paras = src.paras.iter().map(|p| TextPara { runs: p.runs.clone(), level: p.level, ..proto.clone() }).collect();
                    }
                }
            }
            out.push(ph);
        }
        // leftover placeholders with text become ordinary text boxes
        for mut o in olds {
            if o.text().map(|t| !t.is_empty()).unwrap_or(false) {
                o.placeholder = None;
                keep.push(o);
            }
        }
        out.extend(keep);
        let s = self.slide_mut();
        s.elements = out;
        s.layout = layout;
        self.sel.clear();
    }

    // ------------------------------------------------------------ elements

    pub fn add_element(&mut self, mut e: Element) {
        self.finish_edit();
        self.snapshot();
        e.id = self.pres.id();
        let id = e.id;
        self.slide_mut().elements.push(e);
        self.sel = vec![id];
    }

    pub fn new_shape(&self, geom: Geom, x: f32, y: f32, w: f32, h: f32) -> Element {
        let line = geom == Geom::Line;
        let accent = Paint::theme(ThemeSlot::Accent1);
        Element {
            id: 0,
            x,
            y,
            w,
            h,
            rot: 0.0,
            flip_h: false,
            flip_v: false,
            placeholder: None,
            name: String::new(),
            content: Content::Shape(Shape {
                geom,
                custom: vec![],
                fill: if line { Fill::None } else { Fill::Solid(accent) },
                stroke: Some(Stroke {
                    paint: if line { accent } else { Paint::Theme(ThemeSlot::Accent1, -0.35) },
                    width: if line { 2.5 } else { 1.0 },
                    dash: Dash::Solid,
                    head: Arrow::None,
                    tail: Arrow::None,
                }),
                text: TextBody {
                    anchor: VAlign::Middle,
                    paras: vec![TextPara { align: HAlign::Center, runs: vec![], ..Default::default() }],
                    ..Default::default()
                },
                textbox: false,
            }),
        }
    }

    pub fn new_textbox(&self, x: f32, y: f32, w: f32) -> Element {
        Element {
            id: 0,
            x,
            y,
            w,
            h: 44.0,
            rot: 0.0,
            flip_h: false,
            flip_v: false,
            placeholder: None,
            name: String::new(),
            content: Content::Shape(Shape { geom: Geom::Rect, custom: vec![], fill: Fill::None, stroke: None, text: TextBody::default(), textbox: true }),
        }
    }

    pub fn insert_image(&mut self, data: Vec<u8>) {
        let Some(img) = crate::images::decode(&data) else {
            self.message = "That file is not an image Affice can read".into();
            return;
        };
        let (iw, ih) = (img.size[0] as f32, img.size[1] as f32);
        let maxw = self.pres.width * 0.6;
        let maxh = self.pres.height * 0.6;
        let s = (maxw / iw).min(maxh / ih).min(1.0);
        let (w, h) = (iw * s, ih * s);
        let e = Element {
            id: 0,
            x: (self.pres.width - w) / 2.0,
            y: (self.pres.height - h) / 2.0,
            w,
            h,
            rot: 0.0,
            flip_h: false,
            flip_v: false,
            placeholder: None,
            name: "Picture".into(),
            content: Content::Picture(Picture { data, crop: [0.0; 4], stroke: None }),
        };
        self.add_element(e);
    }

    pub fn insert_table(&mut self, rows: usize, cols: usize) {
        let w = (cols as f32 * 180.0).min(self.pres.width - 160.0);
        let h = rows as f32 * 40.0;
        let e = Element {
            id: 0,
            x: (self.pres.width - w) / 2.0,
            y: ((self.pres.height - h) / 2.0).max(150.0),
            w,
            h,
            rot: 0.0,
            flip_h: false,
            flip_v: false,
            placeholder: None,
            name: "Table".into(),
            content: Content::Table(SlideTable::new(rows, cols, w, h)),
        };
        self.add_element(e);
    }

    pub fn insert_chart(&mut self) {
        let (w, h) = (640.0, 400.0);
        let e = Element {
            id: 0,
            x: (self.pres.width - w) / 2.0,
            y: (self.pres.height - h) / 2.0 + 40.0,
            w,
            h,
            rot: 0.0,
            flip_h: false,
            flip_v: false,
            placeholder: None,
            name: "Chart".into(),
            content: Content::Chart(ChartData::sample()),
        };
        self.add_element(e);
    }

    pub fn delete_sel(&mut self) {
        if self.sel.is_empty() {
            return;
        }
        self.finish_edit();
        self.snapshot();
        let sel = self.sel.clone();
        let s = self.slide_mut();
        s.elements.retain(|e| !sel.contains(&e.id));
        s.animations.retain(|a| !sel.contains(&a.element));
        self.sel.clear();
    }

    pub fn copy_sel(&mut self) -> String {
        let els: Vec<Element> = self.slide().elements.iter().filter(|e| self.sel.contains(&e.id)).cloned().collect();
        let text = els.iter().filter_map(|e| e.text()).map(|t| t.text()).collect::<Vec<_>>().join("\n");
        self.clip = els;
        text
    }

    pub fn paste_elements(&mut self) {
        if self.clip.is_empty() {
            return;
        }
        self.finish_edit();
        self.snapshot();
        let mut ids = vec![];
        for e in self.clip.clone() {
            let mut e = e;
            renumber(&mut self.pres, &mut e);
            shift(&mut e, 20.0, 20.0);
            ids.push(e.id);
            self.slide_mut().elements.push(e);
        }
        // the next paste lands a step further
        for e in &mut self.clip {
            shift(e, 20.0, 20.0);
        }
        self.sel = ids;
    }

    pub fn paste_text(&mut self, text: &str) {
        let w = 600.0;
        let mut e = self.new_textbox((self.pres.width - w) / 2.0, self.pres.height / 2.0 - 22.0, w);
        if let Some(t) = e.text_mut() {
            *t = TextBody::plain(text.trim_end());
        }
        e.h = 44.0 * text.lines().count().max(1) as f32;
        self.add_element(e);
    }

    pub fn duplicate_sel(&mut self) {
        self.copy_sel();
        self.paste_elements();
    }

    pub fn nudge(&mut self, dx: f32, dy: f32) {
        if self.sel.is_empty() {
            return;
        }
        self.snapshot();
        let sel = self.sel.clone();
        for e in &mut self.slide_mut().elements {
            if sel.contains(&e.id) {
                shift(e, dx, dy);
            }
        }
    }

    /// 0 front, 1 forward, 2 backward, 3 back.
    pub fn arrange(&mut self, how: u8) {
        if self.sel.is_empty() {
            return;
        }
        self.snapshot();
        let sel = self.sel.clone();
        let els = &mut self.slide_mut().elements;
        match how {
            0 => {
                let (mut a, b): (Vec<_>, Vec<_>) = std::mem::take(els).into_iter().partition(|e| !sel.contains(&e.id));
                a.extend(b);
                *els = a;
            }
            3 => {
                let (a, mut b): (Vec<_>, Vec<_>) = std::mem::take(els).into_iter().partition(|e| sel.contains(&e.id));
                let mut out = a;
                out.append(&mut b);
                *els = out;
            }
            1 => {
                for i in (0..els.len().saturating_sub(1)).rev() {
                    if sel.contains(&els[i].id) && !sel.contains(&els[i + 1].id) {
                        els.swap(i, i + 1);
                    }
                }
            }
            _ => {
                for i in 1..els.len() {
                    if sel.contains(&els[i].id) && !sel.contains(&els[i - 1].id) {
                        els.swap(i, i - 1);
                    }
                }
            }
        }
    }

    /// Aligns the selection: 0 left, 1 centre, 2 right, 3 top, 4 middle, 5 bottom. One element aligns to the slide.
    pub fn align(&mut self, how: u8) {
        if self.sel.is_empty() {
            return;
        }
        self.snapshot();
        let sel = self.sel.clone();
        let (sw, sh) = (self.pres.width, self.pres.height);
        let els = &mut self.slide_mut().elements;
        let chosen: Vec<&Element> = els.iter().filter(|e| sel.contains(&e.id)).collect();
        let (l, t, r, b) = if chosen.len() == 1 {
            (0.0, 0.0, sw, sh)
        } else {
            chosen.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, e| (a.0.min(e.x), a.1.min(e.y), a.2.max(e.x + e.w), a.3.max(e.y + e.h)))
        };
        for e in els.iter_mut().filter(|e| sel.contains(&e.id)) {
            let (dx, dy) = match how {
                0 => (l - e.x, 0.0),
                1 => ((l + r) / 2.0 - e.w / 2.0 - e.x, 0.0),
                2 => (r - e.w - e.x, 0.0),
                3 => (0.0, t - e.y),
                4 => (0.0, (t + b) / 2.0 - e.h / 2.0 - e.y),
                _ => (0.0, b - e.h - e.y),
            };
            shift(e, dx, dy);
        }
    }

    pub fn group(&mut self) {
        if self.sel.len() < 2 {
            return;
        }
        self.snapshot();
        let sel = self.sel.clone();
        let els = &mut self.pres.slides[self.cur].elements;
        let first = els.iter().position(|e| sel.contains(&e.id)).unwrap_or(0);
        let (members, rest): (Vec<_>, Vec<_>) = std::mem::take(els).into_iter().partition(|e| sel.contains(&e.id));
        let (l, t, r, b) =
            members.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, e| (a.0.min(e.x), a.1.min(e.y), a.2.max(e.x + e.w), a.3.max(e.y + e.h)));
        *els = rest;
        let id = self.pres.id();
        let g = Element {
            id,
            x: l,
            y: t,
            w: r - l,
            h: b - t,
            rot: 0.0,
            flip_h: false,
            flip_v: false,
            placeholder: None,
            name: "Group".into(),
            content: Content::Group(members),
        };
        let els = &mut self.pres.slides[self.cur].elements;
        els.insert(first.min(els.len()), g);
        self.sel = vec![id];
    }

    pub fn ungroup(&mut self) {
        let sel = self.sel.clone();
        if !self.slide().elements.iter().any(|e| sel.contains(&e.id) && matches!(e.content, Content::Group(_))) {
            return;
        }
        self.snapshot();
        let els = &mut self.pres.slides[self.cur].elements;
        let mut out = Vec::new();
        let mut new_sel = Vec::new();
        for e in std::mem::take(els) {
            match e.content {
                Content::Group(g) if sel.contains(&e.id) => {
                    new_sel.extend(g.iter().map(|c| c.id));
                    out.extend(g);
                }
                c => out.push(Element { content: c, ..e }),
            }
        }
        *els = out;
        self.sel = new_sel;
    }

    pub fn resize_el(&mut self, id: u64, x: f32, y: f32, w: f32, h: f32) {
        if let Some(e) = find_mut(&mut self.pres.slides[self.cur].elements, id) {
            let (sx, sy) = (w / e.w.max(0.01), h / e.h.max(0.01));
            let (ox, oy) = (e.x, e.y);
            scale_el(e, ox, oy, sx, sy);
            shift(e, x - ox, y - oy);
            self.dirty = true;
        }
    }

    // ------------------------------------------------------------ text

    pub fn begin_text(&mut self, target: Target, select_all: bool) {
        self.finish_edit();
        let Some(body) = target_body(self.slide(), target) else { return };
        let text = body.text();
        let n = text.chars().count();
        self.edit = Some(TextEditing { target, text, focus: true, pending: None, snapshotted: false, range: if select_all { (0, n) } else { (n, n) } });
        self.sel = vec![target.id()];
    }

    /// Ends text editing. Empty text boxes that are not placeholders are removed.
    pub fn finish_edit(&mut self) {
        let Some(ed) = self.edit.take() else { return };
        if let Target::El(id) = ed.target {
            let ci = self.cur.min(self.pres.slides.len() - 1);
            let s = &mut self.pres.slides[ci];
            if let Some(i) = s.elements.iter().position(|e| e.id == id) {
                let e = &s.elements[i];
                if let Content::Shape(sh) = &e.content {
                    if sh.textbox && e.placeholder.is_none() && sh.text.is_empty() {
                        s.elements.remove(i);
                        self.sel.retain(|x| *x != id);
                    }
                }
            }
        }
    }

    /// Applies the text edit buffer to the model.
    pub fn sync_text(&mut self) {
        let cur = self.cur;
        let Some(ed) = &mut self.edit else { return };
        let target = ed.target;
        let text = ed.text.clone();
        let pending = ed.pending.clone();
        let need_snap = !ed.snapshotted && target_body(&self.pres.slides[cur], target).map(|b| b.text() != text).unwrap_or(false);
        if need_snap {
            self.snapshot();
            if let Some(ed) = &mut self.edit {
                ed.snapshotted = true;
            }
        }
        if let Some(b) = target_body_mut(&mut self.pres.slides[cur], target) {
            if body_sync(b, &text, pending.as_ref()) {
                self.dirty = true;
                if let Some(ed) = &mut self.edit {
                    ed.pending = None;
                }
            }
        }
    }

    /// Formatting of the text at the caret, or of the first selected element.
    pub fn cur_run(&self) -> (TextRun, TextPara) {
        let s = self.slide();
        if let Some(ed) = &self.edit {
            if let Some(b) = target_body(s, ed.target) {
                let at = ed.range.0.min(ed.range.1);
                let (pi, _) = locate(b, at);
                let mut r = ed.pending.clone().unwrap_or_else(|| fmt_at(b, if ed.range.0 == ed.range.1 { at } else { at + 1 }));
                r.text.clear();
                return (r, b.paras.get(pi).map(|p| p.clone_format()).unwrap_or_default());
            }
        }
        for id in &self.sel {
            if let Some(e) = find(&s.elements, *id) {
                let body = match &e.content {
                    Content::Shape(sh) => Some(&sh.text),
                    Content::Table(t) => t.cells.first().and_then(|r| r.first()).map(|c| &c.text),
                    _ => None,
                };
                if let Some(b) = body {
                    let p = b.paras.first().cloned().unwrap_or_default();
                    let r = p.runs.first().cloned().map(|mut r| {
                        r.text.clear();
                        r
                    });
                    return (r.unwrap_or_default(), p.clone_format());
                }
            }
        }
        (TextRun::default(), TextPara::default())
    }

    pub fn format_text(&mut self, f: impl Fn(&mut TextRun) + 'static) {
        let cur = self.cur;
        if let Some(ed) = &self.edit {
            let (a, b) = (ed.range.0.min(ed.range.1), ed.range.0.max(ed.range.1));
            let target = ed.target;
            if a == b {
                let base = target_body(&self.pres.slides[cur], target).map(|bd| fmt_at(bd, a)).unwrap_or_default();
                let ed = self.edit.as_mut().unwrap();
                let mut r = ed.pending.clone().unwrap_or(base);
                f(&mut r);
                ed.pending = Some(r);
                ed.focus = true;
                return;
            }
            self.snapshot();
            if let Some(bd) = target_body_mut(&mut self.pres.slides[cur], target) {
                body_format(bd, a, b, &f);
            }
            if let Some(ed) = &mut self.edit {
                ed.focus = true;
            }
            return;
        }
        if self.sel.is_empty() {
            return;
        }
        self.snapshot();
        let sel = self.sel.clone();
        for id in sel {
            if let Some(e) = find_mut(&mut self.pres.slides[cur].elements, id) {
                bodies_mut(e, &mut |b| body_format_all(b, &f));
            }
        }
    }

    pub fn format_paras(&mut self, f: impl Fn(&mut TextPara) + 'static) {
        let cur = self.cur;
        self.snapshot();
        if let Some(ed) = &self.edit {
            let (a, b) = (ed.range.0.min(ed.range.1), ed.range.0.max(ed.range.1));
            let target = ed.target;
            if let Some(bd) = target_body_mut(&mut self.pres.slides[cur], target) {
                let (pa, _) = locate(bd, a);
                let (pb, _) = locate(bd, b);
                for p in &mut bd.paras[pa..=pb] {
                    f(p);
                }
            }
            if let Some(ed) = &mut self.edit {
                ed.focus = true;
            }
            return;
        }
        let sel = self.sel.clone();
        for id in sel {
            if let Some(e) = find_mut(&mut self.pres.slides[cur].elements, id) {
                bodies_mut(e, &mut |b| {
                    for p in &mut b.paras {
                        f(p);
                    }
                });
            }
        }
    }

    pub fn with_selected(&mut self, f: impl Fn(&mut Element)) {
        if self.sel.is_empty() {
            return;
        }
        self.snapshot();
        let sel = self.sel.clone();
        let cur = self.cur;
        for id in sel {
            if let Some(e) = find_mut(&mut self.pres.slides[cur].elements, id) {
                f(e);
            }
        }
    }

    pub fn set_slide_size(&mut self, w: f32, h: f32) {
        self.snapshot();
        let (sx, sy) = (w / self.pres.width, h / self.pres.height);
        for s in &mut self.pres.slides {
            for e in &mut s.elements {
                scale_el(e, 0.0, 0.0, sx, sy);
            }
        }
        self.pres.width = w;
        self.pres.height = h;
    }
}
