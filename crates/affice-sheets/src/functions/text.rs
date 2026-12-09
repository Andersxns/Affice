use super::helpers::*;
use super::Registry;
use crate::engine::value::{Array, ErrorKind, VResult, Value};

fn s(v: String) -> VResult<Value> {
    Ok(Value::from(v))
}

fn chars(x: &str) -> Vec<char> {
    x.chars().collect()
}

pub fn register(r: &mut Registry) {
    r.raw("CONCAT", 1, 255, |ev, a| {
        let mut out = String::new();
        for it in flatten(ev, a) {
            match it.v.to_text() {
                Ok(t) => out.push_str(&t),
                Err(e) => return err(e),
            }
        }
        Value::from(out).into()
    });
    r.scalar("CONCATENATE", 1, 255, |a| {
        let mut out = String::new();
        for v in a {
            out.push_str(&v.to_text()?);
        }
        s(out)
    });
    r.raw("TEXTJOIN", 3, 255, |ev, a| {
        let Ok(delim) = ev.text(&a[0]) else { return err(ErrorKind::Value) };
        let Ok(skip) = ev.boolean(&a[1]) else { return err(ErrorKind::Value) };
        let mut parts = Vec::new();
        for it in flatten(ev, &a[2..]) {
            match it.v.to_text() {
                Ok(t) => {
                    if !(skip && t.is_empty()) {
                        parts.push(t)
                    }
                }
                Err(e) => return err(e),
            }
        }
        Value::from(parts.join(&delim)).into()
    });
    r.scalar("LEFT", 1, 2, |a| {
        let n = opt_n(a, 1, 1.0)?;
        if n < 0.0 {
            return Err(ErrorKind::Value);
        }
        s(t(a, 0)?.chars().take(n as usize).collect())
    });
    r.scalar("RIGHT", 1, 2, |a| {
        let n = opt_n(a, 1, 1.0)?;
        if n < 0.0 {
            return Err(ErrorKind::Value);
        }
        let c = chars(&t(a, 0)?);
        let k = (n as usize).min(c.len());
        s(c[c.len() - k..].iter().collect())
    });
    r.scalar("MID", 3, 3, |a| {
        let (st, len) = (n(a, 1)?, n(a, 2)?);
        if st < 1.0 || len < 0.0 {
            return Err(ErrorKind::Value);
        }
        s(t(a, 0)?.chars().skip(st as usize - 1).take(len as usize).collect())
    });
    r.scalar("LEN", 1, 1, |a| num(t(a, 0)?.chars().count() as f64));
    r.alias("LENB", "LEN");
    r.scalar("LOWER", 1, 1, |a| s(t(a, 0)?.to_lowercase()));
    r.scalar("UPPER", 1, 1, |a| s(t(a, 0)?.to_uppercase()));
    r.scalar("PROPER", 1, 1, |a| {
        let mut out = String::new();
        let mut prev_letter = false;
        for c in t(a, 0)?.chars() {
            if c.is_alphabetic() {
                if prev_letter {
                    out.extend(c.to_lowercase())
                } else {
                    out.extend(c.to_uppercase())
                }
                prev_letter = true;
            } else {
                out.push(c);
                prev_letter = false;
            }
        }
        s(out)
    });
    r.scalar("TRIM", 1, 1, |a| s(t(a, 0)?.split(' ').filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")));
    r.scalar("CLEAN", 1, 1, |a| s(t(a, 0)?.chars().filter(|c| *c as u32 >= 32).collect()));
    r.scalar("SUBSTITUTE", 3, 4, |a| {
        let (text, old, new) = (t(a, 0)?, t(a, 1)?, t(a, 2)?);
        if old.is_empty() {
            return s(text);
        }
        match opt(a, 3) {
            None => s(text.replace(&old, &new)),
            Some(k) => {
                let k = k.to_num()? as usize;
                if k == 0 {
                    return Err(ErrorKind::Value);
                }
                match text.match_indices(&old).nth(k - 1) {
                    Some((i, _)) => s(format!("{}{}{}", &text[..i], new, &text[i + old.len()..])),
                    None => s(text),
                }
            }
        }
    });
    r.scalar("REPLACE", 4, 4, |a| {
        let c = chars(&t(a, 0)?);
        let (st, len) = (n(a, 1)?, n(a, 2)?);
        if st < 1.0 || len < 0.0 {
            return Err(ErrorKind::Value);
        }
        let st = (st as usize - 1).min(c.len());
        let end = (st + len as usize).min(c.len());
        s(format!("{}{}{}", c[..st].iter().collect::<String>(), t(a, 3)?, c[end..].iter().collect::<String>()))
    });
    r.scalar("REPT", 2, 2, |a| {
        let k = n(a, 1)?;
        if k < 0.0 {
            return Err(ErrorKind::Value);
        }
        let txt = t(a, 0)?;
        if txt.len() * k as usize > 32767 {
            return Err(ErrorKind::Value);
        }
        s(txt.repeat(k as usize))
    });
    r.scalar("FIND", 2, 3, |a| find(a, false));
    r.alias("FINDB", "FIND");
    r.scalar("SEARCH", 2, 3, |a| find(a, true));
    r.alias("SEARCHB", "SEARCH");
    r.scalar("EXACT", 2, 2, |a| Ok(Value::Bool(t(a, 0)? == t(a, 1)?)));
    r.scalar("CHAR", 1, 1, |a| {
        let c = n(a, 0)? as u32;
        if !(1..=255).contains(&c) {
            return Err(ErrorKind::Value);
        }
        // Windows-1252 for 128-159
        const CP: [u32; 32] = [
            0x20AC, 0x81, 0x201A, 0x192, 0x201E, 0x2026, 0x2020, 0x2021, 0x2C6, 0x2030, 0x160, 0x2039, 0x152, 0x8D, 0x17D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C,
            0x201D, 0x2022, 0x2013, 0x2014, 0x2DC, 0x2122, 0x161, 0x203A, 0x153, 0x9D, 0x17E, 0x178,
        ];
        let u = if (128..160).contains(&c) { CP[(c - 128) as usize] } else { c };
        s(char::from_u32(u).unwrap_or('?').to_string())
    });
    r.scalar("UNICHAR", 1, 1, |a| {
        char::from_u32(n(a, 0)? as u32).filter(|_| n(a, 0).unwrap_or(0.0) >= 1.0).map(|c| Value::from(c.to_string())).ok_or(ErrorKind::Value)
    });
    r.scalar("CODE", 1, 1, |a| t(a, 0)?.chars().next().map(|c| Value::Num(c as u32 as f64)).ok_or(ErrorKind::Value));
    r.alias("UNICODE", "CODE");
    r.scalar("TEXT", 2, 2, |a| {
        let v = match &a[0] {
            Value::Text(tx) => crate::numfmt::parse_number(tx).map(Value::Num).unwrap_or(a[0].clone()),
            v => v.clone(),
        };
        s(crate::numfmt::format(&v, &t(a, 1)?).text)
    });
    r.scalar("VALUE", 1, 1, |a| match &a[0] {
        Value::Num(n) => num(*n),
        Value::Empty => num(0.0),
        Value::Text(tx) => crate::numfmt::parse_number(tx).map(Value::Num).ok_or(ErrorKind::Value),
        Value::Err(e) => Err(*e),
        _ => Err(ErrorKind::Value),
    });
    r.scalar("NUMBERVALUE", 1, 3, |a| {
        let mut tx = t(a, 0)?;
        let dec = opt(a, 1).map(|v| v.to_text()).transpose()?.unwrap_or_else(|| ".".into());
        let grp = opt(a, 2).map(|v| v.to_text()).transpose()?.unwrap_or_else(|| ",".into());
        tx = tx.replace(' ', "");
        if !grp.is_empty() {
            tx = tx.replace(&grp, "");
        }
        if !dec.is_empty() && dec != "." {
            tx = tx.replace(&dec, ".");
        }
        if tx.is_empty() {
            return num(0.0);
        }
        crate::numfmt::parse_number(&tx).map(Value::Num).ok_or(ErrorKind::Value)
    });
    r.scalar("FIXED", 1, 3, |a| {
        let x = n(a, 0)?;
        let d = opt_n(a, 1, 2.0)? as i32;
        let no_commas = opt_b(a, 2, false)?;
        let x = super::math::round(x, d);
        let code = format!("{}{}", if no_commas { "0" } else { "#,##0" }, if d > 0 { format!(".{}", "0".repeat(d as usize)) } else { String::new() });
        s(crate::numfmt::format(&Value::Num(x), &code).text)
    });
    r.scalar("DOLLAR", 1, 2, |a| {
        let x = n(a, 0)?;
        let d = opt_n(a, 1, 2.0)? as i32;
        let dec = if d > 0 { format!(".{}", "0".repeat(d as usize)) } else { String::new() };
        let code = format!("$#,##0{dec};($#,##0{dec})");
        s(crate::numfmt::format(&Value::Num(super::math::round(x, d)), &code).text)
    });
    r.scalar("T", 1, 1, |a| {
        Ok(match &a[0] {
            Value::Text(x) => Value::Text(x.clone()),
            Value::Err(e) => Value::Err(*e),
            _ => Value::from(""),
        })
    });
    r.scalar("TEXTBEFORE", 2, 6, |a| before_after(a, true));
    r.scalar("TEXTAFTER", 2, 6, |a| before_after(a, false));
    r.scalar("TEXTSPLIT", 2, 6, |a| {
        let text = t(a, 0)?;
        let cd = opt(a, 1).map(|v| v.to_text()).transpose()?;
        let rd = opt(a, 2).map(|v| v.to_text()).transpose()?;
        let ignore_empty = opt_b(a, 3, false)?;
        let pad = opt(a, 5).cloned().unwrap_or(Value::Err(ErrorKind::NA));
        let rows: Vec<String> = match &rd {
            Some(d) if !d.is_empty() => text.split(d.as_str()).map(String::from).collect(),
            _ => vec![text.clone()],
        };
        let mut grid: Vec<Vec<String>> = rows
            .into_iter()
            .map(|r| match &cd {
                Some(d) if !d.is_empty() => r.split(d.as_str()).map(String::from).filter(|x| !(ignore_empty && x.is_empty())).collect(),
                _ => vec![r],
            })
            .filter(|r: &Vec<String>| !(ignore_empty && r.is_empty()))
            .collect();
        if grid.is_empty() {
            grid.push(vec![String::new()]);
        }
        let cols = grid.iter().map(|r| r.len()).max().unwrap_or(1);
        let mut data = Vec::new();
        for r in &grid {
            for c in 0..cols {
                data.push(r.get(c).map(|x| Value::from(x.as_str())).unwrap_or(pad.clone()));
            }
        }
        Ok(Value::from(Array::new(grid.len(), cols, data)))
    });
    r.scalar("VALUETOTEXT", 1, 2, |a| {
        let strict = opt_n(a, 1, 0.0)? == 1.0;
        Ok(Value::from(match &a[0] {
            Value::Text(x) if strict => format!("\"{x}\""),
            v => v.display(),
        }))
    });
    r.scalar("ENCODEURL", 1, 1, |a| {
        let mut out = String::new();
        for b in t(a, 0)?.bytes() {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        s(out)
    });
}

fn find(a: &[Value], insensitive: bool) -> VResult<Value> {
    let needle = t(a, 0)?;
    let hay = t(a, 1)?;
    let start = opt_n(a, 2, 1.0)?;
    let hc = chars(&hay);
    if start < 1.0 || start as usize > hc.len() + 1 {
        return Err(ErrorKind::Value);
    }
    let st = start as usize - 1;
    if insensitive {
        let nl = needle.to_lowercase();
        for i in st..=hc.len() {
            let rest: String = hc[i..].iter().collect::<String>().to_lowercase();
            if (nl.contains('*') || nl.contains('?')) && !nl.starts_with('~') {
                // wildcard: try every end position
                for j in i..=hc.len() {
                    let sub: String = hc[i..j].iter().collect();
                    if wildcard_match(&nl, &sub) {
                        return num(i as f64 + 1.0);
                    }
                }
            } else if rest.starts_with(&nl) {
                return num(i as f64 + 1.0);
            }
        }
        Err(ErrorKind::Value)
    } else {
        let sub: String = hc[st..].iter().collect();
        match sub.find(&needle) {
            Some(b) => num((st + sub[..b].chars().count()) as f64 + 1.0),
            None => Err(ErrorKind::Value),
        }
    }
}

fn before_after(a: &[Value], before: bool) -> VResult<Value> {
    let text = t(a, 0)?;
    let delim = t(a, 1)?;
    let inst = opt_n(a, 2, 1.0)? as i64;
    let ci = opt_n(a, 3, 0.0)? == 1.0;
    if inst == 0 {
        return Err(ErrorKind::Value);
    }
    let (h, d) = if ci { (text.to_lowercase(), delim.to_lowercase()) } else { (text.clone(), delim.clone()) };
    let idx: Vec<usize> = if d.is_empty() { vec![0] } else { h.match_indices(&d).map(|(i, _)| i).collect() };
    let pos = if inst > 0 { idx.get(inst as usize - 1) } else { idx.len().checked_sub((-inst) as usize).and_then(|i| idx.get(i)) };
    match pos {
        Some(&p) => Ok(Value::from(if before { text[..p].to_string() } else { text[p + delim.len()..].to_string() })),
        None => Ok(opt(a, 5).cloned().unwrap_or(Value::Err(ErrorKind::NA))),
    }
}
