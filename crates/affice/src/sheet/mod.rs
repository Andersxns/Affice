//! The spreadsheet editor: selection, cell editing and workbook operations. Drawing lives in `view`.

pub mod filter;
mod ribbon;
pub mod view;

use affice_sheets::engine::refshift::Axis;
use affice_sheets::model::{Chart, ChartKind, HAlign, Style, DEFAULT_COL_W, DEFAULT_ROW_H};
use affice_sheets::ops::{self, Clip, FindOptions, PasteMode};
use affice_sheets::{CellAddr, Range, Workbook};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

pub const MAX_ROWS: u32 = 1_048_576;
pub const MAX_COLS: u32 = 16_384;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditFrom {
    Cell,
    Bar,
}

pub struct Edit {
    pub at: CellAddr,
    pub sheet: usize,
    pub text: String,
    pub from: EditFrom,
    /// Started by typing (arrow keys then commit and move, as in other spreadsheets).
    pub typed: bool,
    pub focus: bool,
}

#[derive(Default)]
pub struct Find {
    pub open: bool,
    pub query: String,
    pub replace: String,
    pub opts: FindOptions,
    pub message: String,
    pub focus: bool,
}

pub enum Dialog {
    None,
    RenameSheet(usize, String),
    Size { cols: bool, value: f32 },
    Sort { col: u32, desc: bool, header: bool },
    Chart { idx: Option<usize>, kind: ChartKind, title: String, source: String, rows: bool },
    Cond { range: String, rule: usize, a: String, b: String, fill: Option<affice_core::Color> },
    Functions(String),
    Note(String),
    GoTo(String),
    TextToColumns(SplitOpts),
}

/// Text to Columns: which delimiters to split at.
#[derive(Clone)]
pub struct SplitOpts {
    pub tab: bool,
    pub comma: bool,
    pub semicolon: bool,
    pub space: bool,
    pub other: String,
    pub merge: bool,
}

impl Default for SplitOpts {
    fn default() -> Self {
        SplitOpts { tab: true, comma: true, semicolon: false, space: false, other: String::new(), merge: false }
    }
}

impl SplitOpts {
    pub fn delims(&self) -> Vec<char> {
        let mut d = vec![];
        for (on, c) in [(self.tab, '\t'), (self.comma, ','), (self.semicolon, ';'), (self.space, ' ')] {
            if on {
                d.push(c);
            }
        }
        d.extend(self.other.chars().take(1));
        d
    }
}

/// Positions along one axis, given a default size, overrides and hidden indices (all at zoom 1).
pub struct AxisSizes<'a> {
    pub def: f32,
    pub sizes: &'a BTreeMap<u32, f32>,
    pub hidden: &'a BTreeSet<u32>,
}

impl AxisSizes<'_> {
    pub fn size(&self, i: u32) -> f32 {
        if self.hidden.contains(&i) {
            0.0
        } else {
            self.sizes.get(&i).copied().unwrap_or(self.def)
        }
    }
    /// Offset of the start of index `i`.
    pub fn pos(&self, i: u32) -> f32 {
        let mut p = i as f32 * self.def;
        for (k, v) in self.sizes.range(..i) {
            if !self.hidden.contains(k) {
                p += v - self.def;
            }
        }
        p -= self.hidden.range(..i).count() as f32 * self.def;
        p
    }
    /// Index whose span contains offset `x`.
    pub fn at(&self, x: f32, max: u32) -> u32 {
        if x <= 0.0 {
            return 0;
        }
        let (mut lo, mut hi) = (0u32, max);
        while lo + 1 < hi {
            let mid = (lo + hi) / 2;
            if self.pos(mid) <= x {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo
    }
}

pub struct SheetTab {
    pub wb: Workbook,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub cur: CellAddr,
    pub anchor: CellAddr,
    /// Row and column where a run of Tab presses began, so Enter can return to that column.
    pub tab_start: Option<(u32, u32)>,
    pub edit: Option<Edit>,
    undo: Vec<Workbook>,
    redo: Vec<Workbook>,
    pub clip: Option<(String, Clip, Range, bool)>,
    pub find: Find,
    pub dialog: Dialog,
    pub selected_chart: Option<usize>,
    /// Format Painter: the styles picked up (row by row) and whether it stays on.
    pub brush: Option<(Vec<Vec<Style>>, bool)>,
    /// Formulas tab > Show Formulas (Ctrl+`).
    pub show_formulas: bool,
    pub filter_menu: Option<filter::FilterMenu>,
    pub zoom: f32,
    pub focus_next: bool,
    pub scroll_to_cur: bool,
    pub extent: (u32, u32),
    pub message: String,
    pub drag: view::Drag,
    pub fill_target: Option<Range>,
}

impl SheetTab {
    pub fn new(mut wb: Workbook, path: Option<PathBuf>) -> SheetTab {
        if wb.sheets.is_empty() {
            wb.add_sheet(None);
        }
        wb.active = wb.active.min(wb.sheets.len() - 1);
        let report = affice_sheets::recalc(&mut wb);
        SheetTab {
            wb,
            path,
            dirty: false,
            cur: CellAddr::new(0, 0),
            anchor: CellAddr::new(0, 0),
            tab_start: None,
            edit: None,
            undo: vec![],
            redo: vec![],
            clip: None,
            find: Find::default(),
            dialog: Dialog::None,
            selected_chart: None,
            brush: None,
            show_formulas: false,
            filter_menu: None,
            zoom: 1.0,
            focus_next: true,
            scroll_to_cur: false,
            extent: (200, 40),
            message: if report.circular { "Circular reference".into() } else { String::new() },
            drag: view::Drag::None,
            fill_target: None,
        }
    }

    pub fn title(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Untitled spreadsheet".into())
    }

    pub fn s(&self) -> usize {
        self.wb.active
    }

    pub fn sel(&self) -> Range {
        Range::from_corners(self.cur, self.anchor)
    }

    pub fn cols_axis(&self) -> AxisSizes<'_> {
        let sh = &self.wb.sheets[self.s()];
        AxisSizes { def: DEFAULT_COL_W, sizes: &sh.col_widths, hidden: &sh.hidden_cols }
    }
    pub fn rows_axis(&self) -> AxisSizes<'_> {
        let sh = &self.wb.sheets[self.s()];
        AxisSizes { def: DEFAULT_ROW_H, sizes: &sh.row_heights, hidden: &sh.hidden_rows }
    }

    // ----- undo -----

    pub fn snapshot(&mut self) {
        self.undo.push(self.wb.clone());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn changed(&mut self) {
        let r = affice_sheets::recalc(&mut self.wb);
        self.message = if r.circular { "Circular reference".into() } else { String::new() };
        self.dirty = true;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(w) = self.undo.pop() {
            let cur = std::mem::replace(&mut self.wb, w);
            self.redo.push(cur);
            self.after_history();
        }
    }
    pub fn redo(&mut self) {
        if let Some(w) = self.redo.pop() {
            let cur = std::mem::replace(&mut self.wb, w);
            self.undo.push(cur);
            self.after_history();
        }
    }
    fn after_history(&mut self) {
        self.wb.active = self.wb.active.min(self.wb.sheets.len() - 1);
        self.edit = None;
        self.selected_chart = None;
        self.changed();
    }

    // ----- editing -----

    pub fn begin_edit(&mut self, initial: Option<String>, from: EditFrom) {
        let at = self.cur;
        let text = match &initial {
            Some(t) => t.clone(),
            None => self.wb.input_text(self.s(), at),
        };
        self.edit = Some(Edit { at, sheet: self.s(), text, from, typed: initial.is_some(), focus: true });
    }

    /// Writes the editor's text into its cell. Returns false if nothing was being edited.
    pub fn commit_edit(&mut self) -> bool {
        let Some(e) = self.edit.take() else { return false };
        let old = self.wb.input_text(e.sheet, e.at);
        if old != e.text {
            self.snapshot();
            let mut text = e.text.clone();
            // close unbalanced parentheses in formulas
            if text.starts_with('=') {
                let open = text.matches('(').count();
                let close = text.matches(')').count();
                for _ in close..open {
                    text.push(')');
                }
            }
            self.wb.set_input(e.sheet, e.at, &text);
            self.changed();
        }
        true
    }

    pub fn cancel_edit(&mut self) {
        self.edit = None;
    }

    /// Enter or Tab after a cell: Tab moves across, and Enter goes down to the column the row's Tab run started in.
    pub fn step(&mut self, enter: bool, shift: bool) {
        if enter {
            let start = self.tab_start.take().filter(|&(r, _)| r == self.cur.row && !shift);
            self.move_cur(if shift { -1 } else { 1 }, 0, false);
            if let Some((_, c)) = start {
                self.cur.col = c;
                self.anchor = self.cur;
            }
        } else {
            if self.tab_start.map(|(r, _)| r) != Some(self.cur.row) {
                self.tab_start = Some((self.cur.row, self.cur.col));
            }
            self.move_cur(0, if shift { -1 } else { 1 }, false);
        }
    }

    pub fn move_cur(&mut self, dr: i64, dc: i64, extend: bool) {
        let r = (self.cur.row as i64 + dr).clamp(0, MAX_ROWS as i64 - 1) as u32;
        let c = (self.cur.col as i64 + dc).clamp(0, MAX_COLS as i64 - 1) as u32;
        let mut r = r;
        let mut c = c;
        // skip hidden rows/columns
        let sh = &self.wb.sheets[self.s()];
        while sh.hidden_rows.contains(&r) && dr != 0 && r > 0 && r < MAX_ROWS - 1 {
            r = (r as i64 + dr.signum()) as u32;
        }
        while sh.hidden_cols.contains(&c) && dc != 0 && c > 0 && c < MAX_COLS - 1 {
            c = (c as i64 + dc.signum()) as u32;
        }
        self.cur = CellAddr::new(r, c);
        // moving out of a merged cell skips past it
        if !extend {
            if let Some(m) = sh.merge_at(self.cur) {
                if dr > 0 && self.cur.row > m.r1 {
                    self.cur.row = (m.r2 + 1).min(MAX_ROWS - 1);
                } else if dc > 0 && self.cur.col > m.c1 {
                    self.cur.col = (m.c2 + 1).min(MAX_COLS - 1);
                } else {
                    self.cur = m.start();
                }
            }
            self.anchor = self.cur;
        }
        self.scroll_to_cur = true;
    }

    /// Ctrl+Arrow: jump to the edge of the current block of data.
    pub fn jump(&mut self, dr: i64, dc: i64, extend: bool) {
        let s = self.s();
        let sh = &self.wb.sheets[s];
        let filled = |a: CellAddr| !sh.value(a).is_empty();
        let mut a = self.cur;
        let step = |a: CellAddr| -> Option<CellAddr> {
            let r = a.row as i64 + dr;
            let c = a.col as i64 + dc;
            if r < 0 || c < 0 || r >= MAX_ROWS as i64 || c >= MAX_COLS as i64 {
                None
            } else {
                Some(CellAddr::new(r as u32, c as u32))
            }
        };
        let bound = sh.used_bounds().unwrap_or((0, 0));
        if let Some(n) = step(a) {
            if filled(a) && filled(n) {
                a = n;
                while let Some(n) = step(a) {
                    if !filled(n) {
                        break;
                    }
                    a = n;
                }
            } else {
                a = n;
                while !filled(a) {
                    match step(a) {
                        Some(n) if (n.row <= bound.0 + 1 || dr <= 0) && (n.col <= bound.1 + 1 || dc <= 0) => a = n,
                        _ => break,
                    }
                }
            }
        }
        self.cur = a;
        if !extend {
            self.anchor = a;
        }
        self.scroll_to_cur = true;
    }

    pub fn select_all(&mut self) {
        let s = self.s();
        let region = ops::current_region(&self.wb, s, self.cur);
        let sel = self.sel();
        if region.is_single() || sel == region {
            self.anchor = CellAddr::new(0, 0);
            self.cur = CellAddr::new(MAX_ROWS - 1, MAX_COLS - 1);
        } else {
            self.anchor = region.start();
            self.cur = CellAddr::new(region.r2, region.c2);
        }
    }

    /// The selection clipped to the used area (for operations that walk every cell).
    pub fn sel_used(&self) -> Range {
        let r = self.sel();
        let (mr, mc) = self.wb.sheets[self.s()].used_bounds().unwrap_or((0, 0));
        Range::new(r.r1, r.c1, r.r2.min(mr.max(r.r1)), r.c2.min(mc.max(r.c1)))
    }

    pub fn style_sel(&mut self, f: impl Fn(&mut Style)) {
        self.snapshot();
        let s = self.s();
        let r = self.sel();
        let r = if r.rows() > 5000 || r.cols() > 500 { self.sel_used() } else { r };
        ops::apply_style(&mut self.wb, s, r, f);
        self.dirty = true;
    }

    /// Format Painter button: picks up the selection's formatting, or puts the brush down.
    pub fn pick_brush(&mut self, sticky: bool) {
        if self.brush.as_ref().is_some_and(|b| b.1 == sticky || !sticky) {
            self.brush = None;
            return;
        }
        let s = self.s();
        let r = self.sel();
        let (rows, cols) = (r.rows().min(500), r.cols().min(100));
        let grid = (0..rows).map(|i| (0..cols).map(|j| self.wb.cell_style(s, CellAddr::new(r.r1 + i, r.c1 + j)).clone()).collect()).collect();
        self.brush = Some((grid, sticky));
    }

    /// Paints the picked-up formatting over the selection, repeating it to fill a larger selection.
    pub fn apply_brush(&mut self) {
        let Some((grid, sticky)) = self.brush.clone() else { return };
        let (gr, gc) = (grid.len() as u32, grid.first().map_or(0, |r| r.len()) as u32);
        if gr == 0 || gc == 0 {
            return;
        }
        let sel = self.sel();
        let target = if sel.is_single() { Range::new(sel.r1, sel.c1, sel.r1 + gr - 1, sel.c1 + gc - 1) } else { sel };
        let target = Range::new(target.r1, target.c1, target.r2.min(target.r1 + 4999), target.c2.min(target.c1 + 499));
        self.snapshot();
        let s = self.s();
        for r in target.r1..=target.r2 {
            for c in target.c1..=target.c2 {
                let st = grid[((r - target.r1) % gr) as usize][((c - target.c1) % gc) as usize].clone();
                ops::apply_style(&mut self.wb, s, Range::new(r, c, r, c), move |x| *x = st.clone());
            }
        }
        self.anchor = target.start();
        self.cur = CellAddr::new(target.r2, target.c2);
        self.dirty = true;
        self.changed();
        if !sticky {
            self.brush = None;
        }
    }

    pub fn cur_style(&self) -> Style {
        self.wb.cell_style(self.s(), self.cur).clone()
    }

    pub fn clear(&mut self, all: bool) {
        self.snapshot();
        let s = self.s();
        let r = self.sel_used();
        ops::clear(&mut self.wb, s, r, all);
        self.changed();
    }

    pub fn copy(&mut self, cut: bool) -> String {
        let s = self.s();
        let r = self.sel_used();
        let clip = ops::copy(&self.wb, s, r);
        let tsv = ops::to_tsv(&self.wb, s, r);
        self.clip = Some((tsv.clone(), clip, r, cut));
        tsv
    }

    pub fn paste(&mut self, text: &str, mode: PasteMode) {
        self.snapshot();
        let s = self.s();
        let internal = self
            .clip
            .as_ref()
            .filter(|(t, ..)| t.replace("\r\n", "\n").trim_end() == text.replace("\r\n", "\n").trim_end())
            .map(|(_, c, r, cut)| (c.clone(), *r, *cut));
        let target = self.sel();
        let dest = match internal {
            Some((clip, src, cut)) => {
                let d = ops::paste(&mut self.wb, s, target, &clip, mode);
                if cut && src != d {
                    // clear what was cut, except where it was pasted
                    for a in src.cells().collect::<Vec<_>>() {
                        if !d.contains(a) {
                            ops::clear(&mut self.wb, s, Range::cell(a), true);
                        }
                    }
                    self.clip = None;
                }
                d
            }
            None => ops::paste_text(&mut self.wb, s, target.start(), text),
        };
        self.anchor = dest.start();
        self.cur = CellAddr::new(dest.r2, dest.c2);
        self.changed();
    }

    pub fn insert(&mut self, axis: Axis, after: bool) {
        self.snapshot();
        let r = self.sel();
        let s = self.s();
        let (at, n) = match axis {
            Axis::Row => (if after { r.r2 + 1 } else { r.r1 }, r.rows()),
            Axis::Col => (if after { r.c2 + 1 } else { r.c1 }, r.cols()),
        };
        ops::change_structure(&mut self.wb, s, axis, at, n.min(1000) as i64);
        self.changed();
    }

    pub fn delete(&mut self, axis: Axis) {
        self.snapshot();
        let r = self.sel();
        let s = self.s();
        let (at, n) = match axis {
            Axis::Row => (r.r1, r.rows()),
            Axis::Col => (r.c1, r.cols()),
        };
        ops::change_structure(&mut self.wb, s, axis, at, -(n as i64));
        self.anchor = r.start();
        self.cur = r.start();
        self.changed();
    }

    pub fn autosum(&mut self, func: &str) {
        let s = self.s();
        let sh = &self.wb.sheets[s];
        let sel = self.sel();
        if !sel.is_single() {
            // put totals under each selected column
            self.snapshot();
            let row = sel.r2 + 1;
            for c in sel.c1..=sel.c2 {
                let f = format!("={func}({})", Range::new(sel.r1, c, sel.r2, c).a1());
                self.wb.set_input(s, CellAddr::new(row, c), &f);
            }
            self.changed();
            return;
        }
        // look up for a run of numbers, then left
        let a = self.cur;
        let num = |r: u32, c: u32| sh.value(CellAddr::new(r, c)).as_num().is_some();
        let mut r1 = a.row;
        while r1 > 0 && num(r1 - 1, a.col) {
            r1 -= 1;
        }
        let range = if r1 < a.row {
            Range::new(r1, a.col, a.row - 1, a.col)
        } else {
            let mut c1 = a.col;
            while c1 > 0 && num(a.row, c1 - 1) {
                c1 -= 1;
            }
            if c1 < a.col {
                Range::new(a.row, c1, a.row, a.col - 1)
            } else {
                self.begin_edit(Some(format!("={func}(")), EditFrom::Cell);
                return;
            }
        };
        self.begin_edit(Some(format!("={func}({})", range.a1())), EditFrom::Cell);
    }

    pub fn sort_sel(&mut self, desc: bool) {
        let s = self.s();
        let mut r = self.sel_used();
        if r.is_single() {
            r = ops::current_region(&self.wb, s, self.cur);
        }
        let header = self.looks_like_header(r);
        self.snapshot();
        let col = self.cur.col.clamp(r.c1, r.c2);
        ops::sort(&mut self.wb, s, r, &[(col, desc)], header);
        self.changed();
    }

    pub fn looks_like_header(&self, r: Range) -> bool {
        if r.rows() < 2 {
            return false;
        }
        let sh = &self.wb.sheets[self.s()];
        let text_top = (r.c1..=r.c2).all(|c| matches!(sh.value(CellAddr::new(r.r1, c)), affice_sheets::CellValue::Text(_) | affice_sheets::CellValue::Empty));
        let num_below = (r.c1..=r.c2).any(|c| sh.value(CellAddr::new(r.r1 + 1, c)).as_num().is_some());
        text_top && (num_below || self.wb.cell_style(self.s(), r.start()).bold)
    }

    pub fn merge(&mut self) {
        let s = self.s();
        let r = self.sel();
        self.snapshot();
        let sh = &mut self.wb.sheets[s];
        let existing: Vec<Range> = sh.merges.iter().copied().filter(|m| m.intersects(&r)).collect();
        if !existing.is_empty() {
            sh.merges.retain(|m| !m.intersects(&r));
        } else if !r.is_single() && r.rows() * r.cols() < 100_000 {
            // keep the top-left value only
            for a in r.cells().collect::<Vec<_>>() {
                if a != r.start() {
                    if let Some(c) = sh.cells.get_mut(&a) {
                        c.value = Default::default();
                        c.formula = None;
                    }
                }
            }
            sh.merges.push(r);
            self.anchor = r.start();
            self.cur = CellAddr::new(r.r2, r.c2);
            ops::apply_style(&mut self.wb, s, Range::cell(r.start()), |st| {
                if st.h_align == HAlign::General {
                    st.h_align = HAlign::Center
                }
            });
        }
        self.changed();
    }

    pub fn number_format(&mut self, code: &str) {
        let c = code.to_string();
        self.style_sel(move |s| s.num_fmt = if c == "General" { None } else { Some(c.clone()) });
    }

    pub fn decimals(&mut self, delta: i32) {
        let cur = self.cur_style().num_fmt().to_string();
        let v = self.wb.sheets[self.s()].value(self.cur).as_num();
        let base = if cur == "General" {
            let d = v
                .map(|n| {
                    let s = format!("{}", n);
                    s.split('.').nth(1).map(|f| f.len()).unwrap_or(0)
                })
                .unwrap_or(0);
            if d == 0 {
                "0".to_string()
            } else {
                format!("0.{}", "0".repeat(d))
            }
        } else {
            cur
        };
        let new = adjust_decimals(&base, delta);
        self.number_format(&new);
    }

    pub fn freeze(&mut self, rows: u32, cols: u32) {
        self.snapshot();
        let s = self.s();
        self.wb.sheets[s].freeze = (rows, cols);
        self.dirty = true;
    }

    pub fn hide(&mut self, cols: bool, hide: bool) {
        self.snapshot();
        let r = self.sel();
        let s = self.s();
        let sh = &mut self.wb.sheets[s];
        if cols {
            for c in r.c1..=r.c2.min(r.c1 + 2000) {
                if hide {
                    sh.hidden_cols.insert(c);
                } else {
                    sh.hidden_cols.remove(&c);
                }
            }
            if !hide && r.is_single() {
                sh.hidden_cols.clear();
            }
        } else {
            for rr in r.r1..=r.r2.min(r.r1 + 100_000) {
                if hide {
                    sh.hidden_rows.insert(rr);
                } else {
                    sh.hidden_rows.remove(&rr);
                }
            }
            if !hide && r.is_single() {
                sh.hidden_rows.clear();
            }
        }
        self.dirty = true;
    }

    pub fn set_sizes(&mut self, cols: bool, v: f32) {
        self.snapshot();
        let r = self.sel();
        let s = self.s();
        let sh = &mut self.wb.sheets[s];
        if cols {
            for c in r.c1..=r.c2.min(r.c1 + 2000) {
                sh.col_widths.insert(c, v);
            }
        } else {
            for rr in r.r1..=r.r2.min(r.r1 + 100_000) {
                sh.row_heights.insert(rr, v);
            }
        }
        self.dirty = true;
    }

    pub fn add_chart(&mut self, kind: ChartKind, source: Range, title: String, rows: bool) {
        self.snapshot();
        let s = self.s();
        let cx = self.cols_axis().pos(source.c2 + 1) + 16.0;
        let cy = self.rows_axis().pos(source.r1);
        self.wb.sheets[s].charts.push(Chart { kind, source, title, x: cx, y: cy, w: 420.0, h: 260.0, series_in_rows: rows });
        self.selected_chart = Some(self.wb.sheets[s].charts.len() - 1);
        self.dirty = true;
    }

    pub fn find_next(&mut self, back: bool) {
        let s = self.s();
        let hits = ops::find_all(&self.wb, s, &self.find.query, &self.find.opts);
        if hits.is_empty() {
            self.find.message = "Not found".into();
            return;
        }
        let key = |(sh, a): &(usize, CellAddr)| (*sh, a.row, a.col);
        let cur = (s, self.cur.row, self.cur.col);
        let pick = if back { hits.iter().rev().find(|h| key(h) < cur).or(hits.last()) } else { hits.iter().find(|h| key(h) > cur).or(hits.first()) };
        if let Some((sh, a)) = pick {
            self.wb.active = *sh;
            self.cur = *a;
            self.anchor = *a;
            self.scroll_to_cur = true;
            self.find.message = format!("{} matches", hits.len());
        }
    }

    pub fn replace_all(&mut self) {
        self.snapshot();
        let s = self.s();
        let n = ops::replace_all(&mut self.wb, s, &self.find.query, &self.find.replace, &self.find.opts);
        self.find.message = format!("Replaced {n}");
        self.changed();
    }

    pub fn add_sheet(&mut self) {
        self.snapshot();
        let i = self.wb.add_sheet(None);
        self.wb.active = i;
        self.cur = CellAddr::new(0, 0);
        self.anchor = self.cur;
        self.dirty = true;
    }

    pub fn switch_sheet(&mut self, i: usize) {
        self.commit_edit();
        if i < self.wb.sheets.len() {
            self.wb.active = i;
            self.cur = CellAddr::new(0, 0);
            self.anchor = self.cur;
            self.selected_chart = None;
        }
    }
}

/// Adds or removes decimal places in a number format code.
pub fn adjust_decimals(code: &str, delta: i32) -> String {
    let section = code.split(';').next().unwrap_or(code);
    let (int_part, rest) = match section.find('.') {
        Some(i) => (&section[..i], &section[i + 1..]),
        None => {
            let end = section.rfind(['0', '#']).map(|i| i + 1).unwrap_or(section.len());
            (&section[..end], &section[end..])
        }
    };
    let zeros = rest.chars().take_while(|c| *c == '0').count();
    let suffix: String = rest.chars().skip(zeros).collect();
    let n = (zeros as i32 + delta).clamp(0, 10) as usize;
    if n == 0 {
        format!("{int_part}{suffix}")
    } else {
        format!("{int_part}.{}{suffix}", "0".repeat(n))
    }
}
