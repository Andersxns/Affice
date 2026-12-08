use super::helpers::*;
use super::Registry;
use crate::dates::{self, days_in_month, serial, weekday, ymd};
use crate::engine::eval::Evaluator;
use crate::engine::parser::Expr;
use crate::engine::value::{ErrorKind, VResult, Value};

fn date_arg(v: &Value) -> VResult<f64> {
    let d = v.to_num()?;
    if d < 0.0 {
        return Err(ErrorKind::Num);
    }
    Ok(d)
}

fn edate(d: f64, months: i64) -> Option<f64> {
    let (y, m, day) = ymd(d);
    let total = y * 12 + m as i64 - 1 + months;
    let (ny, nm) = (total.div_euclid(12), (total.rem_euclid(12) + 1) as u32);
    let nd = day.min(days_in_month(ny, nm));
    serial(ny, nm as i64, nd as i64)
}

fn holidays(ev: &Evaluator, a: &[Expr], i: usize) -> Vec<f64> {
    match a.get(i) {
        Some(e) if *e != Expr::Missing => ev.array(e).data.iter().filter_map(|v| v.to_num().ok()).map(f64::floor).collect(),
        _ => vec![],
    }
}

/// Weekend mask from NETWORKDAYS.INTL / WORKDAY.INTL codes; index 0 = Monday.
fn weekend_mask(ev: &Evaluator, a: &[Expr], i: usize) -> Result<[bool; 7], ErrorKind> {
    let v = match a.get(i) {
        Some(e) if *e != Expr::Missing => ev.scalar(e),
        _ => return Ok([false, false, false, false, false, true, true]),
    };
    if let Value::Text(t) = &v {
        if t.len() != 7 || !t.chars().all(|c| c == '0' || c == '1') {
            return Err(ErrorKind::Value);
        }
        let mut m = [false; 7];
        for (k, c) in t.chars().enumerate() {
            m[k] = c == '1';
        }
        return Ok(m);
    }
    let code = v.to_num()? as i32;
    let mut m = [false; 7];
    match code {
        1..=7 => {
            // 1 = Sat+Sun, 2 = Sun+Mon, ... 7 = Fri+Sat
            let first = (code as usize + 4) % 7;
            m[first] = true;
            m[(first + 1) % 7] = true;
        }
        11..=17 => m[(code as usize - 11 + 6) % 7] = true,
        _ => return Err(ErrorKind::Num),
    }
    Ok(m)
}

fn is_workday(d: f64, mask: &[bool; 7], hol: &[f64]) -> bool {
    let wd = (weekday(d) + 6) % 7; // Monday = 0
    !mask[wd as usize] && !hol.contains(&d.floor())
}

pub fn register(r: &mut Registry) {
    r.scalar("DATE", 3, 3, |a| serial(n(a, 0)?.trunc() as i64, n(a, 1)?.trunc() as i64, n(a, 2)?.trunc() as i64).map(Value::Num).ok_or(ErrorKind::Num));
    r.scalar("TIME", 3, 3, |a| {
        let s = n(a, 0)?.trunc() * 3600.0 + n(a, 1)?.trunc() * 60.0 + n(a, 2)?.trunc();
        if s < 0.0 {
            return Err(ErrorKind::Num);
        }
        num((s / 86400.0).fract())
    });
    r.raw("TODAY", 0, 0, |ev, _| Value::Num(ev.now.floor()).into());
    r.raw("NOW", 0, 0, |ev, _| Value::Num(ev.now).into());
    r.scalar("YEAR", 1, 1, |a| num(ymd(date_arg(&a[0])?).0 as f64));
    r.scalar("MONTH", 1, 1, |a| num(ymd(date_arg(&a[0])?).1 as f64));
    r.scalar("DAY", 1, 1, |a| num(ymd(date_arg(&a[0])?).2 as f64));
    r.scalar("HOUR", 1, 1, |a| num(dates::hms(date_arg(&a[0])?).0 as f64));
    r.scalar("MINUTE", 1, 1, |a| num(dates::hms(date_arg(&a[0])?).1 as f64));
    r.scalar("SECOND", 1, 1, |a| num(dates::hms(date_arg(&a[0])?).2 as f64));
    r.scalar("WEEKDAY", 1, 2, |a| {
        let d = date_arg(&a[0])?;
        let t = opt_n(a, 1, 1.0)? as i32;
        let w = weekday(d) as i32; // 0 = Sunday
        num(match t {
            1 | 17 => w + 1,
            2 | 11 => (w + 6) % 7 + 1,
            3 => (w + 6) % 7,
            12..=16 => (w - (t - 10) + 7) % 7 + 1,
            _ => return Err(ErrorKind::Num),
        } as f64)
    });
    r.scalar("WEEKNUM", 1, 2, |a| {
        let d = date_arg(&a[0])?.floor();
        let t = opt_n(a, 1, 1.0)? as i32;
        if t == 21 {
            return num(iso_week(d) as f64);
        }
        let start = match t {
            1 | 17 => 0,
            2 | 11 => 1,
            12..=16 => t - 10,
            _ => return Err(ErrorKind::Num),
        };
        let (y, _, _) = ymd(d);
        let jan1 = serial(y, 1, 1).unwrap();
        let off = (weekday(jan1) as i32 - start + 7) % 7;
        num(((d - jan1) as i32 + off) as f64 / 7.0 + 1.0).map(|v| Value::Num(v.to_num().unwrap().floor()))
    });
    r.scalar("ISOWEEKNUM", 1, 1, |a| num(iso_week(date_arg(&a[0])?.floor()) as f64));
    r.scalar("EDATE", 2, 2, |a| edate(date_arg(&a[0])?, n(a, 1)?.trunc() as i64).map(Value::Num).ok_or(ErrorKind::Num));
    r.scalar("EOMONTH", 2, 2, |a| {
        let (y, m, _) = ymd(date_arg(&a[0])?);
        let total = y * 12 + m as i64 - 1 + n(a, 1)?.trunc() as i64;
        let (ny, nm) = (total.div_euclid(12), total.rem_euclid(12) + 1);
        serial(ny, nm, days_in_month(ny, nm as u32) as i64).map(Value::Num).ok_or(ErrorKind::Num)
    });
    r.scalar("DAYS", 2, 2, |a| num((date_arg(&a[0])?.floor() - date_arg(&a[1])?.floor()).trunc()));
    r.scalar("DAYS360", 2, 3, |a| {
        let (y1, m1, mut d1) = ymd(date_arg(&a[0])?);
        let (y2, m2, mut d2) = ymd(date_arg(&a[1])?);
        let euro = opt_b(a, 2, false)?;
        if euro {
            d1 = d1.min(30);
            d2 = d2.min(30);
        } else {
            let last_feb = |y: i64, m: u32, d: u32| m == 2 && d == days_in_month(y, 2);
            if last_feb(y1, m1, d1) {
                d1 = 30;
            }
            if d1 == 31 {
                d1 = 30;
            }
            if d2 == 31 && d1 >= 30 {
                d2 = 30;
            }
        }
        num(((y2 - y1) * 360 + (m2 as i64 - m1 as i64) * 30 + (d2 as i64 - d1 as i64)) as f64)
    });
    r.scalar("DATEDIF", 3, 3, |a| {
        let (s, e) = (date_arg(&a[0])?.floor(), date_arg(&a[1])?.floor());
        if s > e {
            return Err(ErrorKind::Num);
        }
        let (y1, m1, d1) = ymd(s);
        let (y2, m2, d2) = ymd(e);
        let months = (y2 - y1) * 12 + m2 as i64 - m1 as i64 - if d2 < d1 { 1 } else { 0 };
        num(match t(a, 2)?.to_ascii_uppercase().as_str() {
            "Y" => (months / 12) as f64,
            "M" => months as f64,
            "D" => e - s,
            "MD" => {
                let mut d = d2 as i64 - d1 as i64;
                if d < 0 {
                    let (py, pm) = if m2 == 1 { (y2 - 1, 12) } else { (y2, m2 - 1) };
                    d += days_in_month(py, pm) as i64;
                }
                d as f64
            }
            "YM" => (months % 12) as f64,
            "YD" => {
                let mut start = serial(y2, m1 as i64, d1 as i64).unwrap_or(s);
                if start > e {
                    start = serial(y2 - 1, m1 as i64, d1 as i64).unwrap_or(s);
                }
                e - start
            }
            _ => return Err(ErrorKind::Num),
        })
    });
    r.scalar("DATEVALUE", 1, 1, |a| match crate::numfmt::parse_input(&t(a, 0)?) {
        Some((v, Some(f))) if crate::numfmt::is_date_format(f) => num(v.floor()),
        _ => Err(ErrorKind::Value),
    });
    r.scalar("TIMEVALUE", 1, 1, |a| match crate::numfmt::parse_input(&t(a, 0)?) {
        Some((v, Some(f))) if crate::numfmt::is_date_format(f) => num(v.fract()),
        _ => Err(ErrorKind::Value),
    });
    r.scalar("YEARFRAC", 2, 3, |a| {
        let (mut s, mut e) = (date_arg(&a[0])?.floor(), date_arg(&a[1])?.floor());
        if s > e {
            std::mem::swap(&mut s, &mut e);
        }
        let basis = opt_n(a, 2, 0.0)? as i32;
        let (y1, m1, d1) = ymd(s);
        let (y2, m2, d2) = ymd(e);
        num(match basis {
            0 => {
                let (mut d1, mut d2) = (d1 as i64, d2 as i64);
                if d1 == 31 {
                    d1 = 30;
                }
                if d2 == 31 && d1 >= 30 {
                    d2 = 30;
                }
                ((y2 - y1) * 360 + (m2 as i64 - m1 as i64) * 30 + (d2 - d1)) as f64 / 360.0
            }
            1 => {
                let years = (y2 - y1 + 1) as f64;
                let days: f64 = (y1..=y2).map(|y| if dates::is_leap(y) { 366.0 } else { 365.0 }).sum();
                let avg = if y1 == y2 { days } else { days / years };
                (e - s) / avg
            }
            2 => (e - s) / 360.0,
            3 => (e - s) / 365.0,
            4 => {
                let (d1, d2) = ((d1 as i64).min(30), (d2 as i64).min(30));
                ((y2 - y1) * 360 + (m2 as i64 - m1 as i64) * 30 + (d2 - d1)) as f64 / 360.0
            }
            _ => return Err(ErrorKind::Num),
        })
    });
    r.raw("NETWORKDAYS", 2, 3, |ev, a| networkdays(ev, a, None));
    r.raw("NETWORKDAYS.INTL", 2, 4, |ev, a| networkdays(ev, a, Some(2)));
    r.raw("WORKDAY", 2, 3, |ev, a| workday(ev, a, None));
    r.raw("WORKDAY.INTL", 2, 4, |ev, a| workday(ev, a, Some(2)));
}

fn iso_week(d: f64) -> u32 {
    let wd = (weekday(d) + 6) % 7; // Monday = 0
    let thursday = d - wd as f64 + 3.0;
    let (y, _, _) = ymd(thursday);
    let jan1 = serial(y, 1, 1).unwrap();
    ((thursday - jan1) / 7.0).floor() as u32 + 1
}

fn networkdays(ev: &Evaluator, a: &[Expr], mask_arg: Option<usize>) -> crate::engine::eval::Ev {
    let (Ok(s), Ok(e)) = (ev.num(&a[0]), ev.num(&a[1])) else { return err(ErrorKind::Value) };
    let mask = match mask_arg {
        Some(i) => match weekend_mask(ev, a, i) {
            Ok(m) => m,
            Err(x) => return err(x),
        },
        None => [false, false, false, false, false, true, true],
    };
    let hol = holidays(ev, a, if mask_arg.is_some() { 3 } else { 2 });
    let (lo, hi, sign) = if s <= e { (s.floor(), e.floor(), 1.0) } else { (e.floor(), s.floor(), -1.0) };
    let mut count = 0.0;
    let mut d = lo;
    while d <= hi {
        if is_workday(d, &mask, &hol) {
            count += 1.0;
        }
        d += 1.0;
    }
    Value::Num(count * sign).into()
}

fn workday(ev: &Evaluator, a: &[Expr], mask_arg: Option<usize>) -> crate::engine::eval::Ev {
    let (Ok(s), Ok(n)) = (ev.num(&a[0]), ev.num(&a[1])) else { return err(ErrorKind::Value) };
    let mask = match mask_arg {
        Some(i) => match weekend_mask(ev, a, i) {
            Ok(m) => m,
            Err(x) => return err(x),
        },
        None => [false, false, false, false, false, true, true],
    };
    if mask.iter().all(|x| *x) {
        return err(ErrorKind::Value);
    }
    let hol = holidays(ev, a, if mask_arg.is_some() { 3 } else { 2 });
    let step = if n >= 0.0 { 1.0 } else { -1.0 };
    let mut left = n.trunc().abs() as i64;
    let mut d = s.floor();
    while left > 0 {
        d += step;
        if is_workday(d, &mask, &hol) {
            left -= 1;
        }
    }
    Value::Num(d).into()
}
