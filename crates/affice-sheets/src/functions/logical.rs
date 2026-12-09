use super::helpers::*;
use super::Registry;
use crate::engine::eval::{broadcast2, Ev, Evaluator};
use crate::engine::parser::Expr;
use crate::engine::value::{Array, ErrorKind, Lambda, Value};
use std::rc::Rc;

pub fn register(r: &mut Registry) {
    r.raw("IF", 1, 3, |ev, a| {
        let c = ev.value(&a[0]);
        let branch = |i: usize, default: Value| -> Ev {
            match a.get(i) {
                None => default.into(),
                Some(Expr::Missing) => Value::Num(0.0).into(),
                Some(e) => ev.eval(e),
            }
        };
        match c {
            Value::Array(arr) => {
                let t = ev.deref(branch(1, Value::Bool(true)));
                let f = ev.deref(branch(2, Value::Bool(false)));
                let cond = Value::Array(arr);
                let pick = broadcast2(cond, t, |c, t| match c.to_bool() {
                    Ok(true) => t.clone(),
                    Ok(false) => Value::Text("\u{0}F".into()),
                    Err(e) => Value::Err(e),
                });
                broadcast2(pick, f, |p, f| if matches!(p, Value::Text(t) if &**t == "\u{0}F") { f.clone() } else { p.clone() }).into()
            }
            c => match c.to_bool() {
                Ok(true) => branch(1, Value::Bool(true)),
                Ok(false) => branch(2, Value::Bool(false)),
                Err(e) => err(e),
            },
        }
    });
    r.raw("IFS", 2, 254, |ev, a| {
        for ch in a.chunks(2) {
            if ch.len() < 2 {
                return err(ErrorKind::NA);
            }
            match ev.boolean(&ch[0]) {
                Ok(true) => return ev.eval(&ch[1]),
                Ok(false) => {}
                Err(e) => return err(e),
            }
        }
        err(ErrorKind::NA)
    });
    r.raw("AND", 1, 255, |ev, a| logic(ev, a, |v| v.iter().all(|x| *x)));
    r.raw("OR", 1, 255, |ev, a| logic(ev, a, |v| v.iter().any(|x| *x)));
    r.raw("XOR", 1, 255, |ev, a| logic(ev, a, |v| v.iter().filter(|x| **x).count() % 2 == 1));
    r.scalar("NOT", 1, 1, |a| Ok(Value::Bool(!a[0].to_bool()?)));
    r.scalar("TRUE", 0, 0, |_| Ok(Value::Bool(true)));
    r.scalar("FALSE", 0, 0, |_| Ok(Value::Bool(false)));
    r.raw("IFERROR", 2, 2, |ev, a| {
        let v = ev.value(&a[0]);
        match v {
            Value::Array(_) => {
                let alt = ev.value(&a[1]);
                broadcast2(v, alt, |x, y| if x.is_err() { y.clone() } else { x.clone() }).into()
            }
            Value::Err(_) => ev.eval(&a[1]),
            v => v.into(),
        }
    });
    r.raw("IFNA", 2, 2, |ev, a| {
        let v = ev.value(&a[0]);
        match v {
            Value::Array(_) => {
                let alt = ev.value(&a[1]);
                broadcast2(v, alt, |x, y| if *x == Value::Err(ErrorKind::NA) { y.clone() } else { x.clone() }).into()
            }
            Value::Err(ErrorKind::NA) => ev.eval(&a[1]),
            v => v.into(),
        }
    });
    r.raw("SWITCH", 3, 254, |ev, a| {
        let v = ev.scalar(&a[0]);
        if let Value::Err(e) = v {
            return err(e);
        }
        let rest = &a[1..];
        let mut i = 0;
        while i + 1 < rest.len() {
            let c = ev.scalar(&rest[i]);
            if c.compare(&v) == std::cmp::Ordering::Equal && std::mem::discriminant(&c) == std::mem::discriminant(&v) {
                return ev.eval(&rest[i + 1]);
            }
            i += 2;
        }
        if rest.len() % 2 == 1 {
            ev.eval(&rest[rest.len() - 1])
        } else {
            err(ErrorKind::NA)
        }
    });
    r.raw("LET", 3, 255, |ev, a| {
        if a.len() % 2 == 0 {
            return err(ErrorKind::Value);
        }
        ev.push_scope(vec![]);
        for ch in a[..a.len() - 1].chunks(2) {
            let Expr::Name(n) = &ch[0] else {
                ev.pop_scope();
                return err(ErrorKind::Value);
            };
            let v = match ev.eval(&ch[1]) {
                Ev::R(r) => Ev::R(r),
                Ev::V(v) => Ev::V(v),
            };
            ev.bind(n.clone(), v);
        }
        let r = ev.eval(&a[a.len() - 1]);
        let r = match r {
            Ev::R(x) => Ev::R(x),
            Ev::V(v) => Ev::V(v),
        };
        ev.pop_scope();
        r
    });
    r.raw("LAMBDA", 1, 255, |ev, a| {
        let mut params = Vec::new();
        for p in &a[..a.len() - 1] {
            match p {
                Expr::Name(n) => params.push(n.clone()),
                _ => return err(ErrorKind::Value),
            }
        }
        Value::Lambda(Rc::new(Lambda { params, body: Rc::new(a[a.len() - 1].clone()), env: ev.capture() })).into()
    });
    r.raw("MAP", 2, 255, |ev, a| {
        let Some(l) = lambda(ev, &a[a.len() - 1]) else { return err(ErrorKind::Value) };
        let arrays: Vec<Array> = a[..a.len() - 1].iter().map(|e| ev.array(e)).collect();
        let (rows, cols) = (arrays[0].rows, arrays[0].cols);
        let mut out = Vec::with_capacity(rows * cols);
        for r in 0..rows {
            for c in 0..cols {
                let args = arrays.iter().map(|x| x.get_b(r, c)).collect();
                out.push(ev.invoke_values(&l, args).scalar());
            }
        }
        Value::from(Array::new(rows, cols, out)).into()
    });
    r.raw("REDUCE", 3, 3, |ev, a| {
        let Some(l) = lambda(ev, &a[2]) else { return err(ErrorKind::Value) };
        let mut acc = ev.value(&a[0]);
        for v in ev.array(&a[1]).data {
            acc = ev.invoke_values(&l, vec![acc, v]);
        }
        acc.into()
    });
    r.raw("SCAN", 3, 3, |ev, a| {
        let Some(l) = lambda(ev, &a[2]) else { return err(ErrorKind::Value) };
        let arr = ev.array(&a[1]);
        let mut acc = ev.value(&a[0]);
        let mut out = Vec::with_capacity(arr.data.len());
        for v in &arr.data {
            acc = ev.invoke_values(&l, vec![acc, v.clone()]);
            out.push(acc.scalar());
        }
        Value::from(Array::new(arr.rows, arr.cols, out)).into()
    });
    r.raw("BYROW", 2, 2, |ev, a| {
        let Some(l) = lambda(ev, &a[1]) else { return err(ErrorKind::Value) };
        let arr = ev.array(&a[0]);
        let out = (0..arr.rows).map(|r| ev.invoke_values(&l, vec![Value::from(Array::row(arr.row_vec(r)))]).scalar()).collect();
        Value::from(Array::column(out)).into()
    });
    r.raw("BYCOL", 2, 2, |ev, a| {
        let Some(l) = lambda(ev, &a[1]) else { return err(ErrorKind::Value) };
        let arr = ev.array(&a[0]);
        let out = (0..arr.cols).map(|c| ev.invoke_values(&l, vec![Value::from(Array::column(arr.col_vec(c)))]).scalar()).collect();
        Value::from(Array::row(out)).into()
    });
    r.raw("MAKEARRAY", 3, 3, |ev, a| {
        let (Ok(rows), Ok(cols)) = (ev.num(&a[0]), ev.num(&a[1])) else { return err(ErrorKind::Value) };
        let Some(l) = lambda(ev, &a[2]) else { return err(ErrorKind::Value) };
        let (rows, cols) = (rows as usize, cols as usize);
        if rows == 0 || cols == 0 || rows * cols > 1_000_000 {
            return err(ErrorKind::Value);
        }
        let mut out = Vec::with_capacity(rows * cols);
        for r in 0..rows {
            for c in 0..cols {
                out.push(ev.invoke_values(&l, vec![Value::Num(r as f64 + 1.0), Value::Num(c as f64 + 1.0)]).scalar());
            }
        }
        Value::from(Array::new(rows, cols, out)).into()
    });
}

fn lambda(ev: &Evaluator, e: &Expr) -> Option<Rc<Lambda>> {
    match ev.value(e) {
        Value::Lambda(l) => Some(l),
        _ => None,
    }
}

fn logic(ev: &Evaluator, a: &[Expr], f: impl Fn(&[bool]) -> bool) -> Ev {
    let mut vals = Vec::new();
    for it in flatten(ev, a) {
        match &it.v {
            Value::Bool(b) => vals.push(*b),
            Value::Num(n) => vals.push(*n != 0.0),
            Value::Err(e) => return err(*e),
            Value::Text(_) if it.direct => match it.v.to_bool() {
                Ok(b) => vals.push(b),
                Err(e) => return err(e),
            },
            _ => {}
        }
    }
    if vals.is_empty() {
        return err(ErrorKind::Value);
    }
    Value::Bool(f(&vals)).into()
}
