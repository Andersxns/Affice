use super::helpers::*;
use super::Registry;
use crate::engine::value::{ErrorKind, VResult, Value};

fn pmt(rate: f64, nper: f64, pv: f64, fv: f64, typ: f64) -> f64 {
    if rate == 0.0 {
        return -(pv + fv) / nper;
    }
    let f = (1.0 + rate).powf(nper);
    -(rate * (pv * f + fv)) / ((1.0 + rate * typ) * (f - 1.0))
}

fn fv(rate: f64, nper: f64, pmt: f64, pv: f64, typ: f64) -> f64 {
    if rate == 0.0 {
        return -(pv + pmt * nper);
    }
    let f = (1.0 + rate).powf(nper);
    -(pv * f + pmt * (1.0 + rate * typ) * (f - 1.0) / rate)
}

fn ipmt(rate: f64, per: f64, nper: f64, pv: f64, f: f64, typ: f64) -> f64 {
    let p = pmt(rate, nper, pv, f, typ);
    let mut i = if per == 1.0 {
        if typ == 1.0 {
            0.0
        } else {
            -pv
        }
    } else if typ == 1.0 {
        fv(rate, per - 2.0, p, pv, 1.0) - p
    } else {
        fv(rate, per - 1.0, p, pv, 0.0)
    };
    i *= rate;
    i
}

fn npv(rate: f64, flows: &[f64]) -> f64 {
    flows.iter().enumerate().map(|(i, c)| c / (1.0 + rate).powi(i as i32 + 1)).sum()
}

/// Newton's method with a bisection fallback.
fn solve(f: impl Fn(f64) -> f64, guess: f64) -> Option<f64> {
    let mut x = guess;
    for _ in 0..100 {
        let y = f(x);
        if y.abs() < 1e-10 {
            return Some(x);
        }
        let h = 1e-7 * x.abs().max(1e-4);
        let d = (f(x + h) - y) / h;
        if d == 0.0 || !d.is_finite() {
            break;
        }
        let nx = x - y / d;
        if !nx.is_finite() || nx <= -1.0 {
            break;
        }
        if (nx - x).abs() < 1e-12 {
            return Some(nx);
        }
        x = nx;
    }
    // bisection over (-0.99, 10)
    let (mut lo, mut hi) = (-0.99, 10.0);
    if f(lo).signum() == f(hi).signum() {
        return None;
    }
    for _ in 0..300 {
        let mid = (lo + hi) / 2.0;
        if f(lo).signum() == f(mid).signum() {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some((lo + hi) / 2.0)
}

fn v(x: f64) -> VResult<Value> {
    num(x)
}

pub fn register(r: &mut Registry) {
    r.scalar("PMT", 3, 5, |a| v(pmt(n(a, 0)?, n(a, 1)?, n(a, 2)?, opt_n(a, 3, 0.0)?, opt_n(a, 4, 0.0)?)));
    r.scalar("FV", 3, 5, |a| v(fv(n(a, 0)?, n(a, 1)?, n(a, 2)?, opt_n(a, 3, 0.0)?, opt_n(a, 4, 0.0)?)));
    r.scalar("PV", 3, 5, |a| {
        let (rate, nper, p, f, typ) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, opt_n(a, 3, 0.0)?, opt_n(a, 4, 0.0)?);
        if rate == 0.0 {
            return v(-p * nper - f);
        }
        let k = (1.0 + rate).powf(nper);
        v(-(f + p * (1.0 + rate * typ) * (k - 1.0) / rate) / k)
    });
    r.scalar("NPER", 3, 5, |a| {
        let (rate, p, pv, f, typ) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, opt_n(a, 3, 0.0)?, opt_n(a, 4, 0.0)?);
        if rate == 0.0 {
            if p == 0.0 {
                return Err(ErrorKind::Num);
            }
            return v(-(pv + f) / p);
        }
        let z = p * (1.0 + rate * typ) / rate;
        let x = (-f + z) / (pv + z);
        if x <= 0.0 {
            return Err(ErrorKind::Num);
        }
        v(x.ln() / (1.0 + rate).ln())
    });
    r.scalar("RATE", 3, 6, |a| {
        let (nper, p, pv, f, typ, guess) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, opt_n(a, 3, 0.0)?, opt_n(a, 4, 0.0)?, opt_n(a, 5, 0.1)?);
        solve(|r| if r == 0.0 { pv + p * nper + f } else { pv * (1.0 + r).powf(nper) + p * (1.0 + r * typ) * ((1.0 + r).powf(nper) - 1.0) / r + f }, guess)
            .map(Value::Num)
            .ok_or(ErrorKind::Num)
    });
    r.scalar("IPMT", 4, 6, |a| {
        let (rate, per, nper, pv) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, n(a, 3)?);
        if per < 1.0 || per > nper {
            return Err(ErrorKind::Num);
        }
        v(ipmt(rate, per, nper, pv, opt_n(a, 4, 0.0)?, opt_n(a, 5, 0.0)?))
    });
    r.scalar("PPMT", 4, 6, |a| {
        let (rate, per, nper, pv, f, typ) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, n(a, 3)?, opt_n(a, 4, 0.0)?, opt_n(a, 5, 0.0)?);
        if per < 1.0 || per > nper {
            return Err(ErrorKind::Num);
        }
        v(pmt(rate, nper, pv, f, typ) - ipmt(rate, per, nper, pv, f, typ))
    });
    r.scalar("CUMIPMT", 6, 6, |a| {
        let (rate, nper, pv, s, e, typ) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, n(a, 3)?, n(a, 4)?, n(a, 5)?);
        if rate <= 0.0 || nper <= 0.0 || pv <= 0.0 || s < 1.0 || e < s || e > nper {
            return Err(ErrorKind::Num);
        }
        v((s as i64..=e as i64).map(|p| ipmt(rate, p as f64, nper, pv, 0.0, typ)).sum())
    });
    r.scalar("CUMPRINC", 6, 6, |a| {
        let (rate, nper, pv, s, e, typ) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, n(a, 3)?, n(a, 4)?, n(a, 5)?);
        if rate <= 0.0 || nper <= 0.0 || pv <= 0.0 || s < 1.0 || e < s || e > nper {
            return Err(ErrorKind::Num);
        }
        let p = pmt(rate, nper, pv, 0.0, typ);
        v((s as i64..=e as i64).map(|k| p - ipmt(rate, k as f64, nper, pv, 0.0, typ)).sum())
    });
    r.raw("NPV", 2, 255, |ev, a| {
        let Ok(rate) = ev.num(&a[0]) else { return err(ErrorKind::Value) };
        match numbers(ev, &a[1..]) {
            Ok(f) => Value::num(npv(rate, &f)).into(),
            Err(e) => err(e),
        }
    });
    r.raw("IRR", 1, 2, |ev, a| {
        let f = match array_numbers(&ev.array(&a[0])) {
            Ok(f) => f,
            Err(e) => return err(e),
        };
        let guess = opt_num(ev, a, 1, 0.1).unwrap_or(0.1);
        if !f.iter().any(|x| *x > 0.0) || !f.iter().any(|x| *x < 0.0) {
            return err(ErrorKind::Num);
        }
        solve(|r| f.iter().enumerate().map(|(i, c)| c / (1.0 + r).powi(i as i32)).sum(), guess).map(Value::Num).unwrap_or(Value::Err(ErrorKind::Num)).into()
    });
    r.raw("MIRR", 3, 3, |ev, a| {
        let f = match array_numbers(&ev.array(&a[0])) {
            Ok(f) => f,
            Err(e) => return err(e),
        };
        let (Ok(fr), Ok(rr)) = (ev.num(&a[1]), ev.num(&a[2])) else { return err(ErrorKind::Value) };
        let n = f.len() as f64;
        let pos: f64 = f.iter().enumerate().filter(|(_, c)| **c > 0.0).map(|(i, c)| c * (1.0 + rr).powf(n - 1.0 - i as f64)).sum();
        let neg: f64 = f.iter().enumerate().filter(|(_, c)| **c < 0.0).map(|(i, c)| c / (1.0 + fr).powi(i as i32)).sum();
        if pos == 0.0 || neg == 0.0 {
            return err(ErrorKind::Div0);
        }
        Value::num((pos / -neg).powf(1.0 / (n - 1.0)) - 1.0).into()
    });
    r.raw("XNPV", 3, 3, |ev, a| {
        let Ok(rate) = ev.num(&a[0]) else { return err(ErrorKind::Value) };
        match paired(&ev.array(&a[1]), &ev.array(&a[2])) {
            Ok((f, d)) if !d.is_empty() => Value::num(f.iter().zip(&d).map(|(c, t)| c / (1.0 + rate).powf((t - d[0]) / 365.0)).sum()).into(),
            Ok(_) => err(ErrorKind::Num),
            Err(e) => err(e),
        }
    });
    r.raw("XIRR", 2, 3, |ev, a| match paired(&ev.array(&a[0]), &ev.array(&a[1])) {
        Ok((f, d)) if !d.is_empty() => {
            let guess = opt_num(ev, a, 2, 0.1).unwrap_or(0.1);
            solve(|r| f.iter().zip(&d).map(|(c, t)| c / (1.0 + r).powf((t - d[0]) / 365.0)).sum(), guess)
                .map(Value::Num)
                .unwrap_or(Value::Err(ErrorKind::Num))
                .into()
        }
        Ok(_) => err(ErrorKind::Num),
        Err(e) => err(e),
    });
    r.scalar("SLN", 3, 3, |a| {
        let life = n(a, 2)?;
        if life == 0.0 {
            Err(ErrorKind::Div0)
        } else {
            v((n(a, 0)? - n(a, 1)?) / life)
        }
    });
    r.scalar("SYD", 4, 4, |a| {
        let (c, s, l, p) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, n(a, 3)?);
        if l <= 0.0 || p < 1.0 || p > l {
            return Err(ErrorKind::Num);
        }
        v((c - s) * (l - p + 1.0) * 2.0 / (l * (l + 1.0)))
    });
    r.scalar("DDB", 4, 5, |a| {
        let (c, s, l, p, f) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, n(a, 3)?, opt_n(a, 4, 2.0)?);
        if l <= 0.0 || p < 1.0 || p > l || c < 0.0 {
            return Err(ErrorKind::Num);
        }
        let mut book = c;
        let mut dep = 0.0;
        for _ in 0..p as i64 {
            dep = (book * f / l).min((book - s).max(0.0));
            book -= dep;
        }
        v(dep)
    });
    r.scalar("DB", 4, 5, |a| {
        let (c, s, l, p, m) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, n(a, 3)?, opt_n(a, 4, 12.0)?);
        if c <= 0.0 || l <= 0.0 || p < 1.0 || p > l + 1.0 {
            return Err(ErrorKind::Num);
        }
        let rate = ((1.0 - (s / c).powf(1.0 / l)) * 1000.0).round() / 1000.0;
        let mut total = 0.0;
        let mut dep = c * rate * m / 12.0;
        if p == 1.0 {
            return v(dep);
        }
        total += dep;
        for k in 2..=p as i64 {
            dep = if k as f64 == l + 1.0 { (c - total) * rate * (12.0 - m) / 12.0 } else { (c - total) * rate };
            total += dep;
        }
        v(dep)
    });
    r.scalar("EFFECT", 2, 2, |a| {
        let (r, np) = (n(a, 0)?, n(a, 1)?.trunc());
        if r <= 0.0 || np < 1.0 {
            Err(ErrorKind::Num)
        } else {
            v((1.0 + r / np).powf(np) - 1.0)
        }
    });
    r.scalar("NOMINAL", 2, 2, |a| {
        let (r, np) = (n(a, 0)?, n(a, 1)?.trunc());
        if r <= 0.0 || np < 1.0 {
            Err(ErrorKind::Num)
        } else {
            v(np * ((1.0 + r).powf(1.0 / np) - 1.0))
        }
    });
    r.scalar("RRI", 3, 3, |a| {
        let (np, pv, fv) = (n(a, 0)?, n(a, 1)?, n(a, 2)?);
        if np <= 0.0 || pv == 0.0 {
            Err(ErrorKind::Num)
        } else {
            v((fv / pv).powf(1.0 / np) - 1.0)
        }
    });
    r.scalar("PDURATION", 3, 3, |a| {
        let (r, pv, fv) = (n(a, 0)?, n(a, 1)?, n(a, 2)?);
        if r <= 0.0 || pv <= 0.0 || fv <= 0.0 {
            Err(ErrorKind::Num)
        } else {
            v((fv.ln() - pv.ln()) / (1.0 + r).ln())
        }
    });
    r.scalar("ISPMT", 4, 4, |a| {
        let (r, per, np, pv) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, n(a, 3)?);
        v(pv * r * (per / np - 1.0))
    });
}
