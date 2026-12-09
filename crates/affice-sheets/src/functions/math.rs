use super::helpers::*;
use super::Registry;
use crate::engine::eval::{Ev, Evaluator};
use crate::engine::parser::Expr;
use crate::engine::value::{Array, ErrorKind, VResult, Value};
use std::f64::consts::PI;

pub fn register(r: &mut Registry) {
    r.raw("SUM", 1, 255, |ev, a| match numbers(ev, a) {
        Ok(v) => Value::num(v.iter().sum()).into(),
        Err(e) => err(e),
    });
    r.raw("PRODUCT", 1, 255, |ev, a| match numbers(ev, a) {
        Ok(v) => Value::num(if v.is_empty() { 0.0 } else { v.iter().product() }).into(),
        Err(e) => err(e),
    });
    r.raw("SUMSQ", 1, 255, |ev, a| match numbers(ev, a) {
        Ok(v) => Value::num(v.iter().map(|x| x * x).sum()).into(),
        Err(e) => err(e),
    });
    r.raw("SUMIF", 2, 3, sumif);
    r.raw("SUMIFS", 3, 255, sumifs);
    r.raw("SUMPRODUCT", 1, 255, sumproduct);
    r.raw("SUMX2MY2", 2, 2, |ev, a| sumx(ev, a, |x, y| x * x - y * y));
    r.raw("SUMX2PY2", 2, 2, |ev, a| sumx(ev, a, |x, y| x * x + y * y));
    r.raw("SUMXMY2", 2, 2, |ev, a| sumx(ev, a, |x, y| (x - y) * (x - y)));
    r.raw("SUBTOTAL", 2, 255, subtotal);
    r.raw("AGGREGATE", 3, 255, |ev, a| {
        // options (ignore hidden rows / errors) are approximated by ignoring errors
        let Ok(f) = ev.num(&a[0]) else { return err(ErrorKind::Value) };
        let vals: Vec<f64> = flatten(ev, &a[2..]).into_iter().filter_map(|i| if let Value::Num(n) = i.v { Some(n) } else { None }).collect();
        let k = if f >= 14.0 { opt_num(ev, a, 3, 1.0).ok() } else { None };
        aggregate_fn(f as i64, &vals, k).into()
    });
    r.raw("RAND", 0, 0, |ev, _| Value::Num(ev.random()).into());
    r.raw("RANDBETWEEN", 2, 2, |ev, a| {
        let (Ok(lo), Ok(hi)) = (ev.num(&a[0]), ev.num(&a[1])) else { return err(ErrorKind::Value) };
        let (lo, hi) = (lo.ceil(), hi.floor());
        if lo > hi {
            return err(ErrorKind::Num);
        }
        Value::Num(lo + (ev.random() * (hi - lo + 1.0)).floor()).into()
    });
    r.raw("RANDARRAY", 0, 5, |ev, a| {
        let rows = opt_num(ev, a, 0, 1.0).unwrap_or(1.0) as usize;
        let cols = opt_num(ev, a, 1, 1.0).unwrap_or(1.0) as usize;
        let lo = opt_num(ev, a, 2, 0.0).unwrap_or(0.0);
        let hi = opt_num(ev, a, 3, 1.0).unwrap_or(1.0);
        let whole = matches!(a.get(4).map(|e| ev.boolean(e)), Some(Ok(true)));
        if rows == 0 || cols == 0 || rows * cols > 1_000_000 || lo > hi {
            return err(ErrorKind::Value);
        }
        let d = (0..rows * cols)
            .map(|_| {
                let x = ev.random();
                Value::Num(if whole { lo.ceil() + (x * (hi.floor() - lo.ceil() + 1.0)).floor() } else { lo + x * (hi - lo) })
            })
            .collect();
        Value::from(Array::new(rows, cols, d)).into()
    });
    r.raw("SEQUENCE", 1, 4, |ev, a| {
        let rows = opt_num(ev, a, 0, 1.0).unwrap_or(1.0) as i64;
        let cols = opt_num(ev, a, 1, 1.0).unwrap_or(1.0) as i64;
        let start = opt_num(ev, a, 2, 1.0).unwrap_or(1.0);
        let step = opt_num(ev, a, 3, 1.0).unwrap_or(1.0);
        if rows <= 0 || cols <= 0 || rows * cols > 1_048_576 {
            return err(if rows <= 0 || cols <= 0 { ErrorKind::Calc } else { ErrorKind::Num });
        }
        let (rows, cols) = (rows as usize, cols as usize);
        let d = (0..rows * cols).map(|i| Value::num(start + step * i as f64)).collect();
        Value::from(Array::new(rows, cols, d)).into()
    });
    r.raw("MMULT", 2, 2, |ev, a| {
        let (x, y) = (ev.array(&a[0]), ev.array(&a[1]));
        if x.cols != y.rows {
            return err(ErrorKind::Value);
        }
        let mut d = Vec::with_capacity(x.rows * y.cols);
        for i in 0..x.rows {
            for j in 0..y.cols {
                let mut s = 0.0;
                for k in 0..x.cols {
                    match (x.get(i, k).to_num(), y.get(k, j).to_num()) {
                        (Ok(p), Ok(q)) if matches!(x.get(i, k), Value::Num(_)) && matches!(y.get(k, j), Value::Num(_)) => s += p * q,
                        _ => return err(ErrorKind::Value),
                    }
                }
                d.push(Value::num(s));
            }
        }
        Value::from(Array::new(x.rows, y.cols, d)).into()
    });
    r.raw("MDETERM", 1, 1, |ev, a| match matrix(&ev.array(&a[0])) {
        Some(m) => Value::num(det(m)).into(),
        None => err(ErrorKind::Value),
    });
    r.raw("MINVERSE", 1, 1, |ev, a| match matrix(&ev.array(&a[0])).and_then(inverse) {
        Some(m) => {
            let n = m.len();
            Value::from(Array::new(n, n, m.into_iter().flatten().map(Value::num).collect())).into()
        }
        None => err(ErrorKind::Num),
    });
    r.raw("MUNIT", 1, 1, |ev, a| {
        let n = ev.num(&a[0]).unwrap_or(0.0) as usize;
        if n == 0 || n > 4096 {
            return err(ErrorKind::Value);
        }
        Value::from(Array::new(n, n, (0..n * n).map(|i| Value::Num(if i / n == i % n { 1.0 } else { 0.0 })).collect())).into()
    });

    r.scalar("ABS", 1, 1, |a| num(n(a, 0)?.abs()));
    r.scalar("SIGN", 1, 1, |a| {
        let x = n(a, 0)?;
        num(if x > 0.0 {
            1.0
        } else if x < 0.0 {
            -1.0
        } else {
            0.0
        })
    });
    r.scalar("INT", 1, 1, |a| num(n(a, 0)?.floor()));
    r.scalar("TRUNC", 1, 2, |a| {
        let m = 10f64.powi(opt_n(a, 1, 0.0)? as i32);
        num((n(a, 0)? * m).trunc() / m)
    });
    r.scalar("ROUND", 2, 2, |a| num(round(n(a, 0)?, n(a, 1)? as i32)));
    r.scalar("ROUNDUP", 2, 2, |a| {
        let m = 10f64.powi(n(a, 1)? as i32);
        let x = n(a, 0)? * m;
        num(fix(x).abs().ceil().copysign(x) / m)
    });
    r.scalar("ROUNDDOWN", 2, 2, |a| {
        let m = 10f64.powi(n(a, 1)? as i32);
        num(fix(n(a, 0)? * m).trunc() / m)
    });
    r.scalar("MROUND", 2, 2, |a| {
        let (x, m) = (n(a, 0)?, n(a, 1)?);
        if m == 0.0 {
            return num(0.0);
        }
        if x * m < 0.0 {
            return Err(ErrorKind::Num);
        }
        num(round(x / m, 0) * m)
    });
    r.scalar("CEILING", 1, 2, |a| {
        let x = n(a, 0)?;
        let s = opt_n(a, 1, if x < 0.0 { -1.0 } else { 1.0 })?;
        if s == 0.0 {
            return num(0.0);
        }
        if x > 0.0 && s < 0.0 {
            return Err(ErrorKind::Num);
        }
        num(fix(x / s).ceil() * s)
    });
    r.scalar("CEILING.MATH", 1, 3, |a| {
        let x = n(a, 0)?;
        let s = opt_n(a, 1, 1.0)?.abs();
        let mode = opt_n(a, 2, 0.0)?;
        if s == 0.0 {
            return num(0.0);
        }
        num(if x < 0.0 && mode != 0.0 { fix(x / s).floor() * s } else { fix(x / s).ceil() * s })
    });
    r.alias("CEILING.PRECISE", "CEILING.MATH");
    r.alias("ISO.CEILING", "CEILING.MATH");
    r.scalar("FLOOR", 1, 2, |a| {
        let x = n(a, 0)?;
        let s = opt_n(a, 1, if x < 0.0 { -1.0 } else { 1.0 })?;
        if s == 0.0 {
            return if x == 0.0 { num(0.0) } else { Err(ErrorKind::Div0) };
        }
        if x > 0.0 && s < 0.0 {
            return Err(ErrorKind::Num);
        }
        num(fix(x / s).floor() * s)
    });
    r.scalar("FLOOR.MATH", 1, 3, |a| {
        let x = n(a, 0)?;
        let s = opt_n(a, 1, 1.0)?.abs();
        let mode = opt_n(a, 2, 0.0)?;
        if s == 0.0 {
            return num(0.0);
        }
        num(if x < 0.0 && mode != 0.0 { fix(x / s).ceil() * s } else { fix(x / s).floor() * s })
    });
    r.alias("FLOOR.PRECISE", "FLOOR.MATH");
    r.scalar("EVEN", 1, 1, |a| {
        let x = n(a, 0)?;
        let v = (x.abs() / 2.0).ceil() * 2.0;
        num(v.copysign(x))
    });
    r.scalar("ODD", 1, 1, |a| {
        let x = n(a, 0)?;
        let mut v = x.abs().ceil();
        if v % 2.0 == 0.0 {
            v += 1.0;
        }
        num(v.copysign(if x == 0.0 { 1.0 } else { x }))
    });
    r.scalar("MOD", 2, 2, |a| {
        let (x, d) = (n(a, 0)?, n(a, 1)?);
        if d == 0.0 {
            return Err(ErrorKind::Div0);
        }
        num(x - d * (x / d).floor())
    });
    r.scalar("QUOTIENT", 2, 2, |a| {
        let (x, d) = (n(a, 0)?, n(a, 1)?);
        if d == 0.0 {
            return Err(ErrorKind::Div0);
        }
        num((x / d).trunc())
    });
    r.scalar("POWER", 2, 2, |a| {
        let (x, y) = (n(a, 0)?, n(a, 1)?);
        if x == 0.0 && y == 0.0 {
            return Err(ErrorKind::Num);
        }
        if x == 0.0 && y < 0.0 {
            return Err(ErrorKind::Div0);
        }
        num(x.powf(y))
    });
    r.scalar("SQRT", 1, 1, |a| {
        let x = n(a, 0)?;
        if x < 0.0 {
            Err(ErrorKind::Num)
        } else {
            num(x.sqrt())
        }
    });
    r.scalar("SQRTPI", 1, 1, |a| {
        let x = n(a, 0)?;
        if x < 0.0 {
            Err(ErrorKind::Num)
        } else {
            num((x * PI).sqrt())
        }
    });
    r.scalar("EXP", 1, 1, |a| num(n(a, 0)?.exp()));
    r.scalar("LN", 1, 1, |a| {
        let x = n(a, 0)?;
        if x <= 0.0 {
            Err(ErrorKind::Num)
        } else {
            num(x.ln())
        }
    });
    r.scalar("LOG10", 1, 1, |a| {
        let x = n(a, 0)?;
        if x <= 0.0 {
            Err(ErrorKind::Num)
        } else {
            num(x.log10())
        }
    });
    r.scalar("LOG", 1, 2, |a| {
        let x = n(a, 0)?;
        let b = opt_n(a, 1, 10.0)?;
        if x <= 0.0 || b <= 0.0 {
            return Err(ErrorKind::Num);
        }
        if b == 1.0 {
            return Err(ErrorKind::Div0);
        }
        num(x.ln() / b.ln())
    });
    r.scalar("PI", 0, 0, |_| num(PI));
    r.scalar("SIN", 1, 1, |a| num(n(a, 0)?.sin()));
    r.scalar("COS", 1, 1, |a| num(n(a, 0)?.cos()));
    r.scalar("TAN", 1, 1, |a| num(n(a, 0)?.tan()));
    r.scalar("ASIN", 1, 1, |a| {
        let x = n(a, 0)?;
        if x.abs() > 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(x.asin())
        }
    });
    r.scalar("ACOS", 1, 1, |a| {
        let x = n(a, 0)?;
        if x.abs() > 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(x.acos())
        }
    });
    r.scalar("ATAN", 1, 1, |a| num(n(a, 0)?.atan()));
    r.scalar("ATAN2", 2, 2, |a| {
        let (x, y) = (n(a, 0)?, n(a, 1)?);
        if x == 0.0 && y == 0.0 {
            Err(ErrorKind::Div0)
        } else {
            num(y.atan2(x))
        }
    });
    r.scalar("SINH", 1, 1, |a| num(n(a, 0)?.sinh()));
    r.scalar("COSH", 1, 1, |a| num(n(a, 0)?.cosh()));
    r.scalar("TANH", 1, 1, |a| num(n(a, 0)?.tanh()));
    r.scalar("ASINH", 1, 1, |a| num(n(a, 0)?.asinh()));
    r.scalar("ACOSH", 1, 1, |a| {
        let x = n(a, 0)?;
        if x < 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(x.acosh())
        }
    });
    r.scalar("ATANH", 1, 1, |a| {
        let x = n(a, 0)?;
        if x.abs() >= 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(x.atanh())
        }
    });
    r.scalar("COT", 1, 1, |a| {
        let x = n(a, 0)?;
        if x == 0.0 {
            Err(ErrorKind::Div0)
        } else {
            num(1.0 / x.tan())
        }
    });
    r.scalar("CSC", 1, 1, |a| {
        let x = n(a, 0)?;
        if x == 0.0 {
            Err(ErrorKind::Div0)
        } else {
            num(1.0 / x.sin())
        }
    });
    r.scalar("SEC", 1, 1, |a| num(1.0 / n(a, 0)?.cos()));
    r.scalar("DEGREES", 1, 1, |a| num(n(a, 0)?.to_degrees()));
    r.scalar("RADIANS", 1, 1, |a| num(n(a, 0)?.to_radians()));
    r.scalar("FACT", 1, 1, |a| {
        let x = n(a, 0)?.trunc();
        if x < 0.0 {
            return Err(ErrorKind::Num);
        }
        num(fact(x))
    });
    r.scalar("FACTDOUBLE", 1, 1, |a| {
        let x = n(a, 0)?.trunc();
        if x < -1.0 {
            return Err(ErrorKind::Num);
        }
        let mut p = 1.0;
        let mut k = x;
        while k > 1.0 {
            p *= k;
            k -= 2.0;
        }
        num(p)
    });
    r.scalar("COMBIN", 2, 2, |a| {
        let (nn, k) = (n(a, 0)?.trunc(), n(a, 1)?.trunc());
        if nn < 0.0 || k < 0.0 || k > nn {
            return Err(ErrorKind::Num);
        }
        num(combin(nn, k))
    });
    r.scalar("COMBINA", 2, 2, |a| {
        let (nn, k) = (n(a, 0)?.trunc(), n(a, 1)?.trunc());
        if nn < 0.0 || k < 0.0 {
            return Err(ErrorKind::Num);
        }
        num(combin(nn + k - 1.0, k))
    });
    r.scalar("PERMUT", 2, 2, |a| {
        let (nn, k) = (n(a, 0)?.trunc(), n(a, 1)?.trunc());
        if nn < 0.0 || k < 0.0 || k > nn {
            return Err(ErrorKind::Num);
        }
        num(fact(nn) / fact(nn - k))
    });
    r.scalar("PERMUTATIONA", 2, 2, |a| num(n(a, 0)?.trunc().powf(n(a, 1)?.trunc())));
    r.raw("GCD", 1, 255, |ev, a| match numbers(ev, a) {
        Ok(v) => {
            if v.iter().any(|x| *x < 0.0) {
                return err(ErrorKind::Num);
            }
            Value::num(v.iter().fold(0.0, |g, x| gcd(g, x.trunc()))).into()
        }
        Err(e) => err(e),
    });
    r.raw("LCM", 1, 255, |ev, a| match numbers(ev, a) {
        Ok(v) => {
            if v.iter().any(|x| *x < 0.0) {
                return err(ErrorKind::Num);
            }
            Value::num(v.iter().fold(1.0, |l, x| {
                let x = x.trunc();
                if l == 0.0 || x == 0.0 {
                    0.0
                } else {
                    l * x / gcd(l, x)
                }
            }))
            .into()
        }
        Err(e) => err(e),
    });
    r.scalar("ROMAN", 1, 2, |a| {
        let mut x = n(a, 0)?.trunc() as i64;
        if !(0..=3999).contains(&x) {
            return Err(ErrorKind::Value);
        }
        let table = [
            (1000, "M"),
            (900, "CM"),
            (500, "D"),
            (400, "CD"),
            (100, "C"),
            (90, "XC"),
            (50, "L"),
            (40, "XL"),
            (10, "X"),
            (9, "IX"),
            (5, "V"),
            (4, "IV"),
            (1, "I"),
        ];
        let mut s = String::new();
        for (v, sym) in table {
            while x >= v {
                s.push_str(sym);
                x -= v;
            }
        }
        Ok(Value::from(s))
    });
    r.scalar("ARABIC", 1, 1, |a| {
        let s = t(a, 0)?.trim().to_ascii_uppercase();
        let (neg, s) = match s.strip_prefix('-') {
            Some(r) => (true, r.to_string()),
            None => (false, s),
        };
        let val = |c: char| match c {
            'I' => Some(1),
            'V' => Some(5),
            'X' => Some(10),
            'L' => Some(50),
            'C' => Some(100),
            'D' => Some(500),
            'M' => Some(1000),
            _ => None,
        };
        let v: Option<Vec<i64>> = s.chars().map(val).collect();
        let v = v.ok_or(ErrorKind::Value)?;
        let mut total = 0;
        for i in 0..v.len() {
            if i + 1 < v.len() && v[i] < v[i + 1] {
                total -= v[i];
            } else {
                total += v[i];
            }
        }
        num(if neg { -total as f64 } else { total as f64 })
    });
    r.scalar("BASE", 2, 3, |a| {
        let x = n(a, 0)?.trunc();
        let radix = n(a, 1)?.trunc() as u32;
        let len = opt_n(a, 2, 0.0)? as usize;
        if x < 0.0 || !(2..=36).contains(&radix) {
            return Err(ErrorKind::Num);
        }
        let s = to_radix(x as u64, radix);
        Ok(Value::from(format!("{:0>w$}", s, w = len)))
    });
    r.scalar("DECIMAL", 2, 2, |a| {
        let s = t(a, 0)?;
        let radix = n(a, 1)?.trunc() as u32;
        if !(2..=36).contains(&radix) {
            return Err(ErrorKind::Num);
        }
        u64::from_str_radix(s.trim(), radix).map(|v| Value::Num(v as f64)).map_err(|_| ErrorKind::Num)
    });
    r.raw("SERIESSUM", 4, 4, |ev, a| {
        let (Ok(x), Ok(nn), Ok(m)) = (ev.num(&a[0]), ev.num(&a[1]), ev.num(&a[2])) else { return err(ErrorKind::Value) };
        match array_numbers(&ev.array(&a[3])) {
            Ok(c) => Value::num(c.iter().enumerate().map(|(i, k)| k * x.powf(nn + i as f64 * m)).sum()).into(),
            Err(e) => err(e),
        }
    });
}

/// Rounds away tiny binary representation errors before ceil/floor/trunc.
fn fix(x: f64) -> f64 {
    let r = x.round();
    if (x - r).abs() < 1e-9 * x.abs().max(1.0) {
        r
    } else {
        x
    }
}

pub fn round(x: f64, d: i32) -> f64 {
    let m = 10f64.powi(d);
    let v = x * m;
    let v = fix(v);
    let r = (v.abs() + 0.5).floor().copysign(v);
    // half away from zero on exact .5, otherwise normal rounding
    let r = if (v.abs().fract() - 0.5).abs() < 1e-9 { r } else { v.round() };
    r / m
}

pub fn fact(x: f64) -> f64 {
    if x > 170.0 {
        return f64::INFINITY;
    }
    (1..=x as u64).fold(1.0, |p, k| p * k as f64)
}

pub fn combin(n: f64, k: f64) -> f64 {
    let k = k.min(n - k);
    let mut r = 1.0;
    for i in 0..k as u64 {
        r = r * (n - i as f64) / (i as f64 + 1.0);
    }
    r.round()
}

fn gcd(a: f64, b: f64) -> f64 {
    let (mut a, mut b) = (a, b);
    while b != 0.0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

pub fn to_radix(mut x: u64, radix: u32) -> String {
    if x == 0 {
        return "0".into();
    }
    let digits = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut s = Vec::new();
    while x > 0 {
        s.push(digits[(x % radix as u64) as usize]);
        x /= radix as u64;
    }
    s.reverse();
    String::from_utf8(s).unwrap()
}

fn sumif(ev: &Evaluator, a: &[Expr]) -> Ev {
    let range = ev.array(&a[0]);
    let crit = Criteria::new(&ev.scalar(&a[1]));
    let sum_range = if a.len() > 2 {
        // the sum range takes the shape of the criteria range, anchored at its top-left
        match ev.reference(&a[2]) {
            Some(mut r) => {
                r.range.r2 = r.range.r1 + range.rows as u32 - 1;
                r.range.c2 = r.range.c1 + range.cols as u32 - 1;
                ev.range_array(r)
            }
            None => ev.array(&a[2]),
        }
    } else {
        range.clone()
    };
    let mut s = 0.0;
    for (i, v) in range.data.iter().enumerate() {
        if crit.matches(v) {
            match sum_range.data.get(i) {
                Some(Value::Num(n)) => s += n,
                Some(Value::Err(e)) => return err(*e),
                _ => {}
            }
        }
    }
    Value::num(s).into()
}

fn sumifs(ev: &Evaluator, a: &[Expr]) -> Ev {
    let sr = ev.array(&a[0]);
    match criteria_mask(ev, &a[1..], sr.rows, sr.cols) {
        Ok(mask) => {
            let mut s = 0.0;
            for (i, v) in sr.data.iter().enumerate() {
                if mask[i] {
                    match v {
                        Value::Num(n) => s += n,
                        Value::Err(e) => return err(*e),
                        _ => {}
                    }
                }
            }
            Value::num(s).into()
        }
        Err(e) => err(e),
    }
}

fn sumproduct(ev: &Evaluator, a: &[Expr]) -> Ev {
    let arrays: Vec<Array> = a.iter().map(|e| ev.array(e)).collect();
    let (rows, cols) = (arrays[0].rows, arrays[0].cols);
    if arrays.iter().any(|x| x.rows != rows || x.cols != cols) {
        return err(ErrorKind::Value);
    }
    let mut s = 0.0;
    for i in 0..rows * cols {
        let mut p = 1.0;
        for arr in &arrays {
            match &arr.data[i] {
                Value::Num(n) => p *= n,
                Value::Err(e) => return err(*e),
                _ => p = 0.0,
            }
        }
        s += p;
    }
    Value::num(s).into()
}

fn sumx(ev: &Evaluator, a: &[Expr], f: fn(f64, f64) -> f64) -> Ev {
    match paired(&ev.array(&a[0]), &ev.array(&a[1])) {
        Ok((x, y)) => Value::num(x.iter().zip(&y).map(|(p, q)| f(*p, *q)).sum()).into(),
        Err(e) => err(e),
    }
}

fn subtotal(ev: &Evaluator, a: &[Expr]) -> Ev {
    let Ok(f) = ev.num(&a[0]) else { return err(ErrorKind::Value) };
    let f = f as i64;
    let skip_hidden = f > 100;
    let f = f % 100;
    let mut vals = Vec::new();
    let mut counta = 0;
    for e in &a[1..] {
        if let Some(r) = ev.reference(e) {
            let sheet = &ev.wb.sheets[r.sheet];
            let arr = ev.range_array(r);
            for i in 0..arr.rows {
                let row = r.range.r1 + i as u32;
                if skip_hidden && sheet.hidden_rows.contains(&row) {
                    continue;
                }
                for j in 0..arr.cols {
                    // nested SUBTOTALs are ignored
                    let addr = crate::CellAddr::new(row, r.range.c1 + j as u32);
                    if sheet.cells.get(&addr).and_then(|c| c.formula.as_ref()).is_some_and(|f| f.to_ascii_uppercase().contains("SUBTOTAL(")) {
                        continue;
                    }
                    match arr.get(i, j) {
                        Value::Num(n) => {
                            vals.push(*n);
                            counta += 1;
                        }
                        Value::Err(e) => return err(*e),
                        Value::Empty => {}
                        _ => counta += 1,
                    }
                }
            }
        }
    }
    if f == 3 {
        return Value::Num(counta as f64).into();
    }
    aggregate_fn(f, &vals, None).into()
}

fn aggregate_fn(f: i64, v: &[f64], k: Option<f64>) -> Value {
    use super::stats::{mean, median, percentile_inc, variance};
    let n = v.len() as f64;
    match f {
        1 => {
            if v.is_empty() {
                Value::Err(ErrorKind::Div0)
            } else {
                Value::num(mean(v))
            }
        }
        2 | 3 => Value::Num(n),
        4 => Value::num(v.iter().cloned().fold(f64::NEG_INFINITY, f64::max).max(if v.is_empty() { 0.0 } else { f64::NEG_INFINITY })),
        5 => Value::num(if v.is_empty() { 0.0 } else { v.iter().cloned().fold(f64::INFINITY, f64::min) }),
        6 => Value::num(v.iter().product()),
        7 => variance(v, true).map(|x| Value::num(x.sqrt())).unwrap_or(Value::Err(ErrorKind::Div0)),
        8 => variance(v, false).map(|x| Value::num(x.sqrt())).unwrap_or(Value::Err(ErrorKind::Div0)),
        9 => Value::num(v.iter().sum()),
        10 => variance(v, true).map(Value::num).unwrap_or(Value::Err(ErrorKind::Div0)),
        11 => variance(v, false).map(Value::num).unwrap_or(Value::Err(ErrorKind::Div0)),
        12 => median(v).map(Value::num).unwrap_or(Value::Err(ErrorKind::Num)),
        14 | 15 => {
            let mut s = v.to_vec();
            s.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let k = k.unwrap_or(1.0) as usize;
            if k == 0 || k > s.len() {
                return Value::Err(ErrorKind::Num);
            }
            Value::num(if f == 14 { s[s.len() - k] } else { s[k - 1] })
        }
        16 => percentile_inc(v, k.unwrap_or(0.5)).map(Value::num).unwrap_or(Value::Err(ErrorKind::Num)),
        _ => Value::Err(ErrorKind::Value),
    }
}

fn matrix(a: &Array) -> Option<Vec<Vec<f64>>> {
    if a.rows != a.cols {
        return None;
    }
    let mut m = vec![vec![0.0; a.cols]; a.rows];
    for i in 0..a.rows {
        for j in 0..a.cols {
            match a.get(i, j) {
                Value::Num(x) => m[i][j] = *x,
                _ => return None,
            }
        }
    }
    Some(m)
}

fn det(mut m: Vec<Vec<f64>>) -> f64 {
    let n = m.len();
    let mut d = 1.0;
    for c in 0..n {
        let p = (c..n).max_by(|&a, &b| m[a][c].abs().partial_cmp(&m[b][c].abs()).unwrap()).unwrap();
        if m[p][c].abs() < 1e-300 {
            return 0.0;
        }
        if p != c {
            m.swap(p, c);
            d = -d;
        }
        d *= m[c][c];
        for r in c + 1..n {
            let f = m[r][c] / m[c][c];
            for k in c..n {
                m[r][k] -= f * m[c][k];
            }
        }
    }
    d
}

fn inverse(m: Vec<Vec<f64>>) -> Option<Vec<Vec<f64>>> {
    let n = m.len();
    let mut a: Vec<Vec<f64>> = m
        .into_iter()
        .enumerate()
        .map(|(i, mut r)| {
            r.extend((0..n).map(|j| if i == j { 1.0 } else { 0.0 }));
            r
        })
        .collect();
    for c in 0..n {
        let p = (c..n).max_by(|&x, &y| a[x][c].abs().partial_cmp(&a[y][c].abs()).unwrap())?;
        if a[p][c].abs() < 1e-12 {
            return None;
        }
        a.swap(p, c);
        let piv = a[c][c];
        for k in 0..2 * n {
            a[c][k] /= piv;
        }
        for r in 0..n {
            if r != c {
                let f = a[r][c];
                for k in 0..2 * n {
                    a[r][k] -= f * a[c][k];
                }
            }
        }
    }
    Some(a.into_iter().map(|r| r[n..].to_vec()).collect())
}

#[allow(dead_code)]
fn _unused(_: VResult<()>) {}
