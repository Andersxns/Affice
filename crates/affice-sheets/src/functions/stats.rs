use super::helpers::*;
use super::Registry;
use crate::engine::eval::{Ev, Evaluator};
use crate::engine::parser::Expr;
use crate::engine::value::{Array, ErrorKind, VResult, Value};

pub fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}

/// Sample (`sample = true`) or population variance.
pub fn variance(v: &[f64], sample: bool) -> Option<f64> {
    let n = v.len() as f64;
    if v.is_empty() || (sample && v.len() < 2) {
        return None;
    }
    let m = mean(v);
    Some(v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / if sample { n - 1.0 } else { n })
}

pub fn median(v: &[f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = s.len();
    Some(if n % 2 == 1 { s[n / 2] } else { (s[n / 2 - 1] + s[n / 2]) / 2.0 })
}

pub fn percentile_inc(v: &[f64], k: f64) -> Option<f64> {
    if v.is_empty() || !(0.0..=1.0).contains(&k) {
        return None;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let pos = k * (s.len() - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    Some(s[lo] + (s[hi] - s[lo]) * (pos - lo as f64))
}

fn percentile_exc(v: &[f64], k: f64) -> Option<f64> {
    let n = v.len() as f64;
    if v.is_empty() || k <= 0.0 || k >= 1.0 {
        return None;
    }
    let pos = k * (n + 1.0) - 1.0;
    if pos < 0.0 || pos > n - 1.0 {
        return None;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let lo = pos.floor() as usize;
    let hi = (pos.ceil() as usize).min(s.len() - 1);
    Some(s[lo] + (s[hi] - s[lo]) * (pos - lo as f64))
}

fn nums_or(ev: &Evaluator, a: &[Expr], f: impl Fn(&[f64]) -> Option<f64>, e: ErrorKind) -> Ev {
    match numbers(ev, a) {
        Ok(v) => f(&v).map(Value::num).unwrap_or(Value::Err(e)).into(),
        Err(x) => err(x),
    }
}

fn data_k(ev: &Evaluator, a: &[Expr]) -> VResult<(Vec<f64>, f64)> {
    let v = array_numbers(&ev.array(&a[0]))?;
    let k = ev.num(&a[1])?;
    Ok((v, k))
}

pub fn register(r: &mut Registry) {
    r.raw("COUNT", 1, 255, |ev, a| {
        let mut c = 0;
        for it in flatten(ev, a) {
            match (&it.v, it.direct) {
                (Value::Num(_), _) => c += 1,
                (Value::Bool(_), true) => c += 1,
                (Value::Text(t), true) if crate::numfmt::parse_number(t).is_some() => c += 1,
                _ => {}
            }
        }
        Value::Num(c as f64).into()
    });
    r.raw("COUNTA", 1, 255, |ev, a| Value::Num(flatten(ev, a).iter().filter(|i| !i.v.is_empty()).count() as f64).into());
    r.raw("COUNTBLANK", 1, 1, |ev, a| {
        Value::Num(ev.array(&a[0]).data.iter().filter(|v| v.is_empty() || matches!(v, Value::Text(t) if t.is_empty())).count() as f64).into()
    });
    r.raw("COUNTIF", 2, 2, |ev, a| {
        let range = ev.array(&a[0]);
        let crit = Criteria::new(&ev.scalar(&a[1]));
        Value::Num(range.data.iter().filter(|v| crit.matches(v)).count() as f64).into()
    });
    r.raw("COUNTIFS", 2, 254, |ev, a| {
        let first = ev.array(&a[0]);
        match criteria_mask(ev, a, first.rows, first.cols) {
            Ok(m) => Value::Num(m.iter().filter(|x| **x).count() as f64).into(),
            Err(e) => err(e),
        }
    });
    r.raw("AVERAGE", 1, 255, |ev, a| nums_or(ev, a, |v| if v.is_empty() { None } else { Some(mean(v)) }, ErrorKind::Div0));
    r.raw("AVERAGEA", 1, 255, |ev, a| match numbers_a(ev, a) {
        Ok(v) if !v.is_empty() => Value::num(mean(&v)).into(),
        Ok(_) => err(ErrorKind::Div0),
        Err(e) => err(e),
    });
    r.raw("AVERAGEIF", 2, 3, |ev, a| {
        let range = ev.array(&a[0]);
        let crit = Criteria::new(&ev.scalar(&a[1]));
        let avg = if a.len() > 2 { ev.array(&a[2]) } else { range.clone() };
        let mut v = Vec::new();
        for (i, x) in range.data.iter().enumerate() {
            if crit.matches(x) {
                if let Some(Value::Num(n)) = avg.data.get(i) {
                    v.push(*n);
                }
            }
        }
        if v.is_empty() {
            err(ErrorKind::Div0)
        } else {
            Value::num(mean(&v)).into()
        }
    });
    r.raw("AVERAGEIFS", 3, 255, |ev, a| {
        let sr = ev.array(&a[0]);
        match criteria_mask(ev, &a[1..], sr.rows, sr.cols) {
            Ok(m) => {
                let v: Vec<f64> = sr
                    .data
                    .iter()
                    .zip(m)
                    .filter_map(|(x, k)| {
                        if k {
                            if let Value::Num(n) = x {
                                Some(*n)
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    })
                    .collect();
                if v.is_empty() {
                    err(ErrorKind::Div0)
                } else {
                    Value::num(mean(&v)).into()
                }
            }
            Err(e) => err(e),
        }
    });
    r.raw("MAX", 1, 255, |ev, a| {
        nums_or(ev, a, |v| Some(v.iter().cloned().fold(f64::NEG_INFINITY, f64::max)).map(|x| if x.is_finite() { x } else { 0.0 }), ErrorKind::Num)
    });
    r.raw("MIN", 1, 255, |ev, a| {
        nums_or(ev, a, |v| Some(v.iter().cloned().fold(f64::INFINITY, f64::min)).map(|x| if x.is_finite() { x } else { 0.0 }), ErrorKind::Num)
    });
    r.raw("MAXA", 1, 255, |ev, a| match numbers_a(ev, a) {
        Ok(v) => Value::num(if v.is_empty() { 0.0 } else { v.iter().cloned().fold(f64::NEG_INFINITY, f64::max) }).into(),
        Err(e) => err(e),
    });
    r.raw("MINA", 1, 255, |ev, a| match numbers_a(ev, a) {
        Ok(v) => Value::num(if v.is_empty() { 0.0 } else { v.iter().cloned().fold(f64::INFINITY, f64::min) }).into(),
        Err(e) => err(e),
    });
    r.raw("MAXIFS", 3, 255, |ev, a| ifs_agg(ev, a, true));
    r.raw("MINIFS", 3, 255, |ev, a| ifs_agg(ev, a, false));
    r.raw("MEDIAN", 1, 255, |ev, a| nums_or(ev, a, median, ErrorKind::Num));
    r.raw("MODE.SNGL", 1, 255, |ev, a| match numbers(ev, a) {
        Ok(v) => match modes(&v).first() {
            Some(m) => Value::Num(*m).into(),
            None => err(ErrorKind::NA),
        },
        Err(e) => err(e),
    });
    r.alias("MODE", "MODE.SNGL");
    r.raw("MODE.MULT", 1, 255, |ev, a| match numbers(ev, a) {
        Ok(v) => {
            let m = modes(&v);
            if m.is_empty() {
                err(ErrorKind::NA)
            } else {
                Value::from(Array::column(m.into_iter().map(Value::Num).collect())).into()
            }
        }
        Err(e) => err(e),
    });
    r.raw("LARGE", 2, 2, |ev, a| kth(ev, a, true));
    r.raw("SMALL", 2, 2, |ev, a| kth(ev, a, false));
    r.raw("RANK.EQ", 2, 3, |ev, a| rank(ev, a, false));
    r.alias("RANK", "RANK.EQ");
    r.raw("RANK.AVG", 2, 3, |ev, a| rank(ev, a, true));
    r.raw("STDEV.S", 1, 255, |ev, a| nums_or(ev, a, |v| variance(v, true).map(f64::sqrt), ErrorKind::Div0));
    r.alias("STDEV", "STDEV.S");
    r.raw("STDEV.P", 1, 255, |ev, a| nums_or(ev, a, |v| variance(v, false).map(f64::sqrt), ErrorKind::Div0));
    r.alias("STDEVP", "STDEV.P");
    r.raw("STDEVA", 1, 255, |ev, a| match numbers_a(ev, a) {
        Ok(v) => variance(&v, true).map(|x| Value::num(x.sqrt())).unwrap_or(Value::Err(ErrorKind::Div0)).into(),
        Err(e) => err(e),
    });
    r.raw("VAR.S", 1, 255, |ev, a| nums_or(ev, a, |v| variance(v, true), ErrorKind::Div0));
    r.alias("VAR", "VAR.S");
    r.raw("VAR.P", 1, 255, |ev, a| nums_or(ev, a, |v| variance(v, false), ErrorKind::Div0));
    r.alias("VARP", "VAR.P");
    r.raw("PERCENTILE.INC", 2, 2, |ev, a| match data_k(ev, a) {
        Ok((v, k)) => percentile_inc(&v, k).map(Value::num).unwrap_or(Value::Err(ErrorKind::Num)).into(),
        Err(e) => err(e),
    });
    r.alias("PERCENTILE", "PERCENTILE.INC");
    r.raw("PERCENTILE.EXC", 2, 2, |ev, a| match data_k(ev, a) {
        Ok((v, k)) => percentile_exc(&v, k).map(Value::num).unwrap_or(Value::Err(ErrorKind::Num)).into(),
        Err(e) => err(e),
    });
    r.raw("QUARTILE.INC", 2, 2, |ev, a| match data_k(ev, a) {
        Ok((v, q)) if (0.0..=4.0).contains(&q.trunc()) => percentile_inc(&v, q.trunc() / 4.0).map(Value::num).unwrap_or(Value::Err(ErrorKind::Num)).into(),
        Ok(_) => err(ErrorKind::Num),
        Err(e) => err(e),
    });
    r.alias("QUARTILE", "QUARTILE.INC");
    r.raw("QUARTILE.EXC", 2, 2, |ev, a| match data_k(ev, a) {
        Ok((v, q)) => percentile_exc(&v, q.trunc() / 4.0).map(Value::num).unwrap_or(Value::Err(ErrorKind::Num)).into(),
        Err(e) => err(e),
    });
    r.raw("PERCENTRANK.INC", 2, 3, |ev, a| {
        let Ok((mut v, x)) = data_k(ev, a) else { return err(ErrorKind::Value) };
        let sig = opt_num(ev, a, 2, 3.0).unwrap_or(3.0) as i32;
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        if v.is_empty() || x < v[0] || x > *v.last().unwrap() {
            return err(ErrorKind::NA);
        }
        let n = v.len();
        let mut rank = 0.0;
        for i in 0..n {
            if v[i] == x {
                rank = i as f64 / (n - 1).max(1) as f64;
                break;
            }
            if i + 1 < n && v[i] < x && x < v[i + 1] {
                rank = (i as f64 + (x - v[i]) / (v[i + 1] - v[i])) / (n - 1) as f64;
                break;
            }
        }
        let m = 10f64.powi(sig);
        Value::num((rank * m).floor() / m).into()
    });
    r.alias("PERCENTRANK", "PERCENTRANK.INC");
    r.raw("CORREL", 2, 2, |ev, a| pair(ev, a, |x, y| correl(x, y)));
    r.alias("PEARSON", "CORREL");
    r.raw("RSQ", 2, 2, |ev, a| pair(ev, a, |x, y| correl(y, x).map(|c| c * c)));
    r.raw("SLOPE", 2, 2, |ev, a| pair(ev, a, |y, x| linreg(x, y).map(|r| r.0)));
    r.raw("INTERCEPT", 2, 2, |ev, a| pair(ev, a, |y, x| linreg(x, y).map(|r| r.1)));
    r.raw("STEYX", 2, 2, |ev, a| {
        pair(ev, a, |y, x| {
            let (m, b) = linreg(x, y)?;
            let n = x.len() as f64;
            if n < 3.0 {
                return None;
            }
            let sse: f64 = x.iter().zip(y).map(|(xi, yi)| (yi - (m * xi + b)).powi(2)).sum();
            Some((sse / (n - 2.0)).sqrt())
        })
    });
    r.raw("COVARIANCE.P", 2, 2, |ev, a| pair(ev, a, |x, y| covar(x, y, false)));
    r.alias("COVAR", "COVARIANCE.P");
    r.raw("COVARIANCE.S", 2, 2, |ev, a| pair(ev, a, |x, y| covar(x, y, true)));
    r.raw("FORECAST.LINEAR", 3, 3, |ev, a| {
        let Ok(x0) = ev.num(&a[0]) else { return err(ErrorKind::Value) };
        match paired(&ev.array(&a[1]), &ev.array(&a[2])) {
            Ok((y, x)) => linreg(&x, &y).map(|(m, b)| Value::num(m * x0 + b)).unwrap_or(Value::Err(ErrorKind::Div0)).into(),
            Err(e) => err(e),
        }
    });
    r.alias("FORECAST", "FORECAST.LINEAR");
    r.raw("TREND", 1, 3, |ev, a| {
        let ys = ev.array(&a[0]);
        let xs = if a.len() > 1 && a[1] != Expr::Missing {
            ev.array(&a[1])
        } else {
            Array::new(ys.rows, ys.cols, (1..=ys.data.len()).map(|i| Value::Num(i as f64)).collect())
        };
        let new = if a.len() > 2 { ev.array(&a[2]) } else { xs.clone() };
        match paired(&ys, &xs) {
            Ok((y, x)) => match linreg(&x, &y) {
                Some((m, b)) => Value::from(Array::new(
                    new.rows,
                    new.cols,
                    new.data.iter().map(|v| v.to_num().map(|x| Value::num(m * x + b)).unwrap_or(Value::Err(ErrorKind::Value))).collect(),
                ))
                .into(),
                None => err(ErrorKind::Div0),
            },
            Err(e) => err(e),
        }
    });
    r.raw("LINEST", 1, 2, |ev, a| {
        let ys = ev.array(&a[0]);
        let xs = if a.len() > 1 { ev.array(&a[1]) } else { Array::new(ys.rows, ys.cols, (1..=ys.data.len()).map(|i| Value::Num(i as f64)).collect()) };
        match paired(&ys, &xs) {
            Ok((y, x)) => match linreg(&x, &y) {
                Some((m, b)) => Value::from(Array::row(vec![Value::num(m), Value::num(b)])).into(),
                None => err(ErrorKind::Div0),
            },
            Err(e) => err(e),
        }
    });
    r.raw("GEOMEAN", 1, 255, |ev, a| {
        nums_or(
            ev,
            a,
            |v| if v.is_empty() || v.iter().any(|x| *x <= 0.0) { None } else { Some((v.iter().map(|x| x.ln()).sum::<f64>() / v.len() as f64).exp()) },
            ErrorKind::Num,
        )
    });
    r.raw("HARMEAN", 1, 255, |ev, a| {
        nums_or(
            ev,
            a,
            |v| if v.is_empty() || v.iter().any(|x| *x <= 0.0) { None } else { Some(v.len() as f64 / v.iter().map(|x| 1.0 / x).sum::<f64>()) },
            ErrorKind::Num,
        )
    });
    r.raw("AVEDEV", 1, 255, |ev, a| {
        nums_or(
            ev,
            a,
            |v| {
                if v.is_empty() {
                    None
                } else {
                    let m = mean(v);
                    Some(v.iter().map(|x| (x - m).abs()).sum::<f64>() / v.len() as f64)
                }
            },
            ErrorKind::Num,
        )
    });
    r.raw("DEVSQ", 1, 255, |ev, a| {
        nums_or(
            ev,
            a,
            |v| {
                if v.is_empty() {
                    Some(0.0)
                } else {
                    let m = mean(v);
                    Some(v.iter().map(|x| (x - m).powi(2)).sum())
                }
            },
            ErrorKind::Num,
        )
    });
    r.raw("SKEW", 1, 255, |ev, a| {
        nums_or(
            ev,
            a,
            |v| {
                let n = v.len() as f64;
                let s = variance(v, true)?.sqrt();
                if n < 3.0 || s == 0.0 {
                    return None;
                }
                let m = mean(v);
                Some(n / ((n - 1.0) * (n - 2.0)) * v.iter().map(|x| ((x - m) / s).powi(3)).sum::<f64>())
            },
            ErrorKind::Div0,
        )
    });
    r.raw("KURT", 1, 255, |ev, a| {
        nums_or(
            ev,
            a,
            |v| {
                let n = v.len() as f64;
                let s = variance(v, true)?.sqrt();
                if n < 4.0 || s == 0.0 {
                    return None;
                }
                let m = mean(v);
                let sum4: f64 = v.iter().map(|x| ((x - m) / s).powi(4)).sum();
                Some(n * (n + 1.0) / ((n - 1.0) * (n - 2.0) * (n - 3.0)) * sum4 - 3.0 * (n - 1.0).powi(2) / ((n - 2.0) * (n - 3.0)))
            },
            ErrorKind::Div0,
        )
    });
    r.raw("TRIMMEAN", 2, 2, |ev, a| match data_k(ev, a) {
        Ok((mut v, p)) => {
            if !(0.0..1.0).contains(&p) || v.is_empty() {
                return err(ErrorKind::Num);
            }
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let cut = ((v.len() as f64 * p) / 2.0).floor() as usize;
            let s = &v[cut..v.len() - cut];
            Value::num(mean(s)).into()
        }
        Err(e) => err(e),
    });
    r.raw("FREQUENCY", 2, 2, |ev, a| {
        let (Ok(data), Ok(mut bins)) = (array_numbers(&ev.array(&a[0])), array_numbers(&ev.array(&a[1]))) else { return err(ErrorKind::Value) };
        let order: Vec<f64> = bins.clone();
        bins.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mut counts = vec![0.0; order.len() + 1];
        for x in data {
            let idx = order.iter().enumerate().filter(|(_, b)| x <= **b).min_by(|p, q| p.1.partial_cmp(q.1).unwrap()).map(|(i, _)| i).unwrap_or(order.len());
            counts[idx] += 1.0;
        }
        Value::from(Array::column(counts.into_iter().map(Value::Num).collect())).into()
    });
    r.scalar("STANDARDIZE", 3, 3, |a| {
        let s = n(a, 2)?;
        if s <= 0.0 {
            Err(ErrorKind::Num)
        } else {
            num((n(a, 0)? - n(a, 1)?) / s)
        }
    });
    // distributions
    r.scalar("NORM.DIST", 4, 4, |a| {
        let (x, m, s, c) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, a[3].to_bool()?);
        if s <= 0.0 {
            return Err(ErrorKind::Num);
        }
        let z = (x - m) / s;
        num(if c { norm_cdf(z) } else { norm_pdf(z) / s })
    });
    r.alias("NORMDIST", "NORM.DIST");
    r.scalar("NORM.S.DIST", 1, 2, |a| {
        let z = n(a, 0)?;
        num(if opt_b(a, 1, true)? { norm_cdf(z) } else { norm_pdf(z) })
    });
    r.scalar("NORMSDIST", 1, 1, |a| num(norm_cdf(n(a, 0)?)));
    r.scalar("NORM.INV", 3, 3, |a| {
        let (p, m, s) = (n(a, 0)?, n(a, 1)?, n(a, 2)?);
        if p <= 0.0 || p >= 1.0 || s <= 0.0 {
            return Err(ErrorKind::Num);
        }
        num(m + s * norm_inv(p))
    });
    r.alias("NORMINV", "NORM.INV");
    r.scalar("NORM.S.INV", 1, 1, |a| {
        let p = n(a, 0)?;
        if p <= 0.0 || p >= 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(norm_inv(p))
        }
    });
    r.alias("NORMSINV", "NORM.S.INV");
    r.scalar("PHI", 1, 1, |a| num(norm_pdf(n(a, 0)?)));
    r.scalar("GAUSS", 1, 1, |a| num(norm_cdf(n(a, 0)?) - 0.5));
    r.scalar("LOGNORM.DIST", 4, 4, |a| {
        let (x, m, s, c) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, a[3].to_bool()?);
        if x <= 0.0 || s <= 0.0 {
            return Err(ErrorKind::Num);
        }
        let z = (x.ln() - m) / s;
        num(if c { norm_cdf(z) } else { norm_pdf(z) / (x * s) })
    });
    r.scalar("LOGNORM.INV", 3, 3, |a| {
        let (p, m, s) = (n(a, 0)?, n(a, 1)?, n(a, 2)?);
        if p <= 0.0 || p >= 1.0 || s <= 0.0 {
            return Err(ErrorKind::Num);
        }
        num((m + s * norm_inv(p)).exp())
    });
    r.scalar("BINOM.DIST", 4, 4, |a| {
        let (k, nn, p, c) = (n(a, 0)?.trunc(), n(a, 1)?.trunc(), n(a, 2)?, a[3].to_bool()?);
        if k < 0.0 || k > nn || !(0.0..=1.0).contains(&p) {
            return Err(ErrorKind::Num);
        }
        let pmf = |i: f64| super::math::combin(nn, i) * p.powf(i) * (1.0 - p).powf(nn - i);
        num(if c { (0..=k as u64).map(|i| pmf(i as f64)).sum() } else { pmf(k) })
    });
    r.alias("BINOMDIST", "BINOM.DIST");
    r.scalar("POISSON.DIST", 3, 3, |a| {
        let (k, l, c) = (n(a, 0)?.trunc(), n(a, 1)?, a[2].to_bool()?);
        if k < 0.0 || l < 0.0 {
            return Err(ErrorKind::Num);
        }
        let pmf = |i: f64| (-l + i * l.ln() - ln_gamma(i + 1.0)).exp();
        num(if c { (0..=k as u64).map(|i| pmf(i as f64)).sum() } else { pmf(k) })
    });
    r.alias("POISSON", "POISSON.DIST");
    r.scalar("EXPON.DIST", 3, 3, |a| {
        let (x, l, c) = (n(a, 0)?, n(a, 1)?, a[2].to_bool()?);
        if x < 0.0 || l <= 0.0 {
            return Err(ErrorKind::Num);
        }
        num(if c { 1.0 - (-l * x).exp() } else { l * (-l * x).exp() })
    });
    r.alias("EXPONDIST", "EXPON.DIST");
    r.scalar("WEIBULL.DIST", 4, 4, |a| {
        let (x, k, l, c) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, a[3].to_bool()?);
        if x < 0.0 || k <= 0.0 || l <= 0.0 {
            return Err(ErrorKind::Num);
        }
        num(if c { 1.0 - (-(x / l).powf(k)).exp() } else { k / l * (x / l).powf(k - 1.0) * (-(x / l).powf(k)).exp() })
    });
    r.scalar("GAMMALN", 1, 1, |a| {
        let x = n(a, 0)?;
        if x <= 0.0 {
            Err(ErrorKind::Num)
        } else {
            num(ln_gamma(x))
        }
    });
    r.alias("GAMMALN.PRECISE", "GAMMALN");
    r.scalar("GAMMA", 1, 1, |a| {
        let x = n(a, 0)?;
        if x <= 0.0 && x.fract() == 0.0 {
            Err(ErrorKind::Num)
        } else {
            num(gamma(x))
        }
    });
    r.scalar("GAMMA.DIST", 4, 4, |a| {
        let (x, al, be, c) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, a[3].to_bool()?);
        if x < 0.0 || al <= 0.0 || be <= 0.0 {
            return Err(ErrorKind::Num);
        }
        num(if c { gamma_p(al, x / be) } else { ((al - 1.0) * x.ln() - x / be - ln_gamma(al) - al * be.ln()).exp() })
    });
    r.alias("GAMMADIST", "GAMMA.DIST");
    r.scalar("GAMMA.INV", 3, 3, |a| {
        let (p, al, be) = (n(a, 0)?, n(a, 1)?, n(a, 2)?);
        if !(0.0..1.0).contains(&p) || al <= 0.0 || be <= 0.0 {
            return Err(ErrorKind::Num);
        }
        num(invert(|x| gamma_p(al, x / be), p, 0.0, al * be * 100.0 + 100.0))
    });
    r.scalar("BETA.DIST", 4, 6, |a| {
        let (x, al, be, c) = (n(a, 0)?, n(a, 1)?, n(a, 2)?, a[3].to_bool()?);
        let (lo, hi) = (opt_n(a, 4, 0.0)?, opt_n(a, 5, 1.0)?);
        if al <= 0.0 || be <= 0.0 || x < lo || x > hi || lo >= hi {
            return Err(ErrorKind::Num);
        }
        let z = (x - lo) / (hi - lo);
        num(if c { beta_i(z, al, be) } else { (z.powf(al - 1.0) * (1.0 - z).powf(be - 1.0) / beta_fn(al, be)) / (hi - lo) })
    });
    r.scalar("BETA.INV", 3, 5, |a| {
        let (p, al, be) = (n(a, 0)?, n(a, 1)?, n(a, 2)?);
        let (lo, hi) = (opt_n(a, 3, 0.0)?, opt_n(a, 4, 1.0)?);
        if !(0.0..=1.0).contains(&p) || al <= 0.0 || be <= 0.0 {
            return Err(ErrorKind::Num);
        }
        num(lo + (hi - lo) * invert(|x| beta_i(x, al, be), p, 0.0, 1.0))
    });
    r.scalar("T.DIST", 3, 3, |a| {
        let (x, df, c) = (n(a, 0)?, n(a, 1)?.trunc(), a[2].to_bool()?);
        if df < 1.0 {
            return Err(ErrorKind::Num);
        }
        num(if c { t_cdf(x, df) } else { t_pdf(x, df) })
    });
    r.scalar("T.DIST.RT", 2, 2, |a| {
        let (x, df) = (n(a, 0)?, n(a, 1)?.trunc());
        if df < 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(1.0 - t_cdf(x, df))
        }
    });
    r.scalar("T.DIST.2T", 2, 2, |a| {
        let (x, df) = (n(a, 0)?, n(a, 1)?.trunc());
        if df < 1.0 || x < 0.0 {
            Err(ErrorKind::Num)
        } else {
            num(2.0 * (1.0 - t_cdf(x, df)))
        }
    });
    r.scalar("TDIST", 3, 3, |a| {
        let (x, df, tails) = (n(a, 0)?, n(a, 1)?.trunc(), n(a, 2)?);
        if df < 1.0 || x < 0.0 {
            Err(ErrorKind::Num)
        } else {
            num(tails * (1.0 - t_cdf(x, df)))
        }
    });
    r.scalar("T.INV", 2, 2, |a| {
        let (p, df) = (n(a, 0)?, n(a, 1)?.trunc());
        if p <= 0.0 || p >= 1.0 || df < 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(t_inv(p, df))
        }
    });
    r.scalar("T.INV.2T", 2, 2, |a| {
        let (p, df) = (n(a, 0)?, n(a, 1)?.trunc());
        if p <= 0.0 || p > 1.0 || df < 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(t_inv(1.0 - p / 2.0, df))
        }
    });
    r.alias("TINV", "T.INV.2T");
    r.scalar("CHISQ.DIST", 3, 3, |a| {
        let (x, k, c) = (n(a, 0)?, n(a, 1)?.trunc(), a[2].to_bool()?);
        if x < 0.0 || k < 1.0 {
            return Err(ErrorKind::Num);
        }
        num(if c { gamma_p(k / 2.0, x / 2.0) } else { ((k / 2.0 - 1.0) * x.ln() - x / 2.0 - (k / 2.0) * 2f64.ln() - ln_gamma(k / 2.0)).exp() })
    });
    r.scalar("CHISQ.DIST.RT", 2, 2, |a| {
        let (x, k) = (n(a, 0)?, n(a, 1)?.trunc());
        if x < 0.0 || k < 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(1.0 - gamma_p(k / 2.0, x / 2.0))
        }
    });
    r.alias("CHIDIST", "CHISQ.DIST.RT");
    r.scalar("CHISQ.INV", 2, 2, |a| {
        let (p, k) = (n(a, 0)?, n(a, 1)?.trunc());
        if !(0.0..1.0).contains(&p) || k < 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(invert(|x| gamma_p(k / 2.0, x / 2.0), p, 0.0, 1e4))
        }
    });
    r.scalar("CHISQ.INV.RT", 2, 2, |a| {
        let (p, k) = (n(a, 0)?, n(a, 1)?.trunc());
        if p <= 0.0 || p > 1.0 || k < 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(invert(|x| gamma_p(k / 2.0, x / 2.0), 1.0 - p, 0.0, 1e4))
        }
    });
    r.alias("CHIINV", "CHISQ.INV.RT");
    r.scalar("F.DIST", 4, 4, |a| {
        let (x, d1, d2, c) = (n(a, 0)?, n(a, 1)?.trunc(), n(a, 2)?.trunc(), a[3].to_bool()?);
        if x < 0.0 || d1 < 1.0 || d2 < 1.0 {
            return Err(ErrorKind::Num);
        }
        num(if c { f_cdf(x, d1, d2) } else { ((d1 * x).powf(d1) * d2.powf(d2) / (d1 * x + d2).powf(d1 + d2)).sqrt() / (x * beta_fn(d1 / 2.0, d2 / 2.0)) })
    });
    r.scalar("F.DIST.RT", 3, 3, |a| {
        let (x, d1, d2) = (n(a, 0)?, n(a, 1)?.trunc(), n(a, 2)?.trunc());
        if x < 0.0 || d1 < 1.0 || d2 < 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(1.0 - f_cdf(x, d1, d2))
        }
    });
    r.alias("FDIST", "F.DIST.RT");
    r.scalar("F.INV", 3, 3, |a| {
        let (p, d1, d2) = (n(a, 0)?, n(a, 1)?.trunc(), n(a, 2)?.trunc());
        if !(0.0..1.0).contains(&p) || d1 < 1.0 || d2 < 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(invert(|x| f_cdf(x, d1, d2), p, 0.0, 1e6))
        }
    });
    r.scalar("F.INV.RT", 3, 3, |a| {
        let (p, d1, d2) = (n(a, 0)?, n(a, 1)?.trunc(), n(a, 2)?.trunc());
        if p <= 0.0 || p > 1.0 || d1 < 1.0 || d2 < 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(invert(|x| f_cdf(x, d1, d2), 1.0 - p, 0.0, 1e6))
        }
    });
    r.alias("FINV", "F.INV.RT");
    r.scalar("CONFIDENCE.NORM", 3, 3, |a| {
        let (al, s, sz) = (n(a, 0)?, n(a, 1)?, n(a, 2)?.trunc());
        if al <= 0.0 || al >= 1.0 || s <= 0.0 || sz < 1.0 {
            return Err(ErrorKind::Num);
        }
        num(norm_inv(1.0 - al / 2.0) * s / sz.sqrt())
    });
    r.alias("CONFIDENCE", "CONFIDENCE.NORM");
    r.scalar("CONFIDENCE.T", 3, 3, |a| {
        let (al, s, sz) = (n(a, 0)?, n(a, 1)?, n(a, 2)?.trunc());
        if al <= 0.0 || al >= 1.0 || s <= 0.0 || sz < 2.0 {
            return Err(ErrorKind::Num);
        }
        num(t_inv(1.0 - al / 2.0, sz - 1.0) * s / sz.sqrt())
    });
    r.scalar("ERF", 1, 2, |a| {
        let lo = n(a, 0)?;
        match opt(a, 1) {
            Some(h) => num(erf(h.to_num()?) - erf(lo)),
            None => num(erf(lo)),
        }
    });
    r.alias("ERF.PRECISE", "ERF");
    r.scalar("ERFC", 1, 1, |a| num(1.0 - erf(n(a, 0)?)));
    r.alias("ERFC.PRECISE", "ERFC");
    r.scalar("FISHER", 1, 1, |a| {
        let x = n(a, 0)?;
        if x.abs() >= 1.0 {
            Err(ErrorKind::Num)
        } else {
            num(0.5 * ((1.0 + x) / (1.0 - x)).ln())
        }
    });
    r.scalar("FISHERINV", 1, 1, |a| num(n(a, 0)?.tanh()));
    r.scalar("HYPGEOM.DIST", 5, 5, |a| {
        let (k, nn, kk, pop, c) = (n(a, 0)?.trunc(), n(a, 1)?.trunc(), n(a, 2)?.trunc(), n(a, 3)?.trunc(), a[4].to_bool()?);
        let pmf = |i: f64| super::math::combin(kk, i) * super::math::combin(pop - kk, nn - i) / super::math::combin(pop, nn);
        num(if c { (0..=k as u64).map(|i| pmf(i as f64)).sum() } else { pmf(k) })
    });
    r.scalar("NEGBINOM.DIST", 4, 4, |a| {
        let (f, s, p, c) = (n(a, 0)?.trunc(), n(a, 1)?.trunc(), n(a, 2)?, a[3].to_bool()?);
        let pmf = |i: f64| super::math::combin(i + s - 1.0, s - 1.0) * p.powf(s) * (1.0 - p).powf(i);
        num(if c { (0..=f as u64).map(|i| pmf(i as f64)).sum() } else { pmf(f) })
    });
}

fn ifs_agg(ev: &Evaluator, a: &[Expr], max: bool) -> Ev {
    let sr = ev.array(&a[0]);
    match criteria_mask(ev, &a[1..], sr.rows, sr.cols) {
        Ok(m) => {
            let v: Vec<f64> = sr
                .data
                .iter()
                .zip(m)
                .filter_map(|(x, k)| {
                    if k {
                        if let Value::Num(n) = x {
                            Some(*n)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                })
                .collect();
            if v.is_empty() {
                return Value::Num(0.0).into();
            }
            Value::num(if max { v.iter().cloned().fold(f64::NEG_INFINITY, f64::max) } else { v.iter().cloned().fold(f64::INFINITY, f64::min) }).into()
        }
        Err(e) => err(e),
    }
}

fn modes(v: &[f64]) -> Vec<f64> {
    let mut counts: Vec<(f64, usize)> = Vec::new();
    for x in v {
        match counts.iter_mut().find(|(y, _)| y == x) {
            Some(c) => c.1 += 1,
            None => counts.push((*x, 1)),
        }
    }
    let best = counts.iter().map(|c| c.1).max().unwrap_or(0);
    if best < 2 {
        return vec![];
    }
    counts.into_iter().filter(|c| c.1 == best).map(|c| c.0).collect()
}

fn kth(ev: &Evaluator, a: &[Expr], large: bool) -> Ev {
    let mut v = match array_numbers(&ev.array(&a[0])) {
        Ok(v) => v,
        Err(e) => return err(e),
    };
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let ks = ev.value(&a[1]);
    crate::engine::eval::map1(ks, |k| {
        let Ok(k) = k.to_num() else { return Value::Err(ErrorKind::Value) };
        let k = k.ceil() as usize;
        if k == 0 || k > v.len() {
            return Value::Err(ErrorKind::Num);
        }
        Value::Num(if large { v[v.len() - k] } else { v[k - 1] })
    })
    .into()
}

fn rank(ev: &Evaluator, a: &[Expr], avg: bool) -> Ev {
    let Ok(x) = ev.num(&a[0]) else { return err(ErrorKind::Value) };
    let v = match array_numbers(&ev.array(&a[1])) {
        Ok(v) => v,
        Err(e) => return err(e),
    };
    let asc = opt_num(ev, a, 2, 0.0).unwrap_or(0.0) != 0.0;
    if !v.contains(&x) {
        return err(ErrorKind::NA);
    }
    let better = v.iter().filter(|y| if asc { **y < x } else { **y > x }).count() as f64;
    let ties = v.iter().filter(|y| **y == x).count() as f64;
    Value::Num(if avg { better + (ties + 1.0) / 2.0 } else { better + 1.0 }).into()
}

fn pair(ev: &Evaluator, a: &[Expr], f: impl Fn(&[f64], &[f64]) -> Option<f64>) -> Ev {
    match paired(&ev.array(&a[0]), &ev.array(&a[1])) {
        Ok((x, y)) => f(&x, &y).map(Value::num).unwrap_or(Value::Err(ErrorKind::Div0)).into(),
        Err(e) => err(e),
    }
}

fn correl(x: &[f64], y: &[f64]) -> Option<f64> {
    if x.len() < 2 {
        return None;
    }
    let (mx, my) = (mean(x), mean(y));
    let mut sxy = 0.0;
    let mut sxx = 0.0;
    let mut syy = 0.0;
    for (a, b) in x.iter().zip(y) {
        sxy += (a - mx) * (b - my);
        sxx += (a - mx).powi(2);
        syy += (b - my).powi(2);
    }
    if sxx == 0.0 || syy == 0.0 {
        return None;
    }
    Some(sxy / (sxx * syy).sqrt())
}

/// Least-squares line through (x, y): (slope, intercept).
pub fn linreg(x: &[f64], y: &[f64]) -> Option<(f64, f64)> {
    if x.is_empty() {
        return None;
    }
    let (mx, my) = (mean(x), mean(y));
    let sxx: f64 = x.iter().map(|a| (a - mx).powi(2)).sum();
    if sxx == 0.0 {
        return None;
    }
    let sxy: f64 = x.iter().zip(y).map(|(a, b)| (a - mx) * (b - my)).sum();
    let m = sxy / sxx;
    Some((m, my - m * mx))
}

fn covar(x: &[f64], y: &[f64], sample: bool) -> Option<f64> {
    let n = x.len() as f64;
    if x.is_empty() || (sample && n < 2.0) {
        return None;
    }
    let (mx, my) = (mean(x), mean(y));
    Some(x.iter().zip(y).map(|(a, b)| (a - mx) * (b - my)).sum::<f64>() / if sample { n - 1.0 } else { n })
}

// ---------------------------------------------------------------- numerics

pub fn norm_pdf(z: f64) -> f64 {
    (-z * z / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt()
}

pub fn norm_cdf(z: f64) -> f64 {
    0.5 * (1.0 + erf(z / std::f64::consts::SQRT_2))
}

/// erf with ~1e-15 accuracy (series for small x, continued fraction for large x).
pub fn erf(x: f64) -> f64 {
    if x < 0.0 {
        return -erf(-x);
    }
    if x < 2.5 {
        let mut sum = x;
        let mut term = x;
        let x2 = x * x;
        let mut k = 0.0;
        loop {
            k += 1.0;
            term *= x2 / k;
            let t = term / (2.0 * k + 1.0) * if (k as i64) % 2 == 1 { -1.0 } else { 1.0 };
            sum += t;
            if t.abs() < 1e-17 * sum.abs() {
                break;
            }
            if k > 200.0 {
                break;
            }
        }
        sum * 2.0 / std::f64::consts::PI.sqrt()
    } else {
        // erfc continued fraction
        let mut f = 0.0;
        for k in (1..60).rev() {
            f = (k as f64 / 2.0) / (x + f);
        }
        1.0 - (-x * x).exp() / std::f64::consts::PI.sqrt() / (x + f)
    }
}

/// Inverse standard normal CDF (Acklam's algorithm with one Newton refinement).
pub fn norm_inv(p: f64) -> f64 {
    let a = [-3.969683028665376e+01, 2.209460984245205e+02, -2.759285104469687e+02, 1.383_577_518_672_69e2, -3.066479806614716e+01, 2.506628277459239e+00];
    let b = [-5.447609879822406e+01, 1.615858368580409e+02, -1.556989798598866e+02, 6.680131188771972e+01, -1.328068155288572e+01];
    let c = [-7.784894002430293e-03, -3.223964580411365e-01, -2.400758277161838e+00, -2.549732539343734e+00, 4.374664141464968e+00, 2.938163982698783e+00];
    let d = [7.784695709041462e-03, 3.224671290700398e-01, 2.445134137142996e+00, 3.754408661907416e+00];
    let pl = 0.02425;
    let x = if p < pl {
        let q = (-2.0 * p.ln()).sqrt();
        (((((c[0] * q + c[1]) * q + c[2]) * q + c[3]) * q + c[4]) * q + c[5]) / ((((d[0] * q + d[1]) * q + d[2]) * q + d[3]) * q + 1.0)
    } else if p <= 1.0 - pl {
        let q = p - 0.5;
        let r = q * q;
        (((((a[0] * r + a[1]) * r + a[2]) * r + a[3]) * r + a[4]) * r + a[5]) * q / (((((b[0] * r + b[1]) * r + b[2]) * r + b[3]) * r + b[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((c[0] * q + c[1]) * q + c[2]) * q + c[3]) * q + c[4]) * q + c[5]) / ((((d[0] * q + d[1]) * q + d[2]) * q + d[3]) * q + 1.0)
    };
    let e = norm_cdf(x) - p;
    let u = e * (2.0 * std::f64::consts::PI).sqrt() * (x * x / 2.0).exp();
    x - u / (1.0 + x * u / 2.0)
}

pub fn ln_gamma(x: f64) -> f64 {
    // Lanczos approximation (g = 7, n = 9)
    let g = [
        0.999_999_999_999_809_9,
        676.5203681218851,
        -1259.1392167224028,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507343278686905,
        -0.13857109526572012,
        9.984_369_578_019_572e-6,
        1.5056327351493116e-7,
    ];
    if x < 0.5 {
        return (std::f64::consts::PI / (std::f64::consts::PI * x).sin()).abs().ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut a = g[0];
    let t = x + 7.5;
    for (i, gi) in g.iter().enumerate().skip(1) {
        a += gi / (x + i as f64);
    }
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
}

pub fn gamma(x: f64) -> f64 {
    if x < 0.5 {
        std::f64::consts::PI / ((std::f64::consts::PI * x).sin() * gamma(1.0 - x))
    } else {
        ln_gamma(x).exp()
    }
}

/// Regularised lower incomplete gamma P(a, x).
pub fn gamma_p(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x < a + 1.0 {
        let mut sum = 1.0 / a;
        let mut term = sum;
        let mut n = a;
        for _ in 0..1000 {
            n += 1.0;
            term *= x / n;
            sum += term;
            if term.abs() < sum.abs() * 1e-16 {
                break;
            }
        }
        sum * (-x + a * x.ln() - ln_gamma(a)).exp()
    } else {
        // continued fraction for Q
        let mut b = x + 1.0 - a;
        let mut c = 1.0 / 1e-300;
        let mut d = 1.0 / b;
        let mut h = d;
        for i in 1..1000 {
            let an = -(i as f64) * (i as f64 - a);
            b += 2.0;
            d = an * d + b;
            if d.abs() < 1e-300 {
                d = 1e-300;
            }
            c = b + an / c;
            if c.abs() < 1e-300 {
                c = 1e-300;
            }
            d = 1.0 / d;
            let del = d * c;
            h *= del;
            if (del - 1.0).abs() < 1e-16 {
                break;
            }
        }
        1.0 - (-x + a * x.ln() - ln_gamma(a)).exp() * h
    }
}

pub fn beta_fn(a: f64, b: f64) -> f64 {
    (ln_gamma(a) + ln_gamma(b) - ln_gamma(a + b)).exp()
}

/// Regularised incomplete beta I_x(a, b).
pub fn beta_i(x: f64, a: f64, b: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let bt = (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln()).exp();
    if x < (a + 1.0) / (a + b + 2.0) {
        bt * beta_cf(x, a, b) / a
    } else {
        1.0 - bt * beta_cf(1.0 - x, b, a) / b
    }
}

fn beta_cf(x: f64, a: f64, b: f64) -> f64 {
    let (qab, qap, qam) = (a + b, a + 1.0, a - 1.0);
    let mut c = 1.0;
    let mut d = 1.0 - qab * x / qap;
    if d.abs() < 1e-300 {
        d = 1e-300;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..1000 {
        let m = m as f64;
        let m2 = 2.0 * m;
        let aa = m * (b - m) * x / ((qam + m2) * (a + m2));
        d = 1.0 + aa * d;
        if d.abs() < 1e-300 {
            d = 1e-300;
        }
        c = 1.0 + aa / c;
        if c.abs() < 1e-300 {
            c = 1e-300;
        }
        d = 1.0 / d;
        h *= d * c;
        let aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2));
        d = 1.0 + aa * d;
        if d.abs() < 1e-300 {
            d = 1e-300;
        }
        c = 1.0 + aa / c;
        if c.abs() < 1e-300 {
            c = 1e-300;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-16 {
            break;
        }
    }
    h
}

pub fn t_cdf(t: f64, df: f64) -> f64 {
    let x = df / (df + t * t);
    let tail = 0.5 * beta_i(x, df / 2.0, 0.5);
    if t > 0.0 {
        1.0 - tail
    } else {
        tail
    }
}

fn t_pdf(t: f64, df: f64) -> f64 {
    (ln_gamma((df + 1.0) / 2.0) - ln_gamma(df / 2.0)).exp() / (df * std::f64::consts::PI).sqrt() * (1.0 + t * t / df).powf(-(df + 1.0) / 2.0)
}

fn t_inv(p: f64, df: f64) -> f64 {
    invert(|x| t_cdf(x, df), p, -1e4, 1e4)
}

fn f_cdf(x: f64, d1: f64, d2: f64) -> f64 {
    beta_i(d1 * x / (d1 * x + d2), d1 / 2.0, d2 / 2.0)
}

/// Inverts a monotonic increasing CDF by bisection.
fn invert(f: impl Fn(f64) -> f64, p: f64, mut lo: f64, mut hi: f64) -> f64 {
    for _ in 0..200 {
        let mid = (lo + hi) / 2.0;
        if f(mid) < p {
            lo = mid;
        } else {
            hi = mid;
        }
        if (hi - lo).abs() < 1e-13 * (1.0 + mid.abs()) {
            break;
        }
    }
    (lo + hi) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numerics() {
        assert!((norm_cdf(1.96) - 0.9750021).abs() < 1e-6);
        assert!((norm_inv(0.975) - 1.959964).abs() < 1e-5);
        assert!((t_cdf(2.0, 10.0) - 0.963306).abs() < 1e-5);
        assert!((gamma(5.0) - 24.0).abs() < 1e-9);
        assert!((gamma_p(2.0, 3.0) - 0.800852).abs() < 1e-5);
    }
}
