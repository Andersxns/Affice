//! Whole-workbook recalculation.
//!
//! Every formula is evaluated on demand: a formula that references another formula computes it
//! first, so no dependency graph has to be maintained, and cycles are detected while evaluating.
//! Dynamic-array results spill into the cells below and to the right; when spills change, the
//! workbook is calculated again so formulas reading spilled cells see the new values.

use super::address::{CellAddr, Range};
use super::eval::Evaluator;
use super::parser::{self, Expr};
use super::value::{CellValue, ErrorKind, Value};
use crate::model::Workbook;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Default, Clone, Copy)]
pub struct RecalcReport {
    pub circular: bool,
    pub formulas: usize,
}

/// Recalculates every formula. Runs on a thread with a large stack so long dependency chains
/// (A2 = A1 + 1, A3 = A2 + 1, …) can be followed recursively.
pub fn recalc(wb: &mut Workbook) -> RecalcReport {
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .stack_size(512 * 1024 * 1024)
            .spawn_scoped(s, || recalc_inner(wb))
            .map(|h| h.join().unwrap_or_default())
            .unwrap_or_else(|_| RecalcReport::default())
    })
}

type Asts = HashMap<(usize, CellAddr), Result<Arc<Expr>, String>>;

fn build_asts(wb: &mut Workbook) -> Asts {
    let mut asts = HashMap::new();
    let mut cache = std::mem::take(&mut wb.parse_cache);
    for (si, sheet) in wb.sheets.iter().enumerate() {
        for (a, c) in &sheet.cells {
            if let Some(f) = &c.formula {
                let e = cache.entry(f.clone()).or_insert_with(|| parser::parse(f).map(Arc::new)).clone();
                asts.insert((si, *a), e);
            }
        }
    }
    if cache.len() > 50_000 {
        cache.clear();
    }
    wb.parse_cache = cache;
    asts
}

fn recalc_inner(wb: &mut Workbook) -> RecalcReport {
    let asts = build_asts(wb);
    let mut keys: Vec<(usize, CellAddr)> = asts.keys().copied().collect();
    keys.sort_by_key(|(s, a)| (*s, a.row, a.col));
    let mut report = RecalcReport { formulas: keys.len(), circular: false };
    for _pass in 0..4 {
        let (results, circular) = {
            let ev = Evaluator::new(wb, &asts);
            for k in &keys {
                ev.compute(*k);
            }
            let c = ev.circular.get();
            (ev.take_results(), c)
        };
        report.circular = circular;
        // write back
        let mut new_spill: Vec<HashMap<CellAddr, CellValue>> = vec![HashMap::new(); wb.sheets.len()];
        let mut new_ranges: Vec<HashMap<CellAddr, Range>> = vec![HashMap::new(); wb.sheets.len()];
        for k in &keys {
            let v = results.get(k).cloned().unwrap_or(Value::Err(ErrorKind::Calc));
            let (si, a) = *k;
            let cell_value = match &v {
                Value::Array(arr) if arr.rows * arr.cols > 1 => {
                    let range = Range::new(a.row, a.col, a.row + arr.rows as u32 - 1, a.col + arr.cols as u32 - 1);
                    let sheet = &wb.sheets[si];
                    let blocked = range.cells().any(|c| {
                        c != a && (sheet.cells.get(&c).is_some_and(|x| !x.is_blank()) || new_spill[si].contains_key(&c))
                    }) || range.r2 >= super::address::MAX_ROWS
                        || range.c2 >= super::address::MAX_COLS;
                    if blocked {
                        CellValue::Err(ErrorKind::Spill)
                    } else {
                        for r in 0..arr.rows {
                            for c in 0..arr.cols {
                                if r == 0 && c == 0 {
                                    continue;
                                }
                                let addr = CellAddr::new(a.row + r as u32, a.col + c as u32);
                                let val = match arr.get(r, c) {
                                    Value::Empty => CellValue::Num(0.0),
                                    x => CellValue::from_value(x),
                                };
                                new_spill[si].insert(addr, val);
                            }
                        }
                        new_ranges[si].insert(a, range);
                        match arr.get(0, 0) {
                            Value::Empty => CellValue::Num(0.0),
                            x => CellValue::from_value(x),
                        }
                    }
                }
                v => CellValue::from_value(v),
            };
            if let Some(c) = wb.sheets[si].cells.get_mut(&a) {
                c.value = cell_value;
            }
        }
        let mut changed = false;
        for (si, sheet) in wb.sheets.iter_mut().enumerate() {
            let ns = std::mem::take(&mut new_spill[si]);
            if ns != sheet.spill {
                changed = true;
                sheet.spill = ns;
            }
            sheet.spill_ranges = std::mem::take(&mut new_ranges[si]);
        }
        if !changed {
            break;
        }
    }
    report
}

/// Evaluates a formula in the context of a cell without storing it (used by the formula bar
/// preview, conditional formats and data validation).
pub fn evaluate(wb: &mut Workbook, sheet: usize, at: CellAddr, formula: &str) -> Value {
    let asts = build_asts(wb);
    let Ok(ast) = parser::parse(formula) else { return Value::Err(ErrorKind::Name) };
    let ev = Evaluator::new(wb, &asts);
    ev.cur.set((sheet, at));
    let r = ev.eval(&ast);
    ev.deref(r)
}

/// Same as [`evaluate`] without rebuilding the parse cache (for many evaluations in a row).
pub struct QuickEval {
    asts: Asts,
}

impl QuickEval {
    pub fn new(wb: &mut Workbook) -> QuickEval {
        QuickEval { asts: build_asts(wb) }
    }
    pub fn eval(&self, wb: &Workbook, sheet: usize, at: CellAddr, ast: &Expr) -> Value {
        let ev = Evaluator::new(wb, &self.asts);
        ev.cur.set((sheet, at));
        let r = ev.eval(ast);
        ev.deref(r)
    }
}
