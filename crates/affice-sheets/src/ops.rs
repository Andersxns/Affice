//! Editing operations on a workbook: structure changes, sorting, fill, clipboard, find and replace.

use crate::engine::address::{CellAddr, Range};
use crate::engine::refshift::{self, Axis};
use crate::engine::value::CellValue;
use crate::model::{Cell, Style, Workbook};
use std::collections::{BTreeMap, BTreeSet, HashMap};

fn shift_map<T: Clone>(m: &BTreeMap<u32, T>, at: u32, count: i64) -> BTreeMap<u32, T> {
    let mut out = BTreeMap::new();
    for (k, v) in m {
        let k = *k as i64;
        if count < 0 && k >= at as i64 && k < at as i64 - count {
            continue;
        }
        let nk = if k >= at as i64 { k + count } else { k };
        out.insert(nk as u32, v.clone());
    }
    out
}

fn shift_set(m: &BTreeSet<u32>, at: u32, count: i64) -> BTreeSet<u32> {
    let mut out = BTreeSet::new();
    for k in m {
        let k = *k as i64;
        if count < 0 && k >= at as i64 && k < at as i64 - count {
            continue;
        }
        out.insert((if k >= at as i64 { k + count } else { k }) as u32);
    }
    out
}

fn shift_range(r: Range, axis: Axis, at: u32, count: i64) -> Option<Range> {
    let (a, b) = if axis == Axis::Row { (r.r1 as i64, r.r2 as i64) } else { (r.c1 as i64, r.c2 as i64) };
    let at = at as i64;
    let (na, nb) = if count > 0 {
        (if a >= at { a + count } else { a }, if b >= at { b + count } else { b })
    } else {
        let end = at - count;
        if a >= at && b < end {
            return None;
        }
        (
            if a >= end {
                a + count
            } else if a >= at {
                at
            } else {
                a
            },
            if b >= end {
                b + count
            } else if b >= at {
                at - 1
            } else {
                b
            },
        )
    };
    if nb < na {
        return None;
    }
    Some(if axis == Axis::Row { Range::new(na as u32, r.c1, nb as u32, r.c2) } else { Range::new(r.r1, na as u32, r.r2, nb as u32) })
}

/// Inserts (`count > 0`) or deletes (`count < 0`) rows or columns starting at `at`.
pub fn change_structure(wb: &mut Workbook, sheet: usize, axis: Axis, at: u32, count: i64) {
    let target = wb.sheets[sheet].name.clone();
    // move the cells of the edited sheet
    {
        let s = &mut wb.sheets[sheet];
        let old = std::mem::take(&mut s.cells);
        for (a, c) in old {
            let k = if axis == Axis::Row { a.row } else { a.col } as i64;
            if count < 0 && k >= at as i64 && k < at as i64 - count {
                continue;
            }
            let nk = if k >= at as i64 { (k + count) as u32 } else { k as u32 };
            let na = if axis == Axis::Row { CellAddr::new(nk, a.col) } else { CellAddr::new(a.row, nk) };
            s.cells.insert(na, c);
        }
        if axis == Axis::Row {
            s.row_heights = shift_map(&s.row_heights, at, count);
            s.hidden_rows = shift_set(&s.hidden_rows, at, count);
        } else {
            s.col_widths = shift_map(&s.col_widths, at, count);
            s.hidden_cols = shift_set(&s.hidden_cols, at, count);
        }
        s.merges = s.merges.iter().filter_map(|m| shift_range(*m, axis, at, count)).filter(|m| !m.is_single()).collect();
        for c in s.cond_formats.iter_mut() {
            if let Some(r) = shift_range(c.range, axis, at, count) {
                c.range = r;
            }
        }
        for ch in s.charts.iter_mut() {
            if let Some(r) = shift_range(ch.source, axis, at, count) {
                ch.source = r;
            }
        }
    }
    // rewrite formulas everywhere
    for s in wb.sheets.iter_mut() {
        let own = s.name.clone();
        for c in s.cells.values_mut() {
            if let Some(f) = &c.formula {
                c.formula = Some(refshift::adjust_structure(f, &own, &target, axis, at, count));
            }
        }
    }
    for n in wb.names.iter_mut() {
        n.formula = refshift::adjust_structure(&n.formula, "\u{0}", &target, axis, at, count);
    }
}

pub fn rename_sheet(wb: &mut Workbook, sheet: usize, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 31 || name.contains(['[', ']', ':', '*', '?', '/', '\\']) {
        return Err("Sheet names can't be empty, longer than 31 characters or contain [ ] : * ? / \\".into());
    }
    if wb.sheet_index(name).is_some_and(|i| i != sheet) {
        return Err(format!("There is already a sheet called \"{name}\"."));
    }
    let old = wb.sheets[sheet].name.clone();
    for s in wb.sheets.iter_mut() {
        for c in s.cells.values_mut() {
            if let Some(f) = &c.formula {
                c.formula = Some(refshift::rename_sheet(f, &old, name));
            }
        }
    }
    for n in wb.names.iter_mut() {
        n.formula = refshift::rename_sheet(&n.formula, &old, name);
    }
    wb.sheets[sheet].name = name.to_string();
    Ok(())
}

pub fn delete_sheet(wb: &mut Workbook, sheet: usize) {
    if wb.sheets.len() <= 1 {
        return;
    }
    let name = wb.sheets.remove(sheet).name;
    for s in wb.sheets.iter_mut() {
        for c in s.cells.values_mut() {
            if let Some(f) = &c.formula {
                c.formula = Some(refshift::delete_sheet(f, &name));
            }
        }
    }
    wb.active = wb.active.min(wb.sheets.len() - 1);
}

pub fn duplicate_sheet(wb: &mut Workbook, sheet: usize) -> usize {
    let mut copy = wb.sheets[sheet].clone();
    let base = copy.name.clone();
    let mut i = 2;
    copy.name = loop {
        let n = format!("{base} ({i})");
        if wb.sheet_index(&n).is_none() {
            break n;
        }
        i += 1;
    };
    wb.sheets.insert(sheet + 1, copy);
    sheet + 1
}

/// Applies a change to the style of every cell in a range.
pub fn apply_style(wb: &mut Workbook, sheet: usize, range: Range, f: impl Fn(&mut Style)) {
    let mut cache: HashMap<u32, u32> = HashMap::new();
    for a in range.cells() {
        let old = wb.sheets[sheet].cells.get(&a).map(|c| c.style).unwrap_or(0);
        let new = match cache.get(&old) {
            Some(n) => *n,
            None => {
                let mut st = wb.style(old).clone();
                f(&mut st);
                let id = wb.intern_style(st);
                cache.insert(old, id);
                id
            }
        };
        if new != old {
            wb.sheets[sheet].cells.entry(a).or_default().style = new;
        }
        if wb.sheets[sheet].cells.get(&a).is_some_and(|c| c.is_unused()) {
            wb.sheets[sheet].cells.remove(&a);
        }
    }
}

/// Clears values (and formats when `all`).
pub fn clear(wb: &mut Workbook, sheet: usize, range: Range, all: bool) {
    let s = &mut wb.sheets[sheet];
    // iterate over existing cells only, ranges can be whole columns
    let keys: Vec<CellAddr> = s.cells.keys().copied().filter(|a| range.contains(*a)).collect();
    for a in keys {
        if all {
            s.cells.remove(&a);
        } else if let Some(c) = s.cells.get_mut(&a) {
            c.value = CellValue::Empty;
            c.formula = None;
            if c.is_unused() {
                s.cells.remove(&a);
            }
        }
    }
}

/// Cells copied to the clipboard, relative to the top-left of the copied range.
#[derive(Clone, Debug)]
pub struct Clip {
    pub rows: u32,
    pub cols: u32,
    pub cells: Vec<(u32, u32, Cell, Style)>,
    pub origin: CellAddr,
}

pub fn copy(wb: &Workbook, sheet: usize, range: Range) -> Clip {
    let s = &wb.sheets[sheet];
    let mut cells = Vec::new();
    for (a, c) in &s.cells {
        if range.contains(*a) {
            cells.push((a.row - range.r1, a.col - range.c1, c.clone(), wb.style(c.style).clone()));
        }
    }
    // spilled values copy as plain values
    for (a, v) in &s.spill {
        if range.contains(*a) && !s.cells.contains_key(a) {
            cells.push((a.row - range.r1, a.col - range.c1, Cell { value: v.clone(), ..Default::default() }, Style::default()));
        }
    }
    Clip { rows: range.rows(), cols: range.cols(), cells, origin: range.start() }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PasteMode {
    All,
    Values,
    Formats,
}

/// Pastes a clip at `at`, tiling it to fill `target` when the target is a multiple of the clip.
pub fn paste(wb: &mut Workbook, sheet: usize, target: Range, clip: &Clip, mode: PasteMode) -> Range {
    let tile_r = if target.rows() > clip.rows && target.rows() % clip.rows == 0 { target.rows() / clip.rows } else { 1 };
    let tile_c = if target.cols() > clip.cols && target.cols() % clip.cols == 0 { target.cols() / clip.cols } else { 1 };
    let full = Range::new(target.r1, target.c1, target.r1 + clip.rows * tile_r - 1, target.c1 + clip.cols * tile_c - 1);
    if mode != PasteMode::Formats {
        clear(wb, sheet, full, mode == PasteMode::All);
    }
    for tr in 0..tile_r {
        for tc in 0..tile_c {
            for (r, c, cell, style) in &clip.cells {
                let a = CellAddr::new(target.r1 + tr * clip.rows + r, target.c1 + tc * clip.cols + c);
                let style_id = if mode == PasteMode::Values { None } else { Some(wb.intern_style(style.clone())) };
                let dr = a.row as i64 - (clip.origin.row + r) as i64;
                let dc = a.col as i64 - (clip.origin.col + c) as i64;
                let entry = wb.sheets[sheet].cells.entry(a).or_default();
                match mode {
                    PasteMode::All => {
                        entry.value = cell.value.clone();
                        entry.formula = cell.formula.as_ref().map(|f| refshift::shift_formula(f, dr, dc));
                        entry.note = cell.note.clone();
                        entry.link = cell.link.clone();
                    }
                    PasteMode::Values => {
                        entry.value = cell.value.clone();
                        entry.formula = None;
                    }
                    PasteMode::Formats => {}
                }
                if let Some(id) = style_id {
                    entry.style = id;
                }
            }
        }
    }
    full
}

/// Tab-separated text of a range (for the system clipboard).
pub fn to_tsv(wb: &Workbook, sheet: usize, range: Range) -> String {
    let mut out = String::new();
    for r in range.r1..=range.r2 {
        let row: Vec<String> = (range.c1..=range.c2).map(|c| wb.display(sheet, CellAddr::new(r, c)).text.replace(['\t', '\n'], " ")).collect();
        out.push_str(&row.join("\t"));
        if r < range.r2 {
            out.push('\n');
        }
    }
    out
}

/// Pastes plain text (tab/newline separated) as typed input.
pub fn paste_text(wb: &mut Workbook, sheet: usize, at: CellAddr, text: &str) -> Range {
    let rows: Vec<&str> = text.trim_end_matches(['\n', '\r']).split('\n').collect();
    let mut max_c = 0;
    for (i, line) in rows.iter().enumerate() {
        let cells: Vec<&str> = line.trim_end_matches('\r').split('\t').collect();
        max_c = max_c.max(cells.len());
        for (j, v) in cells.iter().enumerate() {
            wb.set_input(sheet, CellAddr::new(at.row + i as u32, at.col + j as u32), v);
        }
    }
    Range::new(at.row, at.col, at.row + rows.len().max(1) as u32 - 1, at.col + max_c.max(1) as u32 - 1)
}

/// Fills `target` (which extends `src` down, up, right or left) like dragging the fill handle:
/// numbers and dates continue their step, "Item 1" counts up, formulas are shifted.
pub fn fill(wb: &mut Workbook, sheet: usize, src: Range, target: Range) {
    let vertical = target.c1 == src.c1 && target.c2 == src.c2;
    let (lines, len_src) = if vertical { (src.c1..=src.c2, src.rows()) } else { (src.r1..=src.r2, src.cols()) };
    let forward = if vertical { target.r2 > src.r2 } else { target.c2 > src.c2 };
    let (t_start, t_end) = if vertical {
        if forward {
            (src.r2 + 1, target.r2)
        } else {
            (target.r1, src.r1.saturating_sub(1))
        }
    } else if forward {
        (src.c2 + 1, target.c2)
    } else {
        (target.c1, src.c1.saturating_sub(1))
    };
    if t_start > t_end && forward {
        return;
    }
    for line in lines {
        let at = |k: u32| if vertical { CellAddr::new(k, line) } else { CellAddr::new(line, k) };
        let first = if vertical { src.r1 } else { src.c1 };
        let srcs: Vec<Cell> = (0..len_src).map(|i| wb.sheets[sheet].cells.get(&at(first + i)).cloned().unwrap_or_default()).collect();
        // numeric series?
        let nums: Option<Vec<f64>> = srcs.iter().map(|c| if c.formula.is_none() { c.value.as_num() } else { None }).collect();
        let step = match &nums {
            Some(v) if v.len() >= 2 => Some((v[v.len() - 1] - v[0]) / (v.len() - 1) as f64),
            Some(v) if v.len() == 1 => {
                let st = wb.style(srcs[0].style).num_fmt();
                // a lone date steps by a day; a lone number copies
                if crate::numfmt::is_date_format(st) {
                    Some(1.0)
                } else {
                    None
                }
            }
            _ => None,
        };
        // "Item 1" style text
        let text_series: Option<Vec<(String, i64)>> = srcs
            .iter()
            .map(|c| match &c.value {
                CellValue::Text(t) if c.formula.is_none() => {
                    let digits = t.chars().rev().take_while(|ch| ch.is_ascii_digit()).count();
                    if digits == 0 || digits > 9 {
                        return None;
                    }
                    let (p, n) = t.split_at(t.len() - digits);
                    Some((p.to_string(), n.parse().ok()?))
                }
                _ => None,
            })
            .collect();
        let range_iter: Vec<u32> = if forward { (t_start..=t_end).collect() } else { (t_start..=t_end).rev().collect() };
        for (i, k) in range_iter.into_iter().enumerate() {
            let n_off = i as i64 + 1;
            let src_idx = if forward { i % len_src as usize } else { (len_src as usize - 1) - (i % len_src as usize) };
            let sc = &srcs[src_idx];
            let mut cell = sc.clone();
            let src_pos = first + src_idx as u32;
            if let Some(f) = &sc.formula {
                let d = k as i64 - src_pos as i64;
                cell.formula = Some(if vertical { refshift::shift_formula(f, d, 0) } else { refshift::shift_formula(f, 0, d) });
            } else if let (Some(v), Some(st)) = (&nums, step) {
                let base = if forward { v[v.len() - 1] } else { v[0] };
                cell.value = CellValue::Num(base + st * if forward { n_off as f64 } else { -(n_off as f64) });
            } else if let Some(ts) = &text_series {
                let (p, last) = if forward { ts[ts.len() - 1].clone() } else { ts[0].clone() };
                let step = if ts.len() >= 2 { (ts[ts.len() - 1].1 - ts[0].1) / (ts.len() as i64 - 1) } else { 1 };
                let v = if forward { last + step * n_off } else { last - step * n_off };
                cell.value = CellValue::Text(format!("{p}{}", v.max(0)));
            }
            wb.sheets[sheet].cells.insert(at(k), cell);
        }
    }
}

/// Sorts the rows of `range` by the given columns (absolute column, descending).
pub fn sort(wb: &mut Workbook, sheet: usize, range: Range, keys: &[(u32, bool)], header: bool) {
    let r1 = if header { range.r1 + 1 } else { range.r1 };
    if r1 > range.r2 {
        return;
    }
    let s = &wb.sheets[sheet];
    let mut rows: Vec<(u32, Vec<Option<Cell>>)> =
        (r1..=range.r2).map(|r| (r, (range.c1..=range.c2).map(|c| s.cells.get(&CellAddr::new(r, c)).cloned()).collect())).collect();
    rows.sort_by(|a, b| {
        for (col, desc) in keys {
            let i = (col - range.c1) as usize;
            let va = a.1[i].as_ref().map(|c| c.value.to_value()).unwrap_or_default();
            let vb = b.1[i].as_ref().map(|c| c.value.to_value()).unwrap_or_default();
            let o = match (va.is_empty(), vb.is_empty()) {
                (true, true) => std::cmp::Ordering::Equal,
                (true, false) => return std::cmp::Ordering::Greater,
                (false, true) => return std::cmp::Ordering::Less,
                _ => va.compare(&vb),
            };
            let o = if *desc { o.reverse() } else { o };
            if o != std::cmp::Ordering::Equal {
                return o;
            }
        }
        std::cmp::Ordering::Equal
    });
    let s = &mut wb.sheets[sheet];
    for (i, (orig, cells)) in rows.into_iter().enumerate() {
        let new_r = r1 + i as u32;
        for (j, c) in cells.into_iter().enumerate() {
            let a = CellAddr::new(new_r, range.c1 + j as u32);
            match c {
                Some(mut c) => {
                    if let Some(f) = &c.formula {
                        c.formula = Some(refshift::shift_formula(f, new_r as i64 - orig as i64, 0));
                    }
                    s.cells.insert(a, c);
                }
                None => {
                    s.cells.remove(&a);
                }
            }
        }
    }
}

/// Removes rows whose values in `range` repeat an earlier row. Returns how many were removed.
pub fn remove_duplicates(wb: &mut Workbook, sheet: usize, range: Range, header: bool) -> usize {
    let r1 = if header { range.r1 + 1 } else { range.r1 };
    let mut seen = std::collections::HashSet::new();
    let mut keep = Vec::new();
    for r in r1..=range.r2 {
        let key: Vec<String> = (range.c1..=range.c2).map(|c| wb.sheets[sheet].value(CellAddr::new(r, c)).to_value().display().to_lowercase()).collect();
        if seen.insert(key) {
            keep.push(r);
        }
    }
    let removed = (range.r2 - r1 + 1) as usize - keep.len();
    let s = &mut wb.sheets[sheet];
    let rows: Vec<Vec<Option<Cell>>> = keep.iter().map(|r| (range.c1..=range.c2).map(|c| s.cells.get(&CellAddr::new(*r, c)).cloned()).collect()).collect();
    for r in r1..=range.r2 {
        for c in range.c1..=range.c2 {
            s.cells.remove(&CellAddr::new(r, c));
        }
    }
    for (i, row) in rows.into_iter().enumerate() {
        for (j, c) in row.into_iter().enumerate() {
            if let Some(c) = c {
                s.cells.insert(CellAddr::new(r1 + i as u32, range.c1 + j as u32), c);
            }
        }
    }
    removed
}

#[derive(Clone, Debug, Default)]
pub struct FindOptions {
    pub match_case: bool,
    pub whole_cell: bool,
    pub in_formulas: bool,
    pub all_sheets: bool,
}

/// Cells whose shown text (or formula) contains `query`, in reading order.
pub fn find_all(wb: &Workbook, sheet: usize, query: &str, opts: &FindOptions) -> Vec<(usize, CellAddr)> {
    if query.is_empty() {
        return vec![];
    }
    let q = if opts.match_case { query.to_string() } else { query.to_lowercase() };
    let sheets: Vec<usize> = if opts.all_sheets { (0..wb.sheets.len()).collect() } else { vec![sheet] };
    let mut out = Vec::new();
    for si in sheets {
        let mut hits: Vec<CellAddr> = wb.sheets[si]
            .cells
            .iter()
            .filter(|(a, c)| {
                let text = match (&c.formula, opts.in_formulas) {
                    (Some(f), true) => format!("={f}"),
                    _ => wb.display(si, **a).text,
                };
                let text = if opts.match_case { text } else { text.to_lowercase() };
                if opts.whole_cell {
                    text == q
                } else {
                    text.contains(&q)
                }
            })
            .map(|(a, _)| *a)
            .collect();
        hits.sort_by_key(|a| (a.row, a.col));
        out.extend(hits.into_iter().map(|a| (si, a)));
    }
    out
}

/// Replaces text in constant cells (and formulas when asked). Returns the count.
pub fn replace_all(wb: &mut Workbook, sheet: usize, query: &str, with: &str, opts: &FindOptions) -> usize {
    let hits = find_all(wb, sheet, query, opts);
    let mut n = 0;
    for (si, a) in hits {
        let input = wb.input_text(si, a);
        let replaced = if opts.match_case {
            input.replace(query, with)
        } else {
            let lower = input.to_lowercase();
            let ql = query.to_lowercase();
            let mut out = String::new();
            let mut last = 0;
            for (i, _) in lower.match_indices(&ql) {
                out.push_str(&input[last..i]);
                out.push_str(with);
                last = i + query.len();
            }
            out.push_str(&input[last..]);
            out
        };
        if replaced != input && (opts.in_formulas || !input.starts_with('=')) {
            wb.set_input(si, a, &replaced);
            n += 1;
        }
    }
    n
}

/// The region of non-empty cells around `a` (Ctrl+A / format-as-table / chart source).
pub fn current_region(wb: &Workbook, sheet: usize, a: CellAddr) -> Range {
    let s = &wb.sheets[sheet];
    let filled = |r: u32, c: u32| !s.value(CellAddr::new(r, c)).is_empty();
    let mut rg = Range::cell(a);
    loop {
        let mut grown = rg;
        if rg.r1 > 0 && (rg.c1.saturating_sub(1)..=rg.c2 + 1).any(|c| filled(rg.r1 - 1, c)) {
            grown.r1 -= 1;
        }
        if (rg.c1.saturating_sub(1)..=rg.c2 + 1).any(|c| filled(rg.r2 + 1, c)) {
            grown.r2 += 1;
        }
        if rg.c1 > 0 && (rg.r1.saturating_sub(1)..=rg.r2 + 1).any(|r| filled(r, rg.c1 - 1)) {
            grown.c1 -= 1;
        }
        if (rg.r1.saturating_sub(1)..=rg.r2 + 1).any(|r| filled(r, rg.c2 + 1)) {
            grown.c2 += 1;
        }
        if grown == rg || grown.rows() > 100_000 {
            return rg;
        }
        rg = grown;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recalc;

    #[test]
    fn insert_and_delete() {
        let mut wb = Workbook::new();
        wb.set_input(0, CellAddr::new(0, 0), "1");
        wb.set_input(0, CellAddr::new(1, 0), "2");
        wb.set_input(0, CellAddr::new(2, 0), "=SUM(A1:A2)");
        change_structure(&mut wb, 0, Axis::Row, 1, 1);
        assert_eq!(wb.sheets[0].cells[&CellAddr::new(3, 0)].formula.as_deref(), Some("SUM(A1:A3)"));
        change_structure(&mut wb, 0, Axis::Row, 0, -1);
        assert_eq!(wb.sheets[0].cells[&CellAddr::new(2, 0)].formula.as_deref(), Some("SUM(A1:A2)"));
        recalc(&mut wb);
        assert_eq!(wb.sheets[0].value(CellAddr::new(2, 0)), CellValue::Num(2.0));
    }

    #[test]
    fn fill_series() {
        let mut wb = Workbook::new();
        wb.set_input(0, CellAddr::new(0, 0), "1");
        wb.set_input(0, CellAddr::new(1, 0), "3");
        wb.set_input(0, CellAddr::new(0, 1), "Item 1");
        wb.set_input(0, CellAddr::new(0, 2), "=A1*2");
        fill(&mut wb, 0, Range::new(0, 0, 1, 0), Range::new(0, 0, 4, 0));
        fill(&mut wb, 0, Range::new(0, 1, 0, 2), Range::new(0, 1, 2, 2));
        recalc(&mut wb);
        let v = |r, c| wb.sheets[0].value(CellAddr::new(r, c));
        assert_eq!(v(4, 0), CellValue::Num(9.0));
        assert_eq!(v(2, 1), CellValue::Text("Item 3".into()));
        assert_eq!(v(2, 2), CellValue::Num(10.0));
    }

    #[test]
    fn sorting_and_clipboard() {
        let mut wb = Workbook::new();
        for (i, v) in ["Name", "pear", "apple", "fig"].iter().enumerate() {
            wb.set_input(0, CellAddr::new(i as u32, 0), v);
        }
        sort(&mut wb, 0, Range::new(0, 0, 3, 0), &[(0, false)], true);
        assert_eq!(wb.sheets[0].value(CellAddr::new(1, 0)), CellValue::Text("apple".into()));
        let clip = copy(&wb, 0, Range::new(1, 0, 2, 0));
        paste(&mut wb, 0, Range::cell(CellAddr::new(0, 3)), &clip, PasteMode::All);
        assert_eq!(wb.sheets[0].value(CellAddr::new(1, 3)), CellValue::Text("fig".into()));
        assert_eq!(to_tsv(&wb, 0, Range::new(0, 3, 1, 3)), "apple\nfig");
    }
}
