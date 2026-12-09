use super::helpers::*;
use super::Registry;
use crate::engine::address::{col_name, quote_sheet, CellAddr, Range, MAX_COLS, MAX_ROWS};
use crate::engine::eval::{Ev, Evaluator, RangeRef};
use crate::engine::parser::Expr;
use crate::engine::value::{Array, ErrorKind, Value};
use std::cmp::Ordering;

fn same_type(a: &Value, b: &Value) -> bool {
    matches!((a, b), (Value::Num(_), Value::Num(_)) | (Value::Text(_), Value::Text(_)) | (Value::Bool(_), Value::Bool(_)))
}

fn eq(a: &Value, b: &Value, wild: bool) -> bool {
    match (a, b) {
        (Value::Text(p), Value::Text(x)) if wild && (p.contains('*') || p.contains('?') || p.contains('~')) => wildcard_match(p, x),
        _ => same_type(a, b) && a.compare(b) == Ordering::Equal,
    }
}

/// Position of `x` in `v`. mode 0 = exact, 1 = largest value ≤ x (ascending data), -1 = smallest ≥ x (descending data).
pub fn match_pos(x: &Value, v: &[Value], mode: i32, wild: bool) -> Option<usize> {
    match mode {
        0 => v.iter().position(|y| eq(x, y, wild)),
        1 => {
            let mut best = None;
            for (i, y) in v.iter().enumerate() {
                if !same_type(x, y) {
                    continue;
                }
                match y.compare(x) {
                    Ordering::Greater => break,
                    _ => best = Some(i),
                }
            }
            best
        }
        _ => {
            let mut best = None;
            for (i, y) in v.iter().enumerate() {
                if !same_type(x, y) {
                    continue;
                }
                match y.compare(x) {
                    Ordering::Less => break,
                    _ => best = Some(i),
                }
            }
            best
        }
    }
}

/// XLOOKUP/XMATCH search: match_mode 0 exact, -1 exact or next smaller, 1 exact or next larger, 2 wildcard.
fn xmatch(x: &Value, v: &[Value], match_mode: i32, search_mode: i32) -> Option<usize> {
    let idx: Vec<usize> = if search_mode < 0 { (0..v.len()).rev().collect() } else { (0..v.len()).collect() };
    if let Some(i) = idx.iter().copied().find(|&i| eq(x, &v[i], match_mode == 2)) {
        return Some(i);
    }
    if match_mode == 0 || match_mode == 2 {
        return None;
    }
    let mut best: Option<usize> = None;
    for &i in &idx {
        let y = &v[i];
        if !same_type(x, y) {
            continue;
        }
        let ok = if match_mode == -1 { y.compare(x) == Ordering::Less } else { y.compare(x) == Ordering::Greater };
        if ok {
            best = match best {
                None => Some(i),
                Some(b) => {
                    let better = if match_mode == -1 { y.compare(&v[b]) == Ordering::Greater } else { y.compare(&v[b]) == Ordering::Less };
                    if better {
                        Some(i)
                    } else {
                        Some(b)
                    }
                }
            };
        }
    }
    best
}

fn arr(v: Array) -> Ev {
    Value::from(v).into()
}

pub fn register(r: &mut Registry) {
    r.raw("VLOOKUP", 3, 4, |ev, a| vh_lookup(ev, a, true));
    r.raw("HLOOKUP", 3, 4, |ev, a| vh_lookup(ev, a, false));
    r.raw("LOOKUP", 2, 3, |ev, a| {
        let x = ev.scalar(&a[0]);
        let t = ev.array(&a[1]);
        let (keys, res) = if a.len() > 2 {
            (if t.rows >= t.cols { t.col_vec(0) } else { t.row_vec(0) }, {
                let r = ev.array(&a[2]);
                if r.rows >= r.cols {
                    r.col_vec(0)
                } else {
                    r.row_vec(0)
                }
            })
        } else if t.rows >= t.cols {
            (t.col_vec(0), t.col_vec(t.cols - 1))
        } else {
            (t.row_vec(0), t.row_vec(t.rows - 1))
        };
        match match_pos(&x, &keys, 1, false) {
            Some(i) => res.get(i).cloned().unwrap_or(Value::Err(ErrorKind::NA)).into(),
            None => err(ErrorKind::NA),
        }
    });
    r.raw("MATCH", 2, 3, |ev, a| {
        let x = ev.value(&a[0]);
        let t = ev.array(&a[1]);
        if t.rows > 1 && t.cols > 1 {
            return err(ErrorKind::NA);
        }
        let mode = opt_num(ev, a, 2, 1.0).unwrap_or(1.0);
        let mode = if mode > 0.0 {
            1
        } else if mode < 0.0 {
            -1
        } else {
            0
        };
        crate::engine::eval::map1(x, |x| match match_pos(x, &t.data, mode, mode == 0) {
            Some(i) => Value::Num(i as f64 + 1.0),
            None => Value::Err(ErrorKind::NA),
        })
        .into()
    });
    r.raw("XMATCH", 2, 4, |ev, a| {
        let x = ev.value(&a[0]);
        let t = ev.array(&a[1]);
        let mm = opt_num(ev, a, 2, 0.0).unwrap_or(0.0) as i32;
        let sm = opt_num(ev, a, 3, 1.0).unwrap_or(1.0) as i32;
        crate::engine::eval::map1(x, |x| match xmatch(x, &t.data, mm, sm) {
            Some(i) => Value::Num(i as f64 + 1.0),
            None => Value::Err(ErrorKind::NA),
        })
        .into()
    });
    r.raw("XLOOKUP", 3, 6, |ev, a| {
        let x = ev.scalar(&a[0]);
        let keys = ev.array(&a[1]);
        let ret = ev.array(&a[2]);
        let mm = opt_num(ev, a, 4, 0.0).unwrap_or(0.0) as i32;
        let sm = opt_num(ev, a, 5, 1.0).unwrap_or(1.0) as i32;
        let vertical = keys.cols == 1;
        if (vertical && ret.rows != keys.rows) || (!vertical && ret.cols != keys.cols) {
            return err(ErrorKind::Value);
        }
        match xmatch(&x, &keys.data, mm, sm) {
            Some(i) => {
                if vertical {
                    if ret.cols == 1 {
                        ret.data[i].clone().into()
                    } else {
                        arr(Array::row(ret.row_vec(i)))
                    }
                } else if ret.rows == 1 {
                    ret.data[i].clone().into()
                } else {
                    arr(Array::column(ret.col_vec(i)))
                }
            }
            None => match a.get(3) {
                Some(e) if *e != Expr::Missing => ev.eval(e),
                _ => err(ErrorKind::NA),
            },
        }
    });
    r.raw("INDEX", 2, 4, |ev, a| {
        let rr = ev.num(&a[1]).unwrap_or(-1.0);
        let cc = opt_num(ev, a, 2, 0.0).unwrap_or(-1.0);
        if rr < 0.0 || cc < 0.0 {
            return err(ErrorKind::Value);
        }
        let (rr, cc) = (rr as u32, cc as u32);
        match ev.eval(&a[0]) {
            Ev::R(rf) => {
                let rg = rf.range;
                let (h, w) = (rg.rows(), rg.cols());
                // a single row or column takes the one index as position
                let (rr, cc) = if a.len() == 2 && h == 1 { (1, rr) } else { (rr, cc) };
                if rr > h || cc > w {
                    return err(ErrorKind::Ref);
                }
                let r1 = if rr == 0 { rg.r1 } else { rg.r1 + rr - 1 };
                let r2 = if rr == 0 { rg.r2 } else { r1 };
                let c1 = if cc == 0 { rg.c1 } else { rg.c1 + cc - 1 };
                let c2 = if cc == 0 { rg.c2 } else { c1 };
                Ev::R(RangeRef { sheet: rf.sheet, range: Range::new(r1, c1, r2, c2) })
            }
            Ev::V(v) => {
                let t = to_array(v);
                let (rr, cc) = if a.len() == 2 && t.rows == 1 { (1, rr) } else { (rr as u32, cc) };
                let (rr, cc) = (rr as usize, cc as usize);
                if rr > t.rows || cc > t.cols {
                    return err(ErrorKind::Ref);
                }
                match (rr, cc) {
                    (0, 0) => arr(t),
                    (0, c) => arr(Array::column(t.col_vec(c - 1))),
                    (r, 0) => arr(Array::row(t.row_vec(r - 1))),
                    (r, c) => t.get(r - 1, c - 1).clone().into(),
                }
            }
        }
    });
    r.raw("CHOOSE", 2, 255, |ev, a| {
        let i = ev.value(&a[0]);
        match i {
            Value::Array(arr_) => {
                let vals: Vec<Value> = a[1..].iter().map(|e| ev.value(e)).collect();
                crate::engine::eval::map1(Value::Array(arr_), |k| {
                    let k = k.to_num().unwrap_or(0.0) as usize;
                    vals.get(k.wrapping_sub(1)).map(|v| v.scalar()).unwrap_or(Value::Err(ErrorKind::Value))
                })
                .into()
            }
            v => match v.to_num() {
                Ok(k) if k >= 1.0 && (k as usize) < a.len() => ev.eval(&a[k as usize]),
                Ok(_) => err(ErrorKind::Value),
                Err(e) => err(e),
            },
        }
    });
    r.raw("ROW", 0, 1, |ev, a| match a.first() {
        None | Some(Expr::Missing) => Value::Num(ev.cur.get().1.row as f64 + 1.0).into(),
        Some(e) => match ev.reference(e) {
            Some(r) if r.range.rows() > 1 => arr(Array::column((r.range.r1..=r.range.r2).map(|x| Value::Num(x as f64 + 1.0)).collect())),
            Some(r) => Value::Num(r.range.r1 as f64 + 1.0).into(),
            None => err(ErrorKind::Value),
        },
    });
    r.raw("COLUMN", 0, 1, |ev, a| match a.first() {
        None | Some(Expr::Missing) => Value::Num(ev.cur.get().1.col as f64 + 1.0).into(),
        Some(e) => match ev.reference(e) {
            Some(r) if r.range.cols() > 1 => arr(Array::row((r.range.c1..=r.range.c2).map(|x| Value::Num(x as f64 + 1.0)).collect())),
            Some(r) => Value::Num(r.range.c1 as f64 + 1.0).into(),
            None => err(ErrorKind::Value),
        },
    });
    r.raw("ROWS", 1, 1, |ev, a| match ev.eval(&a[0]) {
        Ev::R(r) => Value::Num(r.range.rows() as f64).into(),
        Ev::V(v) => Value::Num(to_array(v).rows as f64).into(),
    });
    r.raw("COLUMNS", 1, 1, |ev, a| match ev.eval(&a[0]) {
        Ev::R(r) => Value::Num(r.range.cols() as f64).into(),
        Ev::V(v) => Value::Num(to_array(v).cols as f64).into(),
    });
    r.raw("AREAS", 1, 1, |_, _| Value::Num(1.0).into());
    r.raw("OFFSET", 3, 5, |ev, a| {
        let Some(base) = ev.reference(&a[0]) else { return err(ErrorKind::Value) };
        let (Ok(dr), Ok(dc)) = (ev.num(&a[1]), ev.num(&a[2])) else { return err(ErrorKind::Value) };
        let h = opt_num(ev, a, 3, base.range.rows() as f64).unwrap_or(1.0);
        let w = opt_num(ev, a, 4, base.range.cols() as f64).unwrap_or(1.0);
        let r1 = base.range.r1 as i64 + dr as i64;
        let c1 = base.range.c1 as i64 + dc as i64;
        let r2 = r1 + h as i64 - 1;
        let c2 = c1 + w as i64 - 1;
        if r1 < 0 || c1 < 0 || h < 1.0 || w < 1.0 || r2 >= MAX_ROWS as i64 || c2 >= MAX_COLS as i64 {
            return err(ErrorKind::Ref);
        }
        Ev::R(RangeRef { sheet: base.sheet, range: Range::new(r1 as u32, c1 as u32, r2 as u32, c2 as u32) })
    });
    r.raw("INDIRECT", 1, 2, |ev, a| {
        let Ok(text) = ev.text(&a[0]) else { return err(ErrorKind::Ref) };
        let a1 = opt_num(ev, a, 1, 1.0).map(|x| x != 0.0).unwrap_or(true);
        let text = if a1 { text } else { r1c1_to_a1(&text, ev.cur.get().1).unwrap_or_default() };
        match crate::engine::parser::parse(&text) {
            Ok(Expr::Ref(r)) => ev.resolve_ref(&r),
            Ok(e @ Expr::Bin(crate::engine::parser::BinOp::Range, ..)) => ev.eval(&e),
            Ok(Expr::Name(n)) => match ev.wb.names.iter().find(|d| d.name.eq_ignore_ascii_case(&n)) {
                Some(_) => ev.eval(&Expr::Name(n)),
                None => err(ErrorKind::Ref),
            },
            _ => err(ErrorKind::Ref),
        }
    });
    r.raw("ADDRESS", 2, 5, |ev, a| {
        let (Ok(r), Ok(c)) = (ev.num(&a[0]), ev.num(&a[1])) else { return err(ErrorKind::Value) };
        let abs = opt_num(ev, a, 2, 1.0).unwrap_or(1.0) as i32;
        let a1 = opt_num(ev, a, 3, 1.0).map(|x| x != 0.0).unwrap_or(true);
        if r < 1.0 || c < 1.0 || r > MAX_ROWS as f64 || c > MAX_COLS as f64 {
            return err(ErrorKind::Value);
        }
        let (ra, ca) = match abs {
            1 => (true, true),
            2 => (true, false),
            3 => (false, true),
            _ => (false, false),
        };
        let s = if a1 {
            format!("{}{}{}{}", if ca { "$" } else { "" }, col_name(c as u32 - 1), if ra { "$" } else { "" }, r as u32)
        } else {
            format!(
                "R{}C{}",
                if ra { format!("{}", r as u32) } else { format!("[{}]", r as u32) },
                if ca { format!("{}", c as u32) } else { format!("[{}]", c as u32) }
            )
        };
        let s = match a.get(4) {
            Some(e) if *e != Expr::Missing => format!("{}!{}", quote_sheet(&ev.text(e).unwrap_or_default()), s),
            _ => s,
        };
        Value::from(s).into()
    });
    r.raw("TRANSPOSE", 1, 1, |ev, a| arr(ev.array(&a[0]).transpose()));
    r.raw("FILTER", 2, 3, |ev, a| {
        let t = ev.array(&a[0]);
        let inc = ev.array(&a[1]);
        let by_row = inc.cols == 1 && inc.rows == t.rows;
        let by_col = inc.rows == 1 && inc.cols == t.cols && !by_row;
        if !by_row && !by_col {
            return err(ErrorKind::Value);
        }
        let mut keep = Vec::new();
        for v in &inc.data {
            match v.to_bool() {
                Ok(b) => keep.push(b),
                Err(e) => return err(e),
            }
        }
        let out = if by_row {
            let rows: Vec<usize> = (0..t.rows).filter(|r| keep[*r]).collect();
            Array::new(rows.len(), t.cols, rows.iter().flat_map(|r| t.row_vec(*r)).collect())
        } else {
            let cols: Vec<usize> = (0..t.cols).filter(|c| keep[*c]).collect();
            let mut d = Vec::new();
            for r in 0..t.rows {
                for c in &cols {
                    d.push(t.get(r, *c).clone());
                }
            }
            Array::new(t.rows, cols.len(), d)
        };
        if out.data.is_empty() {
            return match a.get(2) {
                Some(e) => ev.eval(e),
                None => err(ErrorKind::Calc),
            };
        }
        arr(out)
    });
    r.raw("SORT", 1, 4, |ev, a| {
        let t = ev.array(&a[0]);
        let idx = opt_num(ev, a, 1, 1.0).unwrap_or(1.0) as usize;
        let desc = opt_num(ev, a, 2, 1.0).unwrap_or(1.0) < 0.0;
        let by_col = matches!(a.get(3).map(|e| ev.boolean(e)), Some(Ok(true)));
        let t = if by_col { t.transpose() } else { t };
        if idx == 0 || idx > t.cols {
            return err(ErrorKind::Value);
        }
        let mut rows: Vec<Vec<Value>> = (0..t.rows).map(|r| t.row_vec(r)).collect();
        rows.sort_by(|x, y| {
            let o = sort_cmp(&x[idx - 1], &y[idx - 1]);
            if desc {
                o.reverse()
            } else {
                o
            }
        });
        let out = Array::new(t.rows, t.cols, rows.into_iter().flatten().collect());
        arr(if by_col { out.transpose() } else { out })
    });
    r.raw("SORTBY", 2, 255, |ev, a| {
        let t = ev.array(&a[0]);
        let mut keys: Vec<(Array, bool)> = Vec::new();
        let mut i = 1;
        while i < a.len() {
            let k = ev.array(&a[i]);
            if k.data.len() != t.rows {
                return err(ErrorKind::Value);
            }
            let desc = a.get(i + 1).map(|e| ev.num(e).unwrap_or(1.0) < 0.0).unwrap_or(false);
            keys.push((k, desc));
            i += 2;
        }
        let mut order: Vec<usize> = (0..t.rows).collect();
        order.sort_by(|&x, &y| {
            for (k, desc) in &keys {
                let o = sort_cmp(&k.data[x], &k.data[y]);
                let o = if *desc { o.reverse() } else { o };
                if o != Ordering::Equal {
                    return o;
                }
            }
            Ordering::Equal
        });
        arr(Array::new(t.rows, t.cols, order.into_iter().flat_map(|r| t.row_vec(r)).collect()))
    });
    r.raw("UNIQUE", 1, 3, |ev, a| {
        let t = ev.array(&a[0]);
        let by_col = matches!(a.get(1).map(|e| ev.boolean(e)), Some(Ok(true)));
        let once = matches!(a.get(2).map(|e| ev.boolean(e)), Some(Ok(true)));
        let t = if by_col { t.transpose() } else { t };
        let rows: Vec<Vec<Value>> = (0..t.rows).map(|r| t.row_vec(r)).collect();
        let key = |r: &Vec<Value>| {
            r.iter().map(|v| format!("{}|{}", std::mem::discriminant(v).hash_code(), v.display().to_lowercase())).collect::<Vec<_>>().join("\u{1}")
        };
        let mut counts = std::collections::HashMap::new();
        for r in &rows {
            *counts.entry(key(r)).or_insert(0) += 1;
        }
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for r in rows {
            let k = key(&r);
            if once && counts[&k] != 1 {
                continue;
            }
            if seen.insert(k) {
                out.push(r);
            }
        }
        if out.is_empty() {
            return err(ErrorKind::Calc);
        }
        let o = Array::new(out.len(), t.cols, out.into_iter().flatten().collect());
        arr(if by_col { o.transpose() } else { o })
    });
    r.raw("TAKE", 2, 3, |ev, a| take_drop(ev, a, true));
    r.raw("DROP", 2, 3, |ev, a| take_drop(ev, a, false));
    r.raw("CHOOSEROWS", 2, 255, |ev, a| choose_rc(ev, a, true));
    r.raw("CHOOSECOLS", 2, 255, |ev, a| choose_rc(ev, a, false));
    r.raw("VSTACK", 1, 255, |ev, a| {
        let parts: Vec<Array> = a.iter().map(|e| ev.array(e)).collect();
        let cols = parts.iter().map(|p| p.cols).max().unwrap_or(1);
        let mut d = Vec::new();
        let mut rows = 0;
        for p in parts {
            for r in 0..p.rows {
                for c in 0..cols {
                    d.push(if c < p.cols { p.get(r, c).clone() } else { Value::Err(ErrorKind::NA) });
                }
            }
            rows += p.rows;
        }
        arr(Array::new(rows, cols, d))
    });
    r.raw("HSTACK", 1, 255, |ev, a| {
        let parts: Vec<Array> = a.iter().map(|e| ev.array(e)).collect();
        let rows = parts.iter().map(|p| p.rows).max().unwrap_or(1);
        let cols: usize = parts.iter().map(|p| p.cols).sum();
        let mut d = Vec::new();
        for r in 0..rows {
            for p in &parts {
                for c in 0..p.cols {
                    d.push(if r < p.rows { p.get(r, c).clone() } else { Value::Err(ErrorKind::NA) });
                }
            }
        }
        arr(Array::new(rows, cols, d))
    });
    r.raw("TOCOL", 1, 3, |ev, a| to_line(ev, a, true));
    r.raw("TOROW", 1, 3, |ev, a| to_line(ev, a, false));
    r.raw("WRAPROWS", 2, 3, |ev, a| wrap(ev, a, true));
    r.raw("WRAPCOLS", 2, 3, |ev, a| wrap(ev, a, false));
    r.raw("EXPAND", 2, 4, |ev, a| {
        let t = ev.array(&a[0]);
        let rows = opt_num(ev, a, 1, t.rows as f64).unwrap_or(0.0) as usize;
        let cols = opt_num(ev, a, 2, t.cols as f64).unwrap_or(0.0) as usize;
        let pad = a.get(3).map(|e| ev.scalar(e)).unwrap_or(Value::Err(ErrorKind::NA));
        if rows < t.rows || cols < t.cols {
            return err(ErrorKind::Value);
        }
        let mut d = Vec::new();
        for r in 0..rows {
            for c in 0..cols {
                d.push(if r < t.rows && c < t.cols { t.get(r, c).clone() } else { pad.clone() });
            }
        }
        arr(Array::new(rows, cols, d))
    });
    r.raw("HYPERLINK", 1, 2, |ev, a| match a.get(1) {
        Some(e) => ev.eval(e),
        None => ev.eval(&a[0]),
    });
    // database functions
    r.raw("DSUM", 3, 3, |ev, a| db(ev, a, |v| Value::num(v.iter().sum())));
    r.raw("DAVERAGE", 3, 3, |ev, a| db(ev, a, |v| if v.is_empty() { Value::Err(ErrorKind::Div0) } else { Value::num(v.iter().sum::<f64>() / v.len() as f64) }));
    r.raw("DCOUNT", 3, 3, |ev, a| db(ev, a, |v| Value::Num(v.len() as f64)));
    r.raw("DMAX", 3, 3, |ev, a| {
        db(ev, a, |v| Value::num(v.iter().cloned().fold(f64::NEG_INFINITY, f64::max).max(if v.is_empty() { 0.0 } else { f64::NEG_INFINITY })))
    });
    r.raw("DMIN", 3, 3, |ev, a| db(ev, a, |v| Value::num(if v.is_empty() { 0.0 } else { v.iter().cloned().fold(f64::INFINITY, f64::min) })));
    r.raw("DPRODUCT", 3, 3, |ev, a| db(ev, a, |v| Value::num(v.iter().product())));
    r.raw("DSTDEV", 3, 3, |ev, a| db(ev, a, |v| super::stats::variance(v, true).map(|x| Value::num(x.sqrt())).unwrap_or(Value::Err(ErrorKind::Div0))));
    r.raw("DVAR", 3, 3, |ev, a| db(ev, a, |v| super::stats::variance(v, true).map(Value::num).unwrap_or(Value::Err(ErrorKind::Div0))));
    r.raw("DCOUNTA", 3, 3, |ev, a| match db_rows(ev, a) {
        Ok((rows, col, t)) => Value::Num(rows.iter().filter(|r| !t.get(**r, col).is_empty()).count() as f64).into(),
        Err(e) => err(e),
    });
    r.raw("DGET", 3, 3, |ev, a| match db_rows(ev, a) {
        Ok((rows, col, t)) => match rows.len() {
            0 => err(ErrorKind::Value),
            1 => t.get(rows[0], col).clone().into(),
            _ => err(ErrorKind::Num),
        },
        Err(e) => err(e),
    });
}

trait HashCode {
    fn hash_code(&self) -> u64;
}
impl<T> HashCode for std::mem::Discriminant<T> {
    fn hash_code(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.hash(&mut h);
        h.finish()
    }
}

fn sort_cmp(a: &Value, b: &Value) -> Ordering {
    // blanks sort last
    match (a.is_empty(), b.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        _ => a.compare(b),
    }
}

fn vh_lookup(ev: &Evaluator, a: &[Expr], vertical: bool) -> Ev {
    let x = ev.value(&a[0]);
    let t = ev.array(&a[1]);
    let Ok(k) = ev.num(&a[2]) else { return err(ErrorKind::Value) };
    let approx = match a.get(3) {
        None | Some(Expr::Missing) => true,
        Some(e) => ev.boolean(e).unwrap_or(true),
    };
    let k = k as usize;
    let span = if vertical { t.cols } else { t.rows };
    if k < 1 {
        return err(ErrorKind::Value);
    }
    if k > span {
        return err(ErrorKind::Ref);
    }
    let keys = if vertical { t.col_vec(0) } else { t.row_vec(0) };
    crate::engine::eval::map1(x, |x| match match_pos(x, &keys, if approx { 1 } else { 0 }, !approx) {
        Some(i) => {
            if vertical {
                t.get(i, k - 1).clone()
            } else {
                t.get(k - 1, i).clone()
            }
        }
        None => Value::Err(ErrorKind::NA),
    })
    .into()
}

fn take_drop(ev: &Evaluator, a: &[Expr], take: bool) -> Ev {
    let t = ev.array(&a[0]);
    let rn = match a.get(1) {
        Some(Expr::Missing) | None => None,
        Some(e) => ev.num(e).ok().map(|x| x as i64),
    };
    let cn = match a.get(2) {
        Some(Expr::Missing) | None => None,
        Some(e) => ev.num(e).ok().map(|x| x as i64),
    };
    let sel = |len: usize, n: Option<i64>| -> (usize, usize) {
        match n {
            None => (0, len),
            Some(n) => {
                let k = (n.unsigned_abs() as usize).min(len);
                match (take, n >= 0) {
                    (true, true) => (0, k),
                    (true, false) => (len - k, len),
                    (false, true) => (k, len),
                    (false, false) => (0, len - k),
                }
            }
        }
    };
    let (r0, r1) = sel(t.rows, rn);
    let (c0, c1) = sel(t.cols, cn);
    if r1 <= r0 || c1 <= c0 {
        return err(ErrorKind::Calc);
    }
    let mut d = Vec::new();
    for r in r0..r1 {
        for c in c0..c1 {
            d.push(t.get(r, c).clone());
        }
    }
    arr(Array::new(r1 - r0, c1 - c0, d))
}

fn choose_rc(ev: &Evaluator, a: &[Expr], rows: bool) -> Ev {
    let t = ev.array(&a[0]);
    let t = if rows { t } else { t.transpose() };
    let mut idx = Vec::new();
    for e in &a[1..] {
        for v in ev.array(e).data {
            let Ok(k) = v.to_num() else { return err(ErrorKind::Value) };
            let k = k as i64;
            let i = if k > 0 { k - 1 } else { t.rows as i64 + k };
            if k == 0 || i < 0 || i >= t.rows as i64 {
                return err(ErrorKind::Value);
            }
            idx.push(i as usize);
        }
    }
    let out = Array::new(idx.len(), t.cols, idx.iter().flat_map(|r| t.row_vec(*r)).collect());
    arr(if rows { out } else { out.transpose() })
}

fn to_line(ev: &Evaluator, a: &[Expr], col: bool) -> Ev {
    let t = ev.array(&a[0]);
    let ignore = opt_num(ev, a, 1, 0.0).unwrap_or(0.0) as i32;
    let by_col = matches!(a.get(2).map(|e| ev.boolean(e)), Some(Ok(true)));
    let t2 = if by_col { t.transpose() } else { t };
    let d: Vec<Value> = t2
        .data
        .into_iter()
        .filter(|v| match ignore {
            1 => !v.is_empty(),
            2 => !v.is_err(),
            3 => !v.is_empty() && !v.is_err(),
            _ => true,
        })
        .collect();
    if d.is_empty() {
        return err(ErrorKind::Calc);
    }
    arr(if col { Array::column(d) } else { Array::row(d) })
}

fn wrap(ev: &Evaluator, a: &[Expr], rows: bool) -> Ev {
    let t = ev.array(&a[0]);
    let Ok(n) = ev.num(&a[1]) else { return err(ErrorKind::Value) };
    let n = n as usize;
    if n == 0 || (t.rows > 1 && t.cols > 1) {
        return err(ErrorKind::Value);
    }
    let pad = a.get(2).map(|e| ev.scalar(e)).unwrap_or(Value::Err(ErrorKind::NA));
    let k = t.data.len().div_ceil(n);
    let mut d = t.data.clone();
    d.resize(k * n, pad);
    let out = Array::new(k, n, d);
    arr(if rows { out } else { out.transpose() })
}

/// Rows of a database range matching a criteria range, plus the field's column index.
fn db_rows(ev: &Evaluator, a: &[Expr]) -> Result<(Vec<usize>, usize, Array), ErrorKind> {
    let t = ev.array(&a[0]);
    let field = ev.scalar(&a[1]);
    let crit = ev.array(&a[2]);
    let headers: Vec<String> = t.row_vec(0).iter().map(|v| v.display().to_lowercase()).collect();
    let col = match &field {
        Value::Num(n) => {
            let c = *n as usize;
            if c < 1 || c > t.cols {
                return Err(ErrorKind::Value);
            }
            c - 1
        }
        v => headers.iter().position(|h| *h == v.display().to_lowercase()).ok_or(ErrorKind::Value)?,
    };
    let ch: Vec<Option<usize>> = crit.row_vec(0).iter().map(|v| headers.iter().position(|h| *h == v.display().to_lowercase())).collect();
    let mut rows = Vec::new();
    for r in 1..t.rows {
        // criteria rows are OR-ed; cells within a row AND-ed
        let ok = (1..crit.rows).any(|cr| {
            (0..crit.cols).all(|cc| {
                let c = crit.get(cr, cc);
                if c.is_empty() {
                    return true;
                }
                match ch[cc] {
                    Some(tc) => Criteria::new(c).matches(t.get(r, tc)),
                    None => false,
                }
            })
        });
        if ok || crit.rows == 1 {
            rows.push(r);
        }
    }
    Ok((rows, col, t))
}

fn db(ev: &Evaluator, a: &[Expr], f: impl Fn(&[f64]) -> Value) -> Ev {
    match db_rows(ev, a) {
        Ok((rows, col, t)) => {
            let v: Vec<f64> = rows.iter().filter_map(|r| if let Value::Num(n) = t.get(*r, col) { Some(*n) } else { None }).collect();
            f(&v).into()
        }
        Err(e) => err(e),
    }
}

fn r1c1_to_a1(s: &str, cur: CellAddr) -> Option<String> {
    let u = s.to_ascii_uppercase();
    let rest = u.strip_prefix('R')?;
    let (rp, cp) = rest.split_once('C')?;
    let part = |p: &str, base: u32| -> Option<(u32, bool)> {
        if p.is_empty() {
            Some((base, false))
        } else if let Some(x) = p.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
            Some(((base as i64 + x.parse::<i64>().ok()?) as u32, false))
        } else {
            Some((p.parse::<u32>().ok()? - 1, true))
        }
    };
    let (r, _) = part(rp, cur.row)?;
    let (c, _) = part(cp, cur.col)?;
    Some(CellAddr::new(r, c).a1())
}
