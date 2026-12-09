use super::helpers::*;
use super::Registry;
use crate::engine::value::{ErrorKind, VResult, Value};

fn to_base(a: &[Value], radix: u32, bits: u32) -> VResult<Value> {
    let x = n(a, 0)?.trunc() as i64;
    let lim = 1i64 << (bits - 1);
    if x < -lim || x >= lim {
        return Err(ErrorKind::Num);
    }
    let s = if x < 0 {
        // two's complement in 10 digits of the radix
        let modulus = (radix as i64).pow(10);
        super::math::to_radix((modulus + x) as u64, radix)
    } else {
        super::math::to_radix(x as u64, radix)
    };
    match opt(a, 1) {
        Some(p) if x >= 0 => {
            let w = p.to_num()? as usize;
            if w < s.len() {
                return Err(ErrorKind::Num);
            }
            Ok(Value::from(format!("{:0>w$}", s)))
        }
        _ => Ok(Value::from(s)),
    }
}

fn from_base(a: &[Value], radix: u32) -> VResult<f64> {
    let s = t(a, 0)?.trim().to_string();
    if s.len() > 10 {
        return Err(ErrorKind::Num);
    }
    let v = i64::from_str_radix(if s.is_empty() { "0" } else { &s }, radix).map_err(|_| ErrorKind::Num)?;
    let full = (radix as i64).pow(10);
    Ok(if s.len() == 10 && v >= full / 2 { (v - full) as f64 } else { v as f64 })
}

pub fn register(r: &mut Registry) {
    r.scalar("DEC2BIN", 1, 2, |a| to_base(a, 2, 10));
    r.scalar("DEC2OCT", 1, 2, |a| to_base(a, 8, 30));
    r.scalar("DEC2HEX", 1, 2, |a| to_base(a, 16, 40));
    r.scalar("BIN2DEC", 1, 1, |a| num(from_base(a, 2)?));
    r.scalar("OCT2DEC", 1, 1, |a| num(from_base(a, 8)?));
    r.scalar("HEX2DEC", 1, 1, |a| num(from_base(a, 16)?));
    r.scalar("BIN2HEX", 1, 2, |a| to_base(&[Value::Num(from_base(a, 2)?), a.get(1).cloned().unwrap_or_default()], 16, 40));
    r.scalar("HEX2BIN", 1, 2, |a| to_base(&[Value::Num(from_base(a, 16)?), a.get(1).cloned().unwrap_or_default()], 2, 10));
    r.scalar("BIN2OCT", 1, 2, |a| to_base(&[Value::Num(from_base(a, 2)?), a.get(1).cloned().unwrap_or_default()], 8, 30));
    r.scalar("OCT2BIN", 1, 2, |a| to_base(&[Value::Num(from_base(a, 8)?), a.get(1).cloned().unwrap_or_default()], 2, 10));
    r.scalar("HEX2OCT", 1, 2, |a| to_base(&[Value::Num(from_base(a, 16)?), a.get(1).cloned().unwrap_or_default()], 8, 30));
    r.scalar("OCT2HEX", 1, 2, |a| to_base(&[Value::Num(from_base(a, 8)?), a.get(1).cloned().unwrap_or_default()], 16, 40));
    r.scalar("BITAND", 2, 2, |a| num(((n(a, 0)? as u64) & (n(a, 1)? as u64)) as f64));
    r.scalar("BITOR", 2, 2, |a| num(((n(a, 0)? as u64) | (n(a, 1)? as u64)) as f64));
    r.scalar("BITXOR", 2, 2, |a| num(((n(a, 0)? as u64) ^ (n(a, 1)? as u64)) as f64));
    r.scalar("BITLSHIFT", 2, 2, |a| num(((n(a, 0)? as u64) << (n(a, 1)? as u32).min(48)) as f64));
    r.scalar("BITRSHIFT", 2, 2, |a| num(((n(a, 0)? as u64) >> (n(a, 1)? as u32).min(63)) as f64));
    r.scalar("DELTA", 1, 2, |a| num(if n(a, 0)? == opt_n(a, 1, 0.0)? { 1.0 } else { 0.0 }));
    r.scalar("GESTEP", 1, 2, |a| num(if n(a, 0)? >= opt_n(a, 1, 0.0)? { 1.0 } else { 0.0 }));
    r.scalar("CONVERT", 3, 3, |a| {
        let x = n(a, 0)?;
        let (from, to) = (t(a, 1)?, t(a, 2)?);
        convert(x, &from, &to).map(Value::num).ok_or(ErrorKind::NA)
    });
}

fn convert(x: f64, from: &str, to: &str) -> Option<f64> {
    // temperature
    let temp = |u: &str| matches!(u, "C" | "cel" | "F" | "fah" | "K" | "kel");
    if temp(from) && temp(to) {
        let c = match from {
            "C" | "cel" => x,
            "F" | "fah" => (x - 32.0) * 5.0 / 9.0,
            _ => x - 273.15,
        };
        return Some(match to {
            "C" | "cel" => c,
            "F" | "fah" => c * 9.0 / 5.0 + 32.0,
            _ => c + 273.15,
        });
    }
    // (unit, group, factor to the group's base unit)
    const U: &[(&str, u8, f64)] = &[
        ("m", 0, 1.0),
        ("km", 0, 1000.0),
        ("cm", 0, 0.01),
        ("mm", 0, 0.001),
        ("in", 0, 0.0254),
        ("ft", 0, 0.3048),
        ("yd", 0, 0.9144),
        ("mi", 0, 1609.344),
        ("Nmi", 0, 1852.0),
        ("g", 1, 1.0),
        ("kg", 1, 1000.0),
        ("mg", 1, 0.001),
        ("lbm", 1, 453.59237),
        ("ozm", 1, 28.349523125),
        ("ton", 1, 907184.74),
        ("l", 2, 1.0),
        ("L", 2, 1.0),
        ("ml", 2, 0.001),
        ("gal", 2, 3.785411784),
        ("qt", 2, 0.946352946),
        ("pt", 2, 0.473176473),
        ("cup", 2, 0.2365882365),
        ("tbs", 2, 0.01478676478125),
        ("tsp", 2, 0.00492892159375),
        ("oz", 2, 0.0295735295625),
        ("sec", 3, 1.0),
        ("s", 3, 1.0),
        ("mn", 3, 60.0),
        ("min", 3, 60.0),
        ("hr", 3, 3600.0),
        ("day", 3, 86400.0),
        ("d", 3, 86400.0),
        ("yr", 3, 31557600.0),
        ("J", 4, 1.0),
        ("kJ", 4, 1000.0),
        ("cal", 4, 4.1868),
        ("kcal", 4, 4186.8),
        ("Wh", 4, 3600.0),
        ("kWh", 4, 3_600_000.0),
        ("BTU", 4, 1055.05585262),
        ("Pa", 5, 1.0),
        ("atm", 5, 101325.0),
        ("mmHg", 5, 133.322),
        ("psi", 5, 6894.757),
        ("bar", 5, 100000.0),
        ("m/s", 6, 1.0),
        ("km/h", 6, 1.0 / 3.6),
        ("mph", 6, 0.44704),
        ("kn", 6, 0.514444),
        ("W", 7, 1.0),
        ("kW", 7, 1000.0),
        ("HP", 7, 745.69987158227),
        ("byte", 8, 8.0),
        ("bit", 8, 1.0),
        ("kbyte", 8, 8000.0),
        ("Mbyte", 8, 8e6),
        ("Gbyte", 8, 8e9),
    ];
    let f = U.iter().find(|u| u.0 == from)?;
    let t = U.iter().find(|u| u.0 == to)?;
    if f.1 != t.1 {
        return None;
    }
    Some(x * f.2 / t.2)
}
