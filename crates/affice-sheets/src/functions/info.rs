use super::helpers::*;
use super::Registry;
use crate::engine::eval::Ev;
use crate::engine::parser::Expr;
use crate::engine::value::{ErrorKind, Value};

pub fn register(r: &mut Registry) {
    r.scalar("ISBLANK", 1, 1, |a| Ok(Value::Bool(a[0].is_empty())));
    r.scalar("ISNUMBER", 1, 1, |a| Ok(Value::Bool(matches!(a[0], Value::Num(_)))));
    r.scalar("ISTEXT", 1, 1, |a| Ok(Value::Bool(matches!(a[0], Value::Text(_)))));
    r.scalar("ISNONTEXT", 1, 1, |a| Ok(Value::Bool(!matches!(a[0], Value::Text(_)))));
    r.scalar("ISLOGICAL", 1, 1, |a| Ok(Value::Bool(matches!(a[0], Value::Bool(_)))));
    r.scalar("ISERROR", 1, 1, |a| Ok(Value::Bool(a[0].is_err())));
    r.scalar("ISERR", 1, 1, |a| Ok(Value::Bool(a[0].is_err() && a[0] != Value::Err(ErrorKind::NA))));
    r.scalar("ISNA", 1, 1, |a| Ok(Value::Bool(a[0] == Value::Err(ErrorKind::NA))));
    r.scalar("ISEVEN", 1, 1, |a| Ok(Value::Bool(n(a, 0)?.trunc() % 2.0 == 0.0)));
    r.scalar("ISODD", 1, 1, |a| Ok(Value::Bool(n(a, 0)?.trunc() % 2.0 != 0.0)));
    r.raw("ISREF", 1, 1, |ev, a| Value::Bool(matches!(ev.eval(&a[0]), Ev::R(_))).into());
    r.raw("ISFORMULA", 1, 1, |ev, a| match ev.reference(&a[0]) {
        Some(rf) => Value::Bool(ev.wb.sheets[rf.sheet].cells.get(&rf.range.start()).is_some_and(|c| c.formula.is_some())).into(),
        None => err(ErrorKind::Value),
    });
    r.raw("FORMULATEXT", 1, 1, |ev, a| match ev.reference(&a[0]) {
        Some(rf) => match ev.wb.sheets[rf.sheet].cells.get(&rf.range.start()).and_then(|c| c.formula.clone()) {
            Some(f) => Value::from(format!("={f}")).into(),
            None => err(ErrorKind::NA),
        },
        None => err(ErrorKind::Value),
    });
    r.raw("ISOMITTED", 1, 1, |_, a| Value::Bool(matches!(a[0], Expr::Missing)).into());
    r.scalar("NA", 0, 0, |_| Err(ErrorKind::NA));
    r.raw("ERROR.TYPE", 1, 1, |ev, a| match ev.scalar(&a[0]) {
        Value::Err(e) => Value::Num(e.code()).into(),
        _ => err(ErrorKind::NA),
    });
    r.raw("TYPE", 1, 1, |ev, a| {
        Value::Num(match ev.value(&a[0]) {
            Value::Num(_) | Value::Empty => 1.0,
            Value::Text(_) => 2.0,
            Value::Bool(_) => 4.0,
            Value::Err(_) => 16.0,
            Value::Array(_) => 64.0,
            Value::Lambda(_) => 128.0,
        })
        .into()
    });
    r.scalar("N", 1, 1, |a| {
        Ok(match &a[0] {
            Value::Num(x) => Value::Num(*x),
            Value::Bool(b) => Value::Num(if *b { 1.0 } else { 0.0 }),
            Value::Err(e) => Value::Err(*e),
            _ => Value::Num(0.0),
        })
    });
    r.raw("SHEET", 0, 1, |ev, a| match a.first() {
        None => Value::Num(ev.cur.get().0 as f64 + 1.0).into(),
        Some(e) => match ev.reference(e) {
            Some(r) => Value::Num(r.sheet as f64 + 1.0).into(),
            None => match ev.text(e) {
                Ok(t) => ev.wb.sheet_index(&t).map(|i| Value::Num(i as f64 + 1.0)).unwrap_or(Value::Err(ErrorKind::NA)).into(),
                Err(e) => err(e),
            },
        },
    });
    r.raw("SHEETS", 0, 1, |ev, _| Value::Num(ev.wb.sheets.len() as f64).into());
    r.raw("CELL", 1, 2, |ev, a| {
        let Ok(kind) = ev.text(&a[0]) else { return err(ErrorKind::Value) };
        let rf = a.get(1).and_then(|e| ev.reference(e));
        let (sheet, at) = match rf {
            Some(r) => (r.sheet, r.range.start()),
            None => ev.cur.get(),
        };
        match kind.to_ascii_lowercase().as_str() {
            "address" => Value::from(format!("${}${}", crate::engine::address::col_name(at.col), at.row + 1)).into(),
            "row" => Value::Num(at.row as f64 + 1.0).into(),
            "col" => Value::Num(at.col as f64 + 1.0).into(),
            "contents" => ev.cell(sheet, at).into(),
            "type" => Value::from(match ev.cell(sheet, at) {
                Value::Empty => "b",
                Value::Text(_) => "l",
                _ => "v",
            })
            .into(),
            "format" => Value::from(ev.wb.cell_style(sheet, at).num_fmt().to_string()).into(),
            "sheetname" => Value::from(ev.wb.sheets[sheet].name.clone()).into(),
            _ => err(ErrorKind::Value),
        }
    });
}
