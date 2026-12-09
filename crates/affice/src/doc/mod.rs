//! The document editor: editing state and operations. Drawing and input live in `view`.

pub mod layout;
mod print;
pub mod proof;
pub mod ribbon;
mod toc;
pub mod view;

use affice_docs::model::*;
use layout::{para, para_mut, refs, PRef};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Pos {
    pub p: usize,
    pub ch: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    Typing,
    Other,
}

struct Snapshot {
    doc: Document,
    caret: Pos,
    anchor: Pos,
}

#[derive(Default)]
pub struct Find {
    pub open: bool,
    pub query: String,
    pub replace: String,
    pub match_case: bool,
    pub message: String,
    pub focus: bool,
}

/// Formatting picked up by the Format Painter.
#[derive(Clone)]
pub struct Brush {
    pub chars: CharFmt,
    pub para: Paragraph,
    /// Keep painting after the first use (double-click on the button).
    pub sticky: bool,
}

pub struct DocTab {
    pub brush: Option<Brush>,
    pub spell: proof::SpellState,
    /// Heading levels the table of contents lists.
    pub toc_depth: u8,
    pub doc: Document,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub refs: Vec<PRef>,
    pub caret: Pos,
    pub anchor: Pos,
    pub pending: Option<CharFmt>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_kind: Option<(EditKind, Instant)>,
    pub generation: u64,
    pub zoom: f32,
    pub desired_x: Option<f32>,
    pub scroll_to_caret: bool,
    pub selected_image: Option<usize>,
    pub find: Find,
    pub show_outline: bool,
    pub rich_clip: Option<(String, Vec<Paragraph>)>,
    pub dialog: view::Dialog,
    pub cache: Option<(u64, f32, layout::DocLayout)>,
    pub last_blink: f64,
    pub focus_next: bool,
}

impl DocTab {
    pub fn new(mut doc: Document, path: Option<PathBuf>) -> DocTab {
        doc.ensure_editable();
        let refs = refs(&doc);
        DocTab {
            brush: None,
            spell: proof::SpellState::new(),
            toc_depth: 3,
            doc,
            path,
            dirty: false,
            refs,
            caret: Pos::default(),
            anchor: Pos::default(),
            pending: None,
            undo: vec![],
            redo: vec![],
            last_kind: None,
            generation: 0,
            zoom: 1.0,
            desired_x: None,
            scroll_to_caret: false,
            selected_image: None,
            find: Find::default(),
            show_outline: false,
            rich_clip: None,
            dialog: view::Dialog::None,
            cache: None,
            last_blink: 0.0,
            focus_next: true,
        }
    }

    pub fn title(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| {
            if self.doc.settings.title.is_empty() {
                "Untitled document".into()
            } else {
                self.doc.settings.title.clone()
            }
        })
    }

    // ----- bookkeeping -----

    pub fn changed(&mut self) {
        self.doc.ensure_editable();
        self.refs = refs(&self.doc);
        self.generation += 1;
        self.dirty = true;
        self.clamp();
        self.scroll_to_caret = true;
    }

    fn clamp_pos(&self, p: Pos) -> Pos {
        let n = self.refs.len();
        if n == 0 {
            return Pos::default();
        }
        let pi = p.p.min(n - 1);
        let len = para(&self.doc, self.refs[pi]).map(|x| x.len()).unwrap_or(0);
        Pos { p: pi, ch: p.ch.min(len) }
    }

    pub fn clamp(&mut self) {
        self.caret = self.clamp_pos(self.caret);
        self.anchor = self.clamp_pos(self.anchor);
    }

    pub fn snapshot(&mut self, kind: EditKind) {
        let now = Instant::now();
        if kind == EditKind::Typing {
            if let Some((EditKind::Typing, t)) = self.last_kind {
                if now.duration_since(t).as_secs_f32() < 1.5 {
                    self.last_kind = Some((kind, now));
                    return;
                }
            }
        }
        self.last_kind = Some((kind, now));
        self.undo.push(Snapshot { doc: self.doc.clone(), caret: self.caret, anchor: self.anchor });
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            let cur = Snapshot { doc: std::mem::replace(&mut self.doc, s.doc), caret: self.caret, anchor: self.anchor };
            self.redo.push(cur);
            self.caret = s.caret;
            self.anchor = s.anchor;
            self.last_kind = None;
            self.changed();
        }
    }

    pub fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            let cur = Snapshot { doc: std::mem::replace(&mut self.doc, s.doc), caret: self.caret, anchor: self.anchor };
            self.undo.push(cur);
            self.caret = s.caret;
            self.anchor = s.anchor;
            self.last_kind = None;
            self.changed();
        }
    }

    // ----- selection -----

    pub fn has_sel(&self) -> bool {
        self.caret != self.anchor
    }

    pub fn sel(&self) -> (Pos, Pos) {
        if self.caret <= self.anchor {
            (self.caret, self.anchor)
        } else {
            (self.anchor, self.caret)
        }
    }

    pub fn cur_ref(&self) -> PRef {
        self.refs.get(self.caret.p).copied().unwrap_or(PRef::Block(0))
    }

    pub fn cur_para(&self) -> Option<&Paragraph> {
        para(&self.doc, self.cur_ref())
    }

    pub fn para_len(&self, p: usize) -> usize {
        self.refs.get(p).and_then(|r| para(&self.doc, *r)).map(|x| x.len()).unwrap_or(0)
    }

    pub fn select_all(&mut self) {
        self.anchor = Pos { p: 0, ch: 0 };
        let last = self.refs.len().saturating_sub(1);
        self.caret = Pos { p: last, ch: self.para_len(last) };
    }

    /// Paragraph indices covered by the selection (or the caret paragraph).
    pub fn sel_paras(&self) -> std::ops::RangeInclusive<usize> {
        let (a, b) = self.sel();
        a.p..=b.p
    }

    pub fn selected_text(&self) -> String {
        let (a, b) = self.sel();
        let mut out = String::new();
        for i in a.p..=b.p {
            let Some(p) = self.refs.get(i).and_then(|r| para(&self.doc, *r)) else { continue };
            let from = if i == a.p { a.ch } else { 0 };
            let to = if i == b.p { b.ch } else { p.len() };
            out.extend(p.slice(from, to).iter().map(|r| r.text.as_str()));
            if i != b.p {
                out.push('\n');
            }
        }
        out
    }

    pub fn selected_paras(&self) -> Vec<Paragraph> {
        let (a, b) = self.sel();
        let mut out = Vec::new();
        for i in a.p..=b.p {
            let Some(p) = self.refs.get(i).and_then(|r| para(&self.doc, *r)) else { continue };
            let from = if i == a.p { a.ch } else { 0 };
            let to = if i == b.p { b.ch } else { p.len() };
            let mut q = p.clone_format();
            q.runs = p.slice(from, to);
            out.push(q);
        }
        out
    }

    /// The character format at the caret (the format new text gets).
    pub fn caret_fmt(&self) -> CharFmt {
        if let Some(f) = &self.pending {
            return f.clone();
        }
        let (a, _) = self.sel();
        let r = self.refs.get(a.p).copied();
        r.and_then(|r| para(&self.doc, r))
            .map(|p| {
                if self.has_sel() {
                    let mut f = p.fmt_at(a.ch + 1);
                    f.link = None;
                    f
                } else {
                    let mut f = p.fmt_at(a.ch);
                    f.link = None;
                    f
                }
            })
            .unwrap_or_default()
    }

    // ----- text editing -----

    /// Deletes the selection; returns true if anything was removed.
    pub fn delete_selection(&mut self) -> bool {
        if !self.has_sel() {
            return false;
        }
        let (a, b) = self.sel();
        let ra = self.refs[a.p];
        let rb = self.refs[b.p];
        if a.p == b.p {
            if let Some(p) = para_mut(&mut self.doc, ra) {
                p.delete(a.ch, b.ch);
            }
        } else if ra.same_container(rb) {
            let tail = para(&self.doc, rb).map(|p| p.slice(b.ch, p.len())).unwrap_or_default();
            if let Some(p) = para_mut(&mut self.doc, ra) {
                let n = p.len();
                p.delete(a.ch, n);
                let n = p.len();
                p.insert_runs(n, &tail);
            }
            match (ra, rb) {
                (PRef::Block(x), PRef::Block(y)) => {
                    self.doc.blocks.drain(x + 1..=y);
                }
                (PRef::Cell { b, r, c, p: p1 }, PRef::Cell { p: p2, .. }) => {
                    if let Block::Table(t) = &mut self.doc.blocks[b] {
                        t.rows[r][c].paras.drain(p1 + 1..=p2);
                    }
                }
                _ => {}
            }
        } else {
            // spans containers: clear the text in each paragraph without merging
            for i in a.p..=b.p {
                let r = self.refs[i];
                if let Some(p) = para_mut(&mut self.doc, r) {
                    let from = if i == a.p { a.ch } else { 0 };
                    let to = if i == b.p { b.ch } else { p.len() };
                    p.delete(from, to);
                }
            }
        }
        self.caret = a;
        self.anchor = a;
        self.refs = refs(&self.doc);
        true
    }

    pub fn type_text(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        self.snapshot(if s.chars().count() == 1 && !s.contains('\n') { EditKind::Typing } else { EditKind::Other });
        self.insert_text_raw(s);
        self.changed();
    }

    fn insert_text_raw(&mut self, s: &str) {
        let fmt = self.caret_fmt();
        self.delete_selection();
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        let mut first = true;
        for line in s.split('\n') {
            if !first {
                self.split_here(false);
            }
            first = false;
            if line.is_empty() {
                continue;
            }
            let r = self.refs[self.caret.p];
            if let Some(p) = para_mut(&mut self.doc, r) {
                p.insert(self.caret.ch, line, &fmt);
            }
            self.caret.ch += line.chars().count();
            self.anchor = self.caret;
        }
        self.pending = None;
    }

    /// Splits the caret paragraph; with `smart`, Enter on an empty list item ends the list and
    /// headings are followed by body text.
    fn split_here(&mut self, smart: bool) {
        let r = self.refs[self.caret.p];
        let Some(p) = para_mut(&mut self.doc, r) else { return };
        if smart && p.is_empty() && p.list.is_some() {
            p.list = None;
            p.checked = None;
            return;
        }
        let at_end = self.caret.ch >= p.len();
        let mut tail = p.split(self.caret.ch);
        tail.page_break_before = false;
        if smart && at_end && (p.style.heading_level().is_some() || matches!(p.style, ParaStyle::Title | ParaStyle::Subtitle)) {
            tail.style = ParaStyle::Normal;
            for run in &mut tail.runs {
                run.fmt = CharFmt::default();
            }
        }
        if tail.checked.is_some() {
            tail.checked = Some(false);
        }
        match r {
            PRef::Block(b) => self.doc.blocks.insert(b + 1, Block::Para(tail)),
            PRef::Cell { b, r, c, p } => {
                if let Block::Table(t) = &mut self.doc.blocks[b] {
                    t.rows[r][c].paras.insert(p + 1, tail);
                }
            }
        }
        self.refs = refs(&self.doc);
        self.caret = Pos { p: self.caret.p + 1, ch: 0 };
        self.anchor = self.caret;
    }

    pub fn enter(&mut self) {
        self.snapshot(EditKind::Other);
        self.delete_selection();
        self.split_here(true);
        self.changed();
    }

    pub fn soft_break(&mut self) {
        self.snapshot(EditKind::Other);
        let fmt = self.caret_fmt();
        self.delete_selection();
        let r = self.refs[self.caret.p];
        if let Some(p) = para_mut(&mut self.doc, r) {
            p.insert(self.caret.ch, "\n", &fmt);
        }
        self.caret.ch += 1;
        self.anchor = self.caret;
        self.changed();
    }

    fn word_left(&self, pos: Pos) -> usize {
        let text: Vec<char> = self.refs.get(pos.p).and_then(|r| para(&self.doc, *r)).map(|p| p.text().chars().collect()).unwrap_or_default();
        let mut i = pos.ch.min(text.len());
        while i > 0 && text[i - 1].is_whitespace() {
            i -= 1;
        }
        let word = i > 0 && text[i - 1].is_alphanumeric();
        while i > 0 && !text[i - 1].is_whitespace() && (text[i - 1].is_alphanumeric() == word) {
            i -= 1;
        }
        i
    }

    fn word_right(&self, pos: Pos) -> usize {
        let text: Vec<char> = self.refs.get(pos.p).and_then(|r| para(&self.doc, *r)).map(|p| p.text().chars().collect()).unwrap_or_default();
        let mut i = pos.ch.min(text.len());
        if i < text.len() {
            let word = text[i].is_alphanumeric();
            while i < text.len() && !text[i].is_whitespace() && text[i].is_alphanumeric() == word {
                i += 1;
            }
        }
        while i < text.len() && text[i].is_whitespace() {
            i += 1;
        }
        i
    }

    pub fn word_at(&self, pos: Pos) -> (usize, usize) {
        let text: Vec<char> = self.refs.get(pos.p).and_then(|r| para(&self.doc, *r)).map(|p| p.text().chars().collect()).unwrap_or_default();
        let mut a = pos.ch.min(text.len());
        let mut b = a;
        while a > 0 && text[a - 1].is_alphanumeric() {
            a -= 1;
        }
        while b < text.len() && text[b].is_alphanumeric() {
            b += 1;
        }
        (a, b)
    }

    pub fn backspace(&mut self, word: bool) {
        self.snapshot(EditKind::Typing);
        if self.delete_selection() {
            self.changed();
            return;
        }
        let r = self.refs[self.caret.p];
        if self.caret.ch > 0 {
            let from = if word { self.word_left(self.caret) } else { self.caret.ch - 1 };
            if let Some(p) = para_mut(&mut self.doc, r) {
                p.delete(from, self.caret.ch);
            }
            self.caret.ch = from;
        } else {
            let p = para_mut(&mut self.doc, r);
            if let Some(p) = p {
                if p.list.is_some() || p.checked.is_some() {
                    p.list = None;
                    p.checked = None;
                    self.changed();
                    return;
                }
                if p.indent > 0.0 {
                    p.indent = (p.indent - 36.0).max(0.0);
                    self.changed();
                    return;
                }
            }
            match r {
                PRef::Block(b) if b > 0 => match &self.doc.blocks[b - 1] {
                    Block::Para(_) => {
                        let prev = self.caret.p - 1;
                        let len = self.para_len(prev);
                        let cur = match self.doc.blocks.remove(b) {
                            Block::Para(p) => p,
                            _ => unreachable!(),
                        };
                        if let Some(Block::Para(pp)) = self.doc.blocks.get_mut(b - 1) {
                            let empty_prev = pp.is_empty();
                            pp.append(cur.clone());
                            if empty_prev {
                                pp.style = cur.style;
                                pp.list = cur.list;
                            }
                        }
                        self.caret = Pos { p: prev, ch: len };
                    }
                    Block::Table(_) => {
                        if self.caret.p > 0 {
                            self.caret = Pos { p: self.caret.p - 1, ch: self.para_len(self.caret.p - 1) };
                        }
                    }
                    _ => {
                        self.doc.blocks.remove(b - 1);
                    }
                },
                PRef::Cell { b, r, c, p } if p > 0 => {
                    if let Block::Table(t) = &mut self.doc.blocks[b] {
                        let cur = t.rows[r][c].paras.remove(p);
                        let prev = &mut t.rows[r][c].paras[p - 1];
                        let len = prev.len();
                        prev.append(cur);
                        self.caret = Pos { p: self.caret.p - 1, ch: len };
                    }
                }
                _ => {}
            }
        }
        self.anchor = self.caret;
        self.changed();
    }

    pub fn delete_forward(&mut self, word: bool) {
        self.snapshot(EditKind::Typing);
        if self.delete_selection() {
            self.changed();
            return;
        }
        let r = self.refs[self.caret.p];
        let len = self.para_len(self.caret.p);
        if self.caret.ch < len {
            let to = if word { self.word_right(self.caret) } else { self.caret.ch + 1 };
            if let Some(p) = para_mut(&mut self.doc, r) {
                p.delete(self.caret.ch, to);
            }
        } else {
            match r {
                PRef::Block(b) if b + 1 < self.doc.blocks.len() => match &self.doc.blocks[b + 1] {
                    Block::Para(_) => {
                        if let Block::Para(next) = self.doc.blocks.remove(b + 1) {
                            if let Some(Block::Para(p)) = self.doc.blocks.get_mut(b) {
                                p.append(next);
                            }
                        }
                    }
                    Block::Table(_) => {}
                    _ => {
                        self.doc.blocks.remove(b + 1);
                    }
                },
                PRef::Cell { b, r, c, p } => {
                    if let Block::Table(t) = &mut self.doc.blocks[b] {
                        if p + 1 < t.rows[r][c].paras.len() {
                            let next = t.rows[r][c].paras.remove(p + 1);
                            t.rows[r][c].paras[p].append(next);
                        }
                    }
                }
                _ => {}
            }
        }
        self.anchor = self.caret;
        self.changed();
    }

    // ----- caret movement (non-visual) -----

    pub fn move_h(&mut self, dir: i32, word: bool, extend: bool) {
        if !extend && self.has_sel() {
            let (a, b) = self.sel();
            self.caret = if dir < 0 { a } else { b };
            self.anchor = self.caret;
            return;
        }
        let mut c = self.caret;
        if dir < 0 {
            if c.ch > 0 {
                c.ch = if word { self.word_left(c) } else { c.ch - 1 };
            } else if c.p > 0 {
                c.p -= 1;
                c.ch = self.para_len(c.p);
            }
        } else {
            let len = self.para_len(c.p);
            if c.ch < len {
                c.ch = if word { self.word_right(c) } else { c.ch + 1 };
            } else if c.p + 1 < self.refs.len() {
                c.p += 1;
                c.ch = 0;
            }
        }
        self.caret = c;
        if !extend {
            self.anchor = c;
        }
        self.desired_x = None;
        self.scroll_to_caret = true;
    }

    pub fn doc_edge(&mut self, end: bool, extend: bool) {
        self.caret = if end {
            let p = self.refs.len().saturating_sub(1);
            Pos { p, ch: self.para_len(p) }
        } else {
            Pos::default()
        };
        if !extend {
            self.anchor = self.caret;
        }
        self.scroll_to_caret = true;
    }

    // ----- formatting -----

    /// Format Painter button: picks up the formatting at the caret, or puts the brush down.
    pub fn pick_brush(&mut self, sticky: bool) {
        if self.brush.as_ref().is_some_and(|b| b.sticky == sticky || !sticky) {
            self.brush = None;
            return;
        }
        let chars = self.caret_fmt();
        let para = self.cur_para().map(|p| Paragraph { runs: Vec::new(), ..p.clone() }).unwrap_or_default();
        self.brush = Some(Brush { chars, para, sticky });
    }

    /// Paints the picked-up formatting onto the selection (or the word clicked).
    pub fn apply_brush(&mut self) {
        let Some(b) = self.brush.clone() else { return };
        if !self.has_sel() {
            let (a, e) = self.word_at(self.caret);
            self.anchor = Pos { p: self.caret.p, ch: a };
            self.caret = Pos { p: self.caret.p, ch: e };
        }
        let (a, e) = self.sel();
        let whole = a.ch == 0 && e.ch >= self.para_len(e.p);
        if self.has_sel() {
            let f = b.chars.clone();
            self.format_chars(&move |c| {
                let link = c.link.take();
                *c = f.clone();
                c.link = link;
            });
        }
        if whole || a.p != e.p {
            let src = b.para;
            self.format_paras(&move |p| {
                p.style = src.style;
                p.align = src.align;
                p.indent = src.indent;
                p.first_line = src.first_line;
                p.space_before = src.space_before;
                p.space_after = src.space_after;
                p.line_height = src.line_height;
                p.shading = src.shading;
            });
        }
        if !b.sticky {
            self.brush = None;
        }
    }

    /// Applies a character change to the selection, or to the text typed next.
    pub fn format_chars(&mut self, f: &dyn Fn(&mut CharFmt)) {
        if !self.has_sel() {
            let mut fmt = self.caret_fmt();
            f(&mut fmt);
            self.pending = Some(fmt);
            return;
        }
        self.snapshot(EditKind::Other);
        let (a, b) = self.sel();
        for i in a.p..=b.p {
            let r = self.refs[i];
            if let Some(p) = para_mut(&mut self.doc, r) {
                let from = if i == a.p { a.ch } else { 0 };
                let to = if i == b.p { b.ch } else { p.len() };
                p.format_range(from, to, f);
            }
        }
        self.changed();
    }

    /// True if every selected character satisfies `pred` (or the caret format does).
    pub fn all_chars(&self, pred: &dyn Fn(&CharFmt) -> bool) -> bool {
        if !self.has_sel() {
            return pred(&self.caret_fmt());
        }
        let (a, b) = self.sel();
        (a.p..=b.p).all(|i| {
            let Some(p) = self.refs.get(i).and_then(|r| para(&self.doc, *r)) else { return true };
            let from = if i == a.p { a.ch } else { 0 };
            let to = if i == b.p { b.ch } else { p.len() };
            from >= to || p.range_all(from, to, pred)
        })
    }

    pub fn toggle(&mut self, get: fn(&CharFmt) -> bool, set: fn(&mut CharFmt, bool)) {
        let on = !self.all_chars(&|f| get(f));
        self.format_chars(&move |f| set(f, on));
    }

    pub fn format_paras(&mut self, f: &dyn Fn(&mut Paragraph)) {
        self.snapshot(EditKind::Other);
        for i in self.sel_paras() {
            let r = self.refs[i];
            if let Some(p) = para_mut(&mut self.doc, r) {
                f(p);
            }
        }
        self.changed();
    }

    pub fn set_style(&mut self, s: ParaStyle) {
        self.format_paras(&|p| {
            p.style = s;
            if s != ParaStyle::Normal {
                p.list = None;
            }
        });
    }

    pub fn toggle_list(&mut self, kind: ListKind) {
        let all = self.sel_paras().all(|i| self.refs.get(i).and_then(|r| para(&self.doc, *r)).map(|p| p.list.map(|l| l.kind) == Some(kind)).unwrap_or(false));
        self.format_paras(&|p| {
            if all {
                p.list = None;
            } else {
                let level = p.list.map(|l| l.level).unwrap_or(0);
                p.list = Some(ListInfo { kind, level });
                p.checked = None;
                if p.style.heading_level().is_some() || matches!(p.style, ParaStyle::Title | ParaStyle::Subtitle) {
                    p.style = ParaStyle::Normal;
                }
            }
        });
    }

    pub fn toggle_checklist(&mut self) {
        let all = self.sel_paras().all(|i| self.refs.get(i).and_then(|r| para(&self.doc, *r)).map(|p| p.checked.is_some()).unwrap_or(false));
        self.format_paras(&|p| {
            if all {
                p.checked = None;
            } else {
                p.checked = Some(false);
                p.list = None;
            }
        });
    }

    pub fn indent(&mut self, dir: i32) {
        self.format_paras(&|p| {
            if let Some(l) = &mut p.list {
                l.level = (l.level as i32 + dir).clamp(0, 8) as u8;
            } else {
                p.indent = (p.indent + 36.0 * dir as f32).clamp(0.0, 360.0);
            }
        });
    }

    pub fn clear_format(&mut self) {
        self.format_chars(&|f| *f = CharFmt { link: f.link.clone(), ..Default::default() });
    }

    // ----- blocks -----

    /// Inserts a block after the caret paragraph (splitting it when the caret is mid-text) and
    /// leaves the caret in the paragraph that follows.
    pub fn insert_block(&mut self, block: Block) {
        self.snapshot(EditKind::Other);
        self.delete_selection();
        let r = self.refs[self.caret.p];
        let b = match r {
            PRef::Block(b) => b,
            PRef::Cell { b, .. } => b,
        };
        let at = if matches!(r, PRef::Block(_)) {
            let len = self.para_len(self.caret.p);
            if self.caret.ch == 0 && len > 0 {
                b
            } else if self.caret.ch >= len {
                b + 1
            } else {
                self.split_here(false);
                b + 1
            }
        } else {
            b + 1
        };
        let empty_here = matches!(self.doc.blocks.get(b), Some(Block::Para(p)) if p.is_empty()) && matches!(r, PRef::Block(_));
        if empty_here && at == b + 1 {
            self.doc.blocks[b] = block;
            if !matches!(self.doc.blocks.get(b + 1), Some(Block::Para(_))) {
                self.doc.blocks.insert(b + 1, Block::Para(Paragraph::default()));
            }
        } else {
            self.doc.blocks.insert(at, block);
            if !matches!(self.doc.blocks.get(at + 1), Some(Block::Para(_))) {
                self.doc.blocks.insert(at + 1, Block::Para(Paragraph::default()));
            }
        }
        self.refs = refs(&self.doc);
        let target = self.doc.blocks.iter().enumerate().skip(at).find(|(_, b)| matches!(b, Block::Para(_))).map(|(i, _)| i).unwrap_or(0);
        if let Some(i) = self.refs.iter().position(|r| *r == PRef::Block(target)) {
            self.caret = Pos { p: i, ch: 0 };
            self.anchor = self.caret;
        }
        self.changed();
    }

    pub fn insert_table(&mut self, rows: usize, cols: usize, header: bool) {
        let mut t = Table::new(rows.max(1), cols.max(1));
        t.header = header;
        t.borders = true;
        self.insert_block(Block::Table(t));
        // put the caret in the first cell
        if let Some(i) = self.refs.iter().position(|r| matches!(r, PRef::Cell { r: 0, c: 0, p: 0, .. }) && r.block() + 1 == self.refs[self.caret.p].block()) {
            self.caret = Pos { p: i, ch: 0 };
            self.anchor = self.caret;
        }
    }

    pub fn insert_image(&mut self, data: Vec<u8>) {
        let w = self.doc.settings.page.content_width_pt();
        let img = Image::from_bytes(data, w);
        self.insert_block(Block::Image(img));
    }

    /// The table cell under the caret: (block, row, col).
    pub fn cur_cell(&self) -> Option<(usize, usize, usize)> {
        match self.cur_ref() {
            PRef::Cell { b, r, c, .. } => Some((b, r, c)),
            _ => None,
        }
    }

    pub fn table_op(&mut self, op: TableOp) {
        let Some((b, r, c)) = self.cur_cell() else { return };
        self.snapshot(EditKind::Other);
        let mut remove_table = false;
        if let Block::Table(t) = &mut self.doc.blocks[b] {
            let cols = t.cols();
            match op {
                TableOp::RowAbove | TableOp::RowBelow => {
                    let at = if op == TableOp::RowAbove { r } else { r + 1 };
                    t.rows.insert(at, (0..cols).map(|_| TableCell::default()).collect());
                }
                TableOp::ColLeft | TableOp::ColRight => {
                    let at = if op == TableOp::ColLeft { c } else { c + 1 };
                    for row in &mut t.rows {
                        let at = at.min(row.len());
                        row.insert(at, TableCell::default());
                    }
                    if t.col_widths.len() == cols {
                        let w = t.col_widths.get(c).copied().unwrap_or(72.0);
                        t.col_widths.insert(at.min(t.col_widths.len()), w);
                    }
                }
                TableOp::DeleteRow => {
                    if t.rows.len() <= 1 {
                        remove_table = true;
                    } else {
                        t.rows.remove(r);
                    }
                }
                TableOp::DeleteCol => {
                    if cols <= 1 {
                        remove_table = true;
                    } else {
                        for row in &mut t.rows {
                            if c < row.len() {
                                row.remove(c);
                            }
                        }
                        if c < t.col_widths.len() {
                            t.col_widths.remove(c);
                        }
                    }
                }
                TableOp::DeleteTable => remove_table = true,
                TableOp::ToggleHeader => t.header = !t.header,
                TableOp::ToggleBorders => t.borders = !t.borders,
            }
            t.normalize();
        }
        if remove_table {
            self.doc.blocks.remove(b);
            self.refs = refs(&self.doc);
            let target = self.refs.iter().position(|x| x.block() >= b).unwrap_or(self.refs.len().saturating_sub(1));
            self.caret = Pos { p: target, ch: 0 };
        } else {
            self.refs = refs(&self.doc);
            let want = match op {
                TableOp::RowBelow => (r + 1, c),
                TableOp::ColRight => (r, c + 1),
                TableOp::DeleteRow => (r.saturating_sub(1), c),
                TableOp::DeleteCol => (r, c.saturating_sub(1)),
                _ => (r, c),
            };
            if let Some(i) = self.refs.iter().position(|x| matches!(x, PRef::Cell { b: bb, r: rr, c: cc, p: 0 } if *bb == b && *rr == want.0 && *cc == want.1))
            {
                self.caret = Pos { p: i, ch: 0 };
            }
        }
        self.anchor = self.caret;
        self.changed();
    }

    /// Moves to the next (or previous) table cell; Tab in the last cell adds a row.
    pub fn tab_cell(&mut self, back: bool) -> bool {
        let Some((b, r, c)) = self.cur_cell() else { return false };
        let cells: Vec<usize> = self.refs.iter().enumerate().filter(|(_, x)| matches!(x, PRef::Cell { b: bb, p: 0, .. } if *bb == b)).map(|(i, _)| i).collect();
        let cur = self.refs.iter().position(|x| matches!(x, PRef::Cell { b: bb, r: rr, c: cc, p: 0 } if *bb == b && *rr == r && *cc == c)).unwrap_or(0);
        let k = cells.iter().position(|i| *i == cur).unwrap_or(0);
        if back {
            if k > 0 {
                self.caret = Pos { p: cells[k - 1], ch: 0 };
            }
        } else if k + 1 < cells.len() {
            self.caret = Pos { p: cells[k + 1], ch: 0 };
        } else {
            self.table_op(TableOp::RowBelow);
            let rows = match &self.doc.blocks[b] {
                Block::Table(t) => t.rows.len(),
                _ => 0,
            };
            if let Some(i) = self.refs.iter().position(|x| matches!(x, PRef::Cell { b: bb, r: rr, c: 0, p: 0 } if *bb == b && *rr == rows - 1)) {
                self.caret = Pos { p: i, ch: 0 };
            }
        }
        let len = self.para_len(self.caret.p);
        self.anchor = Pos { p: self.caret.p, ch: 0 };
        self.caret.ch = len;
        self.scroll_to_caret = true;
        true
    }

    // ----- clipboard -----

    pub fn copy(&mut self) -> Option<String> {
        if !self.has_sel() {
            return None;
        }
        let text = self.selected_text();
        self.rich_clip = Some((text.clone(), self.selected_paras()));
        Some(text)
    }

    pub fn cut(&mut self) -> Option<String> {
        let t = self.copy()?;
        self.snapshot(EditKind::Other);
        self.delete_selection();
        self.changed();
        Some(t)
    }

    pub fn paste(&mut self, text: &str) {
        let rich = self.rich_clip.as_ref().filter(|(t, _)| t.replace("\r\n", "\n") == text.replace("\r\n", "\n")).map(|(_, p)| p.clone());
        match rich {
            Some(paras) if !paras.is_empty() => {
                self.snapshot(EditKind::Other);
                self.delete_selection();
                let n = paras.len();
                for (i, p) in paras.into_iter().enumerate() {
                    let r = self.refs[self.caret.p];
                    if let Some(dst) = para_mut(&mut self.doc, r) {
                        if dst.is_empty() && i < n - 1 || (dst.is_empty() && n == 1 && p.style != ParaStyle::Normal) {
                            dst.style = p.style;
                            dst.list = p.list;
                            dst.align = p.align;
                        }
                        dst.insert_runs(self.caret.ch, &p.runs);
                    }
                    self.caret.ch += p.runs.iter().map(|r| r.text.chars().count()).sum::<usize>();
                    if i + 1 < n {
                        self.split_here(false);
                        if let Some(dst) = para_mut(&mut self.doc, self.refs[self.caret.p]) {
                            dst.style = ParaStyle::Normal;
                        }
                    }
                }
                self.anchor = self.caret;
                self.changed();
            }
            _ => self.type_text(text),
        }
    }

    // ----- find and replace -----

    fn matches(&self, i: usize) -> Vec<(usize, usize)> {
        let q = &self.find.query;
        if q.is_empty() {
            return vec![];
        }
        let Some(p) = self.refs.get(i).and_then(|r| para(&self.doc, *r)) else { return vec![] };
        let (hay, needle) = if self.find.match_case { (p.text(), q.clone()) } else { (p.text().to_lowercase(), q.to_lowercase()) };
        let mut out = Vec::new();
        let mut from = 0;
        while let Some(at) = hay[from..].find(&needle) {
            let b = from + at;
            let s = hay[..b].chars().count();
            out.push((s, s + needle.chars().count()));
            from = b + needle.len().max(1);
        }
        out
    }

    pub fn find_next(&mut self, back: bool) -> bool {
        let n = self.refs.len();
        if n == 0 || self.find.query.is_empty() {
            return false;
        }
        let (a, b) = self.sel();
        for step in 0..=n {
            let i = if back { (a.p + n * 2 - step) % n } else { (b.p + step) % n };
            let ms = self.matches(i);
            let hit = if back { ms.into_iter().rev().find(|(s, _)| step > 0 || *s < a.ch) } else { ms.into_iter().find(|(s, _)| step > 0 || *s >= b.ch) };
            if let Some((s, e)) = hit {
                self.anchor = Pos { p: i, ch: s };
                self.caret = Pos { p: i, ch: e };
                self.scroll_to_caret = true;
                self.find.message.clear();
                return true;
            }
        }
        self.find.message = "Not found".into();
        false
    }

    pub fn replace_one(&mut self) {
        let sel = self.selected_text();
        let eq = if self.find.match_case { sel == self.find.query } else { sel.to_lowercase() == self.find.query.to_lowercase() };
        if self.has_sel() && eq {
            let r = self.find.replace.clone();
            self.snapshot(EditKind::Other);
            self.insert_text_raw(&r);
            self.changed();
        }
        self.find_next(false);
    }

    pub fn replace_all(&mut self) -> usize {
        if self.find.query.is_empty() {
            return 0;
        }
        self.snapshot(EditKind::Other);
        let mut count = 0;
        let with = self.find.replace.clone();
        for i in 0..self.refs.len() {
            let ms = self.matches(i);
            let r = self.refs[i];
            if let Some(p) = para_mut(&mut self.doc, r) {
                for (s, e) in ms.into_iter().rev() {
                    let f = p.fmt_at(s + 1);
                    p.delete(s, e);
                    p.insert(s, &with, &f);
                    count += 1;
                }
            }
        }
        self.find.message = format!("Replaced {count}");
        self.changed();
        count
    }

    pub fn go_to_block(&mut self, b: usize) {
        if let Some(i) = self.refs.iter().position(|r| r.block() >= b) {
            self.caret = Pos { p: i, ch: 0 };
            self.anchor = self.caret;
            self.scroll_to_caret = true;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TableOp {
    RowAbove,
    RowBelow,
    ColLeft,
    ColRight,
    DeleteRow,
    DeleteCol,
    DeleteTable,
    ToggleHeader,
    ToggleBorders,
}
