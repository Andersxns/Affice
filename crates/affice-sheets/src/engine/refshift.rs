//! Rewriting references in formula text: when copying a formula, inserting or deleting rows and
//! columns, and renaming sheets. Works on tokens so the rest of the formula keeps its spelling.

use super::address::{MAX_COLS, MAX_ROWS};
use super::parser::{lex, RefPart, RefTok, Tok};

fn rewrite(formula: &str, mut f: impl FnMut(&RefTok) -> Option<String>) -> String {
    let Ok(toks) = lex(formula) else { return formula.to_string() };
    let mut out = String::with_capacity(formula.len());
    let mut last = 0;
    for t in toks {
        if let Tok::Ref(r) = &t.tok {
            if let Some(rep) = f(r) {
                out.push_str(&formula[last..t.start]);
                out.push_str(&rep);
                last = t.end;
            }
        }
    }
    out.push_str(&formula[last..]);
    out
}

/// Moves the relative parts of every reference by (dr, dc), as when a formula is copied.
pub fn shift_formula(formula: &str, dr: i64, dc: i64) -> String {
    if dr == 0 && dc == 0 {
        return formula.to_string();
    }
    rewrite(formula, |r| {
        let mut r = r.clone();
        let mut ok = true;
        let mut shift = |p: &mut RefPart| {
            if let Some(row) = p.row {
                if !p.row_abs {
                    let n = row as i64 + dr;
                    if n < 0 || n >= MAX_ROWS as i64 {
                        ok = false;
                    } else {
                        p.row = Some(n as u32);
                    }
                }
            }
            if let Some(col) = p.col {
                if !p.col_abs {
                    let n = col as i64 + dc;
                    if n < 0 || n >= MAX_COLS as i64 {
                        ok = false;
                    } else {
                        p.col = Some(n as u32);
                    }
                }
            }
        };
        shift(&mut r.a);
        if let Some(b) = r.b.as_mut() {
            shift(b);
        }
        Some(if ok { r.text() } else { ref_error(&r) })
    })
}

fn ref_error(r: &RefTok) -> String {
    match &r.sheet {
        Some(s) => format!("{}!#REF!", super::address::quote_sheet(s)),
        None => "#REF!".into(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Axis {
    Row,
    Col,
}

/// Adjusts references after `count` rows/columns were inserted at `at` (count > 0) or deleted
/// starting at `at` (count < 0) on sheet `target`. `own_sheet` is the sheet holding the formula.
pub fn adjust_structure(formula: &str, own_sheet: &str, target: &str, axis: Axis, at: u32, count: i64) -> String {
    rewrite(formula, |r| {
        let on_target = match &r.sheet {
            Some(s) => s.eq_ignore_ascii_case(target),
            None => own_sheet.eq_ignore_ascii_case(target),
        };
        if !on_target {
            return None;
        }
        let get = |p: &RefPart| if axis == Axis::Row { p.row } else { p.col };
        let set = |p: &mut RefPart, v: u32| {
            if axis == Axis::Row {
                p.row = Some(v)
            } else {
                p.col = Some(v)
            }
        };
        let mut r2 = r.clone();
        let at64 = at as i64;
        if count > 0 {
            let mv = |p: &mut RefPart| {
                if let Some(v) = get(p) {
                    if v as i64 >= at64 {
                        set(p, (v as i64 + count) as u32);
                    }
                }
            };
            mv(&mut r2.a);
            if let Some(b) = r2.b.as_mut() {
                mv(b);
            }
        } else {
            let del_end = at64 - count; // exclusive
            let a = get(&r2.a);
            match r2.b {
                None => {
                    if let Some(v) = a {
                        let v = v as i64;
                        if v >= at64 && v < del_end {
                            return Some(ref_error(r));
                        }
                        if v >= del_end {
                            set(&mut r2.a, (v + count) as u32);
                        }
                    }
                }
                Some(ref mut b) => {
                    if let (Some(s), Some(e)) = (a, get(b)) {
                        let (s, e) = (s as i64, e as i64);
                        if s >= at64 && e < del_end {
                            return Some(ref_error(r));
                        }
                        let ns = if s >= del_end {
                            s + count
                        } else if s >= at64 {
                            at64
                        } else {
                            s
                        };
                        let ne = if e >= del_end {
                            e + count
                        } else if e >= at64 {
                            at64 - 1
                        } else {
                            e
                        };
                        set(&mut r2.a, ns as u32);
                        set(b, ne as u32);
                    }
                }
            }
        }
        let text = r2.text();
        if text == r.text() {
            None
        } else {
            Some(text)
        }
    })
}

/// Renames sheet references.
pub fn rename_sheet(formula: &str, old: &str, new: &str) -> String {
    rewrite(formula, |r| match &r.sheet {
        Some(s) if s.eq_ignore_ascii_case(old) => {
            let mut r = r.clone();
            r.sheet = Some(new.to_string());
            Some(r.text())
        }
        _ => None,
    })
}

/// Makes every reference to `sheet` a #REF! (the sheet was deleted).
pub fn delete_sheet(formula: &str, sheet: &str) -> String {
    rewrite(formula, |r| match &r.sheet {
        Some(s) if s.eq_ignore_ascii_case(sheet) => Some("#REF!".into()),
        _ => None,
    })
}

/// Cycles a reference between relative and absolute forms (F4). `pos` is a byte offset in the formula.
pub fn toggle_absolute(formula: &str, pos: usize) -> (String, usize) {
    let Ok(toks) = lex(formula) else { return (formula.to_string(), pos) };
    for t in toks {
        if let Tok::Ref(r) = &t.tok {
            if pos >= t.start && pos <= t.end {
                let mut r = r.clone();
                let cycle = |p: &mut RefPart| {
                    let (ra, ca) = match (p.row_abs, p.col_abs) {
                        (false, false) => (true, true),
                        (true, true) => (true, false),
                        (true, false) => (false, true),
                        (false, true) => (false, false),
                    };
                    p.row_abs = ra && p.row.is_some();
                    p.col_abs = ca && p.col.is_some();
                };
                cycle(&mut r.a);
                if let Some(b) = r.b.as_mut() {
                    cycle(b);
                }
                let rep = r.text();
                let out = format!("{}{}{}", &formula[..t.start], rep, &formula[t.end..]);
                return (out, t.start + rep.len());
            }
        }
    }
    (formula.to_string(), pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shifting() {
        assert_eq!(shift_formula("SUM(A1:B2)+$C$1+C$1", 1, 1), "SUM(B2:C3)+$C$1+D$1");
        assert_eq!(shift_formula("A1", -1, 0), "#REF!");
        assert_eq!(adjust_structure("SUM(A1:A10)+A11", "S", "S", Axis::Row, 2, 3), "SUM(A1:A13)+A14");
        assert_eq!(adjust_structure("SUM(A1:A10)+A5", "S", "S", Axis::Row, 4, -1), "SUM(A1:A9)+#REF!");
        assert_eq!(adjust_structure("Other!B5", "S", "Other", Axis::Col, 0, 1), "Other!C5");
        assert_eq!(rename_sheet("Old!A1+A1", "old", "New Sheet"), "'New Sheet'!A1+A1");
        assert_eq!(toggle_absolute("A1+B2", 1).0, "$A$1+B2");
    }
}
