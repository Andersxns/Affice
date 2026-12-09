//! Excel number format codes: formatting values for display and recognising typed input.

use crate::dates;
use crate::engine::value::{format_general, Value};
use affice_core::Color;

/// The result of formatting: text plus an optional colour from a `[Red]`-style section.
#[derive(Clone, Debug, PartialEq)]
pub struct Formatted {
    pub text: String,
    pub color: Option<Color>,
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Lit(String),
    /// `0`, `#` or `?`
    Digit(char),
    Dot,
    Comma,
    Percent,
    Exp(bool), // E+ (true) / E-
    Slash,
    At,
    Year(usize),
    Month(usize),
    Day(usize),
    Hour(usize),
    Minute(usize),
    Second(usize),
    SubSec(usize),
    AmPm(bool), // true = AM/PM, false = A/P
    Elapsed(char, usize),
    General,
    Space, // _x
}

#[derive(Clone, Debug, Default)]
struct Section {
    toks: Vec<Tok>,
    color: Option<Color>,
    cond: Option<(String, f64)>,
}

fn split_sections(code: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = code.chars().peekable();
    let mut in_q = false;
    let mut in_b = false;
    while let Some(c) = chars.next() {
        match c {
            '"' if !in_b => {
                in_q = !in_q;
                out.last_mut().unwrap().push(c)
            }
            '[' if !in_q => {
                in_b = true;
                out.last_mut().unwrap().push(c)
            }
            ']' if !in_q => {
                in_b = false;
                out.last_mut().unwrap().push(c)
            }
            '\\' if !in_q => {
                out.last_mut().unwrap().push(c);
                if let Some(n) = chars.next() {
                    out.last_mut().unwrap().push(n);
                }
            }
            ';' if !in_q && !in_b => out.push(String::new()),
            _ => out.last_mut().unwrap().push(c),
        }
    }
    out
}

fn color_name(s: &str) -> Option<Color> {
    let l = s.to_ascii_lowercase();
    Some(match l.as_str() {
        "black" => Color::BLACK,
        "white" => Color::WHITE,
        "red" => Color::rgb(0xFF, 0, 0),
        "green" => Color::rgb(0, 0x80, 0),
        "blue" => Color::rgb(0, 0, 0xFF),
        "yellow" => Color::rgb(0xFF, 0xFF, 0),
        "magenta" => Color::rgb(0xFF, 0, 0xFF),
        "cyan" => Color::rgb(0, 0xFF, 0xFF),
        _ if l.starts_with("color") => {
            let n: usize = l[5..].parse().ok()?;
            const PAL: [u32; 8] = [0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF];
            let v = *PAL.get(n.checked_sub(1)?)?;
            Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
        }
        _ => return None,
    })
}

fn parse_section(src: &str) -> Section {
    let chars: Vec<char> = src.chars().collect();
    let mut sec = Section::default();
    let mut i = 0;
    let lower = |c: char| c.to_ascii_lowercase();
    let push_lit = |toks: &mut Vec<Tok>, s: &str| {
        if let Some(Tok::Lit(prev)) = toks.last_mut() {
            prev.push_str(s);
        } else {
            toks.push(Tok::Lit(s.to_string()));
        }
    };
    while i < chars.len() {
        let c = chars[i];
        let run = |ch: char| {
            let mut n = 0;
            while i + n < chars.len() && lower(chars[i + n]) == ch {
                n += 1;
            }
            n
        };
        match c {
            '"' => {
                let mut j = i + 1;
                let mut s = String::new();
                while j < chars.len() && chars[j] != '"' {
                    s.push(chars[j]);
                    j += 1;
                }
                push_lit(&mut sec.toks, &s);
                i = j + 1;
            }
            '\\' => {
                if let Some(n) = chars.get(i + 1) {
                    push_lit(&mut sec.toks, &n.to_string());
                }
                i += 2;
            }
            '_' => {
                sec.toks.push(Tok::Space);
                i += 2;
            }
            '*' => {
                // repeat-to-fill: shown as a single copy of the character
                if let Some(n) = chars.get(i + 1) {
                    push_lit(&mut sec.toks, &n.to_string());
                }
                i += 2;
            }
            '[' => {
                let end = chars[i..].iter().position(|&c| c == ']').map(|p| i + p).unwrap_or(chars.len());
                let inner: String = chars[i + 1..end.min(chars.len())].iter().collect();
                i = end + 1;
                if let Some(col) = color_name(&inner) {
                    sec.color = Some(col);
                } else if let Some(rest) = inner.strip_prefix('$') {
                    let sym = rest.split('-').next().unwrap_or("");
                    push_lit(&mut sec.toks, sym);
                } else if inner.starts_with(['<', '>', '=']) {
                    let op_len = inner.chars().take_while(|c| matches!(c, '<' | '>' | '=')).count();
                    if let Ok(v) = inner[op_len..].trim().parse::<f64>() {
                        sec.cond = Some((inner[..op_len].to_string(), v));
                    }
                } else {
                    let l = inner.to_ascii_lowercase();
                    if !l.is_empty() && l.chars().all(|c| c == l.chars().next().unwrap()) && matches!(l.chars().next(), Some('h' | 'm' | 's')) {
                        sec.toks.push(Tok::Elapsed(l.chars().next().unwrap(), l.len()));
                    }
                }
            }
            '0' | '#' | '?' => {
                sec.toks.push(Tok::Digit(c));
                i += 1;
            }
            '.' => {
                // ".0" right after seconds = fractions of a second
                let after_sec = sec.toks.iter().rev().find(|t| !matches!(t, Tok::Lit(_))).is_some_and(|t| matches!(t, Tok::Second(_) | Tok::Elapsed('s', _)));
                if after_sec && chars.get(i + 1) == Some(&'0') {
                    let mut n = 0;
                    while chars.get(i + 1 + n) == Some(&'0') {
                        n += 1;
                    }
                    sec.toks.push(Tok::SubSec(n));
                    i += 1 + n;
                } else {
                    sec.toks.push(Tok::Dot);
                    i += 1;
                }
            }
            ',' => {
                sec.toks.push(Tok::Comma);
                i += 1;
            }
            '%' => {
                sec.toks.push(Tok::Percent);
                i += 1;
            }
            '/' => {
                sec.toks.push(Tok::Slash);
                i += 1;
            }
            '@' => {
                sec.toks.push(Tok::At);
                i += 1;
            }
            'E' | 'e' if matches!(chars.get(i + 1), Some('+') | Some('-')) => {
                sec.toks.push(Tok::Exp(chars[i + 1] == '+'));
                i += 2;
            }
            'y' | 'Y' => {
                let n = run('y');
                sec.toks.push(Tok::Year(n));
                i += n;
            }
            'd' | 'D' => {
                let n = run('d');
                sec.toks.push(Tok::Day(n));
                i += n;
            }
            'h' | 'H' => {
                let n = run('h');
                sec.toks.push(Tok::Hour(n));
                i += n;
            }
            's' | 'S' => {
                let n = run('s');
                sec.toks.push(Tok::Second(n));
                i += n;
            }
            'm' | 'M' => {
                let n = run('m');
                sec.toks.push(Tok::Month(n));
                i += n;
            }
            'a' | 'A' => {
                let rest: String = chars[i..].iter().take(5).collect::<String>().to_ascii_uppercase();
                if rest.starts_with("AM/PM") {
                    sec.toks.push(Tok::AmPm(true));
                    i += 5;
                } else if rest.starts_with("A/P") {
                    sec.toks.push(Tok::AmPm(false));
                    i += 3;
                } else {
                    push_lit(&mut sec.toks, &c.to_string());
                    i += 1;
                }
            }
            'g' | 'G' => {
                let rest: String = chars[i..].iter().take(7).collect::<String>().to_ascii_lowercase();
                if rest == "general" {
                    sec.toks.push(Tok::General);
                    i += 7;
                } else {
                    push_lit(&mut sec.toks, &c.to_string());
                    i += 1;
                }
            }
            _ => {
                push_lit(&mut sec.toks, &c.to_string());
                i += 1;
            }
        }
    }
    // "m" after an hour or before a second means minutes
    let n = sec.toks.len();
    for k in 0..n {
        if let Tok::Month(len) = sec.toks[k] {
            let prev = sec.toks[..k].iter().rev().find(|t| !matches!(t, Tok::Lit(_) | Tok::Space));
            let next = sec.toks[k + 1..].iter().find(|t| !matches!(t, Tok::Lit(_) | Tok::Space));
            let after_h = matches!(prev, Some(Tok::Hour(_)) | Some(Tok::Elapsed('h', _)));
            let before_s = matches!(next, Some(Tok::Second(_)) | Some(Tok::Elapsed('s', _)));
            if len <= 2 && (after_h || before_s) {
                sec.toks[k] = Tok::Minute(len);
            }
        }
    }
    sec
}

fn is_date(sec: &Section) -> bool {
    sec.toks
        .iter()
        .any(|t| matches!(t, Tok::Year(_) | Tok::Month(_) | Tok::Day(_) | Tok::Hour(_) | Tok::Minute(_) | Tok::Second(_) | Tok::Elapsed(..) | Tok::AmPm(_)))
}

/// True when the format shows dates or times (used to pick editors and alignment).
pub fn is_date_format(code: &str) -> bool {
    split_sections(code).first().is_some_and(|s| is_date(&parse_section(s)))
}

/// Formats a value with a format code.
pub fn format(value: &Value, code: &str) -> Formatted {
    let plain = |t: String| Formatted { text: t, color: None };
    let code = code.trim();
    match value {
        Value::Empty => return plain(String::new()),
        Value::Err(e) => return plain(e.as_str().into()),
        Value::Bool(b) => return plain(if *b { "TRUE" } else { "FALSE" }.into()),
        Value::Array(_) => return format(&value.scalar(), code),
        Value::Lambda(_) => return plain("#CALC!".into()),
        _ => {}
    }
    if code.is_empty() || code.eq_ignore_ascii_case("general") || code == "@" && !matches!(value, Value::Text(_)) {
        return plain(value.display());
    }
    let raw = split_sections(code);
    let secs: Vec<Section> = raw.iter().map(|s| parse_section(s)).collect();
    match value {
        Value::Text(t) => {
            let sec = if secs.len() >= 4 { Some(&secs[3]) } else { secs.iter().find(|s| s.toks.contains(&Tok::At)) };
            match sec {
                Some(s) => {
                    let mut out = String::new();
                    for tk in &s.toks {
                        match tk {
                            Tok::At => out.push_str(t),
                            Tok::Lit(l) => out.push_str(l),
                            Tok::Space => out.push(' '),
                            _ => {}
                        }
                    }
                    Formatted { text: out, color: s.color }
                }
                None => plain(t.to_string()),
            }
        }
        Value::Num(n) => {
            let n = *n;
            // pick the section
            let has_cond = secs.iter().any(|s| s.cond.is_some());
            let (sec, val, neg_sign) = if has_cond {
                let test = |c: &Option<(String, f64)>| match c {
                    Some((op, v)) => match op.as_str() {
                        "<" => n < *v,
                        "<=" => n <= *v,
                        ">" => n > *v,
                        ">=" => n >= *v,
                        "=" => n == *v,
                        "<>" => n != *v,
                        _ => false,
                    },
                    None => false,
                };
                if test(&secs[0].cond) {
                    (&secs[0], n.abs(), n < 0.0)
                } else if secs.len() > 1 && test(&secs[1].cond) {
                    (&secs[1], n.abs(), n < 0.0)
                } else if secs.len() > 2 {
                    (&secs[2], n.abs(), n < 0.0)
                } else {
                    (&secs[secs.len() - 1], n.abs(), n < 0.0)
                }
            } else if n < 0.0 && secs.len() >= 2 && !secs[1].toks.is_empty() {
                (&secs[1], -n, false)
            } else if n == 0.0 && secs.len() >= 3 {
                (&secs[2], n, false)
            } else {
                (&secs[0], n.abs(), n < 0.0)
            };
            let text = format_number_section(sec, val, neg_sign);
            Formatted { text, color: sec.color }
        }
        _ => plain(value.display()),
    }
}

fn format_number_section(sec: &Section, v: f64, neg: bool) -> String {
    if sec.toks.iter().any(|t| *t == Tok::General) {
        let mut out = String::new();
        for t in &sec.toks {
            match t {
                Tok::General => out.push_str(&format_general(if neg { -v } else { v })),
                Tok::Lit(l) => out.push_str(l),
                Tok::Space => out.push(' '),
                _ => {}
            }
        }
        return out;
    }
    if is_date(sec) {
        return format_date(sec, if neg { -v } else { v });
    }
    let has_digits = sec.toks.iter().any(|t| matches!(t, Tok::Digit(_)));
    if !has_digits {
        // a format with only literals ("-"), e.g. the zero section of Accounting
        let mut out = String::new();
        for t in &sec.toks {
            match t {
                Tok::Lit(l) => out.push_str(l),
                Tok::Space => out.push(' '),
                Tok::At => {}
                Tok::Percent => out.push('%'),
                _ => {}
            }
        }
        return if neg && !out.is_empty() { format!("-{out}") } else { out };
    }
    let s = if sec.toks.contains(&Tok::Slash) {
        format_fraction(sec, v)
    } else if sec.toks.iter().any(|t| matches!(t, Tok::Exp(_))) {
        format_exp(sec, v)
    } else {
        format_plain(&sec.toks, v)
    };
    if neg {
        // don't show "-0.00"
        let nonzero = s.chars().any(|c| c.is_ascii_digit() && c != '0');
        if nonzero {
            format!("-{s}")
        } else {
            s
        }
    } else {
        s
    }
}

/// Formats with digit placeholders, thousands separators, scaling commas and percent.
fn format_plain(toks: &[Tok], v: f64) -> String {
    let dot = toks.iter().position(|t| *t == Tok::Dot);
    let last_digit = toks.iter().rposition(|t| matches!(t, Tok::Digit(_))).unwrap_or(0);
    let first_digit = toks.iter().position(|t| matches!(t, Tok::Digit(_))).unwrap_or(0);
    // commas right after the last digit placeholder scale by 1000
    let mut scale = 0;
    let mut grouping = false;
    for (i, t) in toks.iter().enumerate() {
        if *t == Tok::Comma {
            let in_int = i > first_digit && i < dot.unwrap_or(usize::MAX) && i < last_digit;
            let trailing = i > last_digit || (dot.is_some_and(|d| i + 1 == d) && i > first_digit);
            if trailing && !in_int {
                scale += 1;
            } else if in_int {
                grouping = true;
            }
        }
    }
    let pct = toks.iter().filter(|t| **t == Tok::Percent).count() as i32;
    let mut v = v * 100f64.powi(pct) / 1000f64.powi(scale);
    let int_toks: Vec<&Tok> = toks.iter().take(dot.unwrap_or(toks.len())).collect();
    let dec_toks: Vec<&Tok> = match dot {
        Some(d) => toks[d + 1..].iter().collect(),
        None => vec![],
    };
    let dec_n = dec_toks.iter().filter(|t| matches!(t, Tok::Digit(_))).count();
    v = round_half_away(v, dec_n as i32);
    let s = format!("{:.*}", dec_n, v);
    let (int_str, dec_str) = match s.split_once('.') {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (s, String::new()),
    };
    let int_digits: Vec<char> = if int_str == "0" { vec![] } else { int_str.chars().collect() };

    // integer part, right to left
    let mut out_rev: Vec<String> = Vec::new();
    let mut di = int_digits.len();
    let mut emitted = 0usize;
    let n_int_ph = int_toks.iter().filter(|t| matches!(t, Tok::Digit(_))).count();
    let mut ph_seen = 0;
    let emit_digit = |out_rev: &mut Vec<String>, d: char, emitted: &mut usize| {
        if grouping && *emitted > 0 && *emitted % 3 == 0 {
            out_rev.push(",".into());
        }
        out_rev.push(d.to_string());
        *emitted += 1;
    };
    for t in int_toks.iter().rev() {
        match t {
            Tok::Digit(p) => {
                ph_seen += 1;
                if di > 0 {
                    di -= 1;
                    emit_digit(&mut out_rev, int_digits[di], &mut emitted);
                } else {
                    match p {
                        '0' => emit_digit(&mut out_rev, '0', &mut emitted),
                        '?' => out_rev.push(" ".into()),
                        _ => {}
                    }
                }
                if ph_seen == n_int_ph {
                    // leftmost placeholder takes the remaining digits
                    while di > 0 {
                        di -= 1;
                        emit_digit(&mut out_rev, int_digits[di], &mut emitted);
                    }
                }
            }
            Tok::Lit(l) => out_rev.push(l.clone()),
            Tok::Space => out_rev.push(" ".into()),
            Tok::Percent => out_rev.push("%".into()),
            Tok::Comma => {}
            _ => {}
        }
    }
    if n_int_ph == 0 && !int_digits.is_empty() {
        out_rev.push(int_digits.iter().collect());
    }
    let mut out: String = out_rev.into_iter().rev().collect();
    if let Some(_d) = dot {
        out.push('.');
        let mut dec_chars: Vec<char> = dec_str.chars().collect();
        // trailing zeros for # and ?
        let phs: Vec<char> = dec_toks.iter().filter_map(|t| if let Tok::Digit(p) = t { Some(*p) } else { None }).collect();
        let mut k = dec_chars.len();
        while k > 0 && dec_chars[k - 1] == '0' && phs.get(k - 1).is_some_and(|p| *p != '0') {
            dec_chars[k - 1] = if phs[k - 1] == '?' { ' ' } else { '\0' };
            k -= 1;
        }
        let mut idx = 0;
        for t in &dec_toks {
            match t {
                Tok::Digit(_) => {
                    if let Some(&c) = dec_chars.get(idx) {
                        if c != '\0' {
                            out.push(c);
                        }
                    }
                    idx += 1;
                }
                Tok::Lit(l) => out.push_str(l),
                Tok::Space => out.push(' '),
                Tok::Percent => out.push('%'),
                _ => {}
            }
        }
    }
    out
}

fn round_half_away(v: f64, dec: i32) -> f64 {
    let m = 10f64.powi(dec);
    let r = (v * m).abs();
    // nudge to fix 1.005-style binary representation errors
    let r = (r + r * 1e-15).round();
    (r / m).copysign(v)
}

fn format_exp(sec: &Section, v: f64) -> String {
    let e_pos = sec.toks.iter().position(|t| matches!(t, Tok::Exp(_))).unwrap();
    let plus = matches!(sec.toks[e_pos], Tok::Exp(true));
    let mant_toks = &sec.toks[..e_pos];
    let exp_toks = &sec.toks[e_pos + 1..];
    let dot = mant_toks.iter().position(|t| *t == Tok::Dot).unwrap_or(mant_toks.len());
    let int_ph = mant_toks[..dot].iter().filter(|t| matches!(t, Tok::Digit(_))).count().max(1) as i32;
    let has_hash = mant_toks[..dot].iter().any(|t| *t == Tok::Digit('#'));
    let mut exp = if v == 0.0 { 0 } else { v.log10().floor() as i32 };
    if has_hash && int_ph > 1 {
        exp = exp.div_euclid(int_ph) * int_ph;
    } else {
        exp -= int_ph - 1;
    }
    let mut mant = if v == 0.0 { 0.0 } else { v / 10f64.powi(exp) };
    let dec_n = mant_toks[dot.min(mant_toks.len())..].iter().filter(|t| matches!(t, Tok::Digit(_))).count() as i32;
    if round_half_away(mant, dec_n) >= 10f64.powi(int_ph) {
        mant /= 10.0;
        exp += 1;
    }
    let m = format_plain(mant_toks, mant);
    let exp_digits = exp_toks.iter().filter(|t| matches!(t, Tok::Digit(_))).count().max(1);
    let sign = if exp < 0 {
        "-"
    } else if plus {
        "+"
    } else {
        ""
    };
    format!("{m}E{sign}{:0width$}", exp.abs(), width = exp_digits)
}

fn format_fraction(sec: &Section, v: f64) -> String {
    let slash = sec.toks.iter().position(|t| *t == Tok::Slash).unwrap();
    let before = &sec.toks[..slash];
    let after = &sec.toks[slash + 1..];
    // numerator placeholders: the digit run right before the slash
    let mut num_start = slash;
    while num_start > 0 && matches!(before[num_start - 1], Tok::Digit(_)) {
        num_start -= 1;
    }
    let int_toks = &before[..num_start];
    let has_int = int_toks.iter().any(|t| matches!(t, Tok::Digit(_)));
    let num_ph = slash - num_start;
    // denominator: digits or a fixed number in a literal
    let den_digits = after.iter().take_while(|t| matches!(t, Tok::Digit(_))).count();
    let fixed_den: Option<u64> = match after.first() {
        Some(Tok::Lit(l)) => l.trim().parse().ok(),
        Some(Tok::Digit(_)) => {
            let s: String = after.iter().take_while(|t| matches!(t, Tok::Digit(_))).map(|t| if let Tok::Digit(c) = t { *c } else { ' ' }).collect();
            if s.chars().all(|c| c.is_ascii_digit()) && s.chars().any(|c| c != '0') {
                s.parse().ok()
            } else {
                None
            }
        }
        _ => None,
    };
    let (int_part, frac) = if has_int { (v.trunc(), v.fract()) } else { (0.0, v) };
    let (mut num, den) =
        if let Some(d) = fixed_den { ((frac * d as f64).round() as u64, d) } else { best_fraction(frac, 10u64.pow(den_digits.max(1) as u32) - 1) };
    let mut int_part = int_part;
    if has_int && num == den && den > 0 {
        int_part += 1.0;
        num = 0;
    }
    let int_s = if has_int {
        let s = format_plain(int_toks, int_part);
        if int_part == 0.0 && num != 0 {
            s.replace('0', "").trim_end().to_string() + " "
        } else {
            s
        }
    } else {
        String::new()
    };
    let int_s = if has_int && !int_s.ends_with(' ') && !int_s.is_empty() { format!("{int_s} ") } else { int_s };
    if num == 0 && has_int {
        let w = num_ph + 1 + den_digits.max(1);
        return format!("{}{}", int_s.trim_end(), " ".repeat(w + 1)).trim_end().to_string();
    }
    let num_s = format!("{:>w$}", num, w = num_ph);
    let den_s = format!("{:<w$}", den, w = den_digits);
    let rest: String = after
        .iter()
        .skip_while(|t| matches!(t, Tok::Digit(_)))
        .filter_map(|t| {
            if let Tok::Lit(l) = t {
                if fixed_den.is_some() && Some(l.trim().parse::<u64>().ok()) == Some(fixed_den) {
                    None
                } else {
                    Some(l.clone())
                }
            } else {
                None
            }
        })
        .collect();
    format!("{int_s}{num_s}/{den_s}{rest}")
}

fn best_fraction(x: f64, max_den: u64) -> (u64, u64) {
    if x <= 0.0 {
        return (0, 1);
    }
    let mut best = (0u64, 1u64);
    let mut best_err = f64::MAX;
    for d in 1..=max_den.min(9999) {
        let n = (x * d as f64).round() as u64;
        let err = (x - n as f64 / d as f64).abs();
        if err < best_err - 1e-12 {
            best = (n, d);
            best_err = err;
            if err < 1e-9 {
                break;
            }
        }
    }
    best
}

fn format_date(sec: &Section, v: f64) -> String {
    if v < 0.0 {
        return "#".repeat(8);
    }
    let has_ampm = sec.toks.iter().any(|t| matches!(t, Tok::AmPm(_)));
    let sub_n = sec.toks.iter().find_map(|t| if let Tok::SubSec(n) = t { Some(*n) } else { None }).unwrap_or(0);
    // round to the shown precision
    let unit = 86400.0 * 10f64.powi(sub_n as i32);
    let v = (v * unit).round() / unit;
    let (y, mo, d) = dates::ymd(v);
    let (h, mi, s, sub) = dates::hms(v);
    let mut out = String::new();
    for t in &sec.toks {
        match t {
            Tok::Lit(l) => out.push_str(l),
            Tok::Space => out.push(' '),
            Tok::Year(n) => {
                if *n <= 2 {
                    out.push_str(&format!("{:02}", y.rem_euclid(100)))
                } else {
                    out.push_str(&format!("{:04}", y))
                }
            }
            Tok::Month(n) => {
                let name = dates::MONTHS[(mo as usize).clamp(1, 12) - 1];
                match n {
                    1 => out.push_str(&mo.to_string()),
                    2 => out.push_str(&format!("{:02}", mo)),
                    3 => out.push_str(&name[..3]),
                    5 => out.push_str(&name[..1]),
                    _ => out.push_str(name),
                }
            }
            Tok::Day(n) => {
                let wd = dates::DAYS[dates::weekday(v) as usize];
                match n {
                    1 => out.push_str(&d.to_string()),
                    2 => out.push_str(&format!("{:02}", d)),
                    3 => out.push_str(&wd[..3]),
                    _ => out.push_str(wd),
                }
            }
            Tok::Hour(n) => {
                let hh = if has_ampm {
                    let x = h % 12;
                    if x == 0 {
                        12
                    } else {
                        x
                    }
                } else {
                    h
                };
                if *n >= 2 {
                    out.push_str(&format!("{:02}", hh))
                } else {
                    out.push_str(&hh.to_string())
                }
            }
            Tok::Minute(n) => {
                if *n >= 2 {
                    out.push_str(&format!("{:02}", mi))
                } else {
                    out.push_str(&mi.to_string())
                }
            }
            Tok::Second(n) => {
                if *n >= 2 {
                    out.push_str(&format!("{:02}", s))
                } else {
                    out.push_str(&s.to_string())
                }
            }
            Tok::SubSec(n) => {
                let f = format!("{:.*}", n, sub);
                out.push_str(f.trim_start_matches('0'));
            }
            Tok::AmPm(full) => {
                let pm = h >= 12;
                out.push_str(match (full, pm) {
                    (true, false) => "AM",
                    (true, true) => "PM",
                    (false, false) => "A",
                    (false, true) => "P",
                });
            }
            Tok::Elapsed(c, n) => {
                let total = match c {
                    'h' => (v * 24.0).floor(),
                    'm' => (v * 1440.0).floor(),
                    _ => (v * 86400.0).round(),
                };
                out.push_str(&format!("{:0w$}", total as i64, w = *n));
            }
            Tok::Digit(c) => out.push(if *c == '0' { '0' } else { ' ' }),
            Tok::Dot => out.push('.'),
            Tok::Comma => out.push(','),
            Tok::Slash => out.push('/'),
            Tok::Percent => out.push('%'),
            _ => {}
        }
    }
    out
}

/// Parses text as a plain number ("1,234.5", "12%", "$5", "(3)", "1e3"). Dates and times are
/// accepted too, as Excel does when coercing text in arithmetic.
pub fn parse_number(s: &str) -> Option<f64> {
    parse_input(s).map(|(v, _)| v)
}

/// Recognises typed input. Returns the value and a format to apply when the input implies one
/// (percent, currency, date, time, thousands separators).
pub fn parse_input(s: &str) -> Option<(f64, Option<&'static str>)> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    if let Some(r) = parse_plain(t) {
        return Some(r);
    }
    parse_datetime(t)
}

fn parse_plain(t: &str) -> Option<(f64, Option<&'static str>)> {
    let mut s = t.to_string();
    let mut neg = false;
    if s.starts_with('(') && s.ends_with(')') {
        neg = true;
        s = s[1..s.len() - 1].trim().to_string();
    }
    if let Some(r) = s.strip_prefix('-') {
        neg = !neg;
        s = r.trim().to_string();
    } else if let Some(r) = s.strip_prefix('+') {
        s = r.trim().to_string();
    }
    let mut fmt = None;
    for cur in ['$', '€', '£', '¥'] {
        if let Some(r) = s.strip_prefix(cur) {
            s = r.trim().to_string();
            fmt = Some(match cur {
                '€' => "[$€-x-euro2] #,##0.00",
                '£' => "[$£-809]#,##0.00",
                '¥' => "[$¥-411]#,##0",
                _ => "$#,##0.00",
            });
            if let Some(r) = s.strip_prefix('-') {
                neg = !neg;
                s = r.to_string();
            }
            break;
        }
    }
    let mut pct = false;
    if let Some(r) = s.strip_suffix('%') {
        pct = true;
        s = r.trim().to_string();
    }
    if s.contains(',') {
        // thousands separators must be in groups of three
        let int = s.split(['.', 'e', 'E']).next().unwrap_or("");
        let groups: Vec<&str> = int.split(',').collect();
        if groups[0].is_empty() || groups[0].len() > 3 || groups[1..].iter().any(|g| g.len() != 3) {
            return None;
        }
        s = s.replace(',', "");
        if fmt.is_none() {
            fmt = Some(if s.contains('.') { "#,##0.00" } else { "#,##0" });
        }
    }
    if s.is_empty()
        || !s.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'))
        || !s.chars().next().unwrap().is_ascii_digit() && !s.starts_with('.')
    {
        return None;
    }
    let mut v: f64 = s.parse().ok()?;
    if pct {
        v /= 100.0;
        fmt = Some(if s.contains('.') { "0.00%" } else { "0%" });
    }
    if neg {
        v = -v;
    }
    Some((v, fmt))
}

fn month_from_name(s: &str) -> Option<u32> {
    let l = s.to_ascii_lowercase();
    if l.len() < 3 {
        return None;
    }
    dates::MONTHS
        .iter()
        .position(|m| {
            m.to_ascii_lowercase().starts_with(&l) || (l.len() >= 3 && m.to_ascii_lowercase().starts_with(&l[..3]) && m.to_ascii_lowercase().starts_with(&l))
        })
        .map(|i| i as u32 + 1)
}

fn parse_time(t: &str) -> Option<f64> {
    let t = t.trim();
    let up = t.to_ascii_uppercase();
    let (body, ampm) = if let Some(b) = up.strip_suffix("AM").or_else(|| up.strip_suffix('A')) {
        (b.trim().to_string(), Some(false))
    } else if let Some(b) = up.strip_suffix("PM").or_else(|| up.strip_suffix('P')) {
        (b.trim().to_string(), Some(true))
    } else {
        (up.clone(), None)
    };
    let parts: Vec<&str> = body.split(':').collect();
    if parts.is_empty() || parts.len() > 3 || (parts.len() == 1 && ampm.is_none()) {
        return None;
    }
    let mut h: f64 = parts[0].trim().parse().ok()?;
    let m: f64 = parts.get(1).map(|p| p.trim().parse().ok()).unwrap_or(Some(0.0))?;
    let s: f64 = parts.get(2).map(|p| p.trim().parse().ok()).unwrap_or(Some(0.0))?;
    if m >= 60.0 || s >= 60.0 || h < 0.0 {
        return None;
    }
    if let Some(pm) = ampm {
        if h > 12.0 {
            return None;
        }
        if h == 12.0 {
            h = 0.0;
        }
        if pm {
            h += 12.0;
        }
    }
    Some((h * 3600.0 + m * 60.0 + s) / 86400.0)
}

fn parse_date(t: &str) -> Option<(f64, &'static str)> {
    let parts: Vec<&str> = t.split(['-', '/', ' ', ',', '.']).filter(|p| !p.is_empty()).collect();
    let num = |s: &str| s.parse::<i64>().ok();
    let year = |y: i64, s: &str| {
        if s.len() <= 2 {
            if y < 30 {
                2000 + y
            } else {
                1900 + y
            }
        } else {
            y
        }
    };
    let (y, m, d, f) = match parts.as_slice() {
        // ISO yyyy-mm-dd
        [a, b, c] if a.len() == 4 && num(a).is_some() => (num(a)?, num(b).or(month_from_name(b).map(|m| m as i64))?, num(c)?, "yyyy-mm-dd"),
        // m/d/yyyy
        [a, b, c] if num(a).is_some() && num(b).is_some() && num(c).is_some() => (year(num(c)?, c), num(a)?, num(b)?, "m/d/yyyy"),
        // 15-Jan-2024
        [a, b, c] if num(a).is_some() && month_from_name(b).is_some() => (year(num(c)?, c), month_from_name(b)? as i64, num(a)?, "d-mmm-yyyy"),
        // Jan 15 2024
        [a, b, c] if month_from_name(a).is_some() && num(b).is_some() => (year(num(c)?, c), month_from_name(a)? as i64, num(b)?, "mmm d, yyyy"),
        // 15-Jan
        [a, b] if num(a).is_some() && month_from_name(b).is_some() => (chrono_year(), month_from_name(b)? as i64, num(a)?, "d-mmm"),
        // Jan-2024
        [a, b] if month_from_name(a).is_some() && b.len() == 4 => (num(b)?, month_from_name(a)? as i64, 1, "mmm-yy"),
        // 1/15 (this year)
        [a, b] if t.contains('/') && num(a).is_some() && num(b).is_some() => (chrono_year(), num(a)?, num(b)?, "d-mmm"),
        _ => return None,
    };
    if !(1..=12).contains(&m) || d < 1 || d > dates::days_in_month(y, m as u32) as i64 {
        return None;
    }
    Some((dates::serial(y, m, d)?, f))
}

fn chrono_year() -> i64 {
    dates::ymd(dates::now()).0
}

fn parse_datetime(t: &str) -> Option<(f64, Option<&'static str>)> {
    if let Some(tm) = parse_time(t) {
        let has_sec = t.matches(':').count() == 2;
        let ampm = t.to_ascii_uppercase().contains('M');
        let f = match (has_sec, ampm) {
            (true, true) => "h:mm:ss AM/PM",
            (true, false) => "h:mm:ss",
            (false, true) => "h:mm AM/PM",
            _ => "h:mm",
        };
        return Some((tm, Some(f)));
    }
    if let Some((d, f)) = parse_date(t) {
        return Some((d, Some(f)));
    }
    // date and time separated by a space or 'T'
    for sep in [' ', 'T'] {
        if let Some(i) = t.rfind(sep) {
            let (a, b) = (&t[..i], &t[i + 1..]);
            // "3:30 PM" style suffixes
            let (a, b) = if matches!(b.to_ascii_uppercase().as_str(), "AM" | "PM") {
                match a.rfind(' ') {
                    Some(j) => (&a[..j], &t[j + 1..]),
                    None => continue,
                }
            } else {
                (a, b)
            };
            if let (Some((d, _)), Some(tm)) = (parse_date(a), parse_time(b)) {
                return Some((d + tm, Some("yyyy-mm-dd h:mm")));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn f(v: f64, c: &str) -> String {
        format(&Value::Num(v), c).text
    }
    #[test]
    fn numbers() {
        assert_eq!(f(1234.567, "#,##0.00"), "1,234.57");
        assert_eq!(f(-1234.567, "#,##0.00"), "-1,234.57");
        assert_eq!(f(0.5, "0%"), "50%");
        assert_eq!(f(0.1234, "0.0%"), "12.3%");
        assert_eq!(f(5.0, "000"), "005");
        assert_eq!(f(1234567.0, "#,##0,"), "1,235");
        assert_eq!(f(1.5, "#.##"), "1.5");
        assert_eq!(f(-5.0, "0.00;(0.00)"), "(5.00)");
        assert_eq!(f(0.0, "0.00;-0.00;\"zero\""), "zero");
        assert_eq!(f(12345.0, "0.00E+00"), "1.23E+04");
        assert_eq!(f(1.25, "# ?/?"), "1 1/4");
        assert_eq!(f(2.005, "0.00"), "2.01");
        assert_eq!(f(1234.5, "$#,##0.00"), "$1,234.50");
        assert_eq!(f(0.0, "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)").trim(), "$ -");
        assert_eq!(format(&Value::Num(-3.0), "[Red]0;[Blue]-0").color, Some(Color::rgb(0, 0, 255)));
    }
    #[test]
    fn dates() {
        assert_eq!(f(45306.0, "yyyy-mm-dd"), "2024-01-15");
        assert_eq!(f(45306.0, "mmm d, yyyy"), "Jan 15, 2024");
        assert_eq!(f(45306.0, "dddd"), "Monday");
        assert_eq!(f(45306.75, "h:mm AM/PM"), "6:00 PM");
        assert_eq!(f(45306.5, "hh:mm:ss"), "12:00:00");
        assert_eq!(f(1.5, "[h]:mm"), "36:00");
        assert_eq!(f(45306.0, "m/d/yy"), "1/15/24");
    }
    #[test]
    fn input() {
        assert_eq!(parse_input("1,234"), Some((1234.0, Some("#,##0"))));
        assert_eq!(parse_input("12%"), Some((0.12, Some("0%"))));
        assert_eq!(parse_input("$5.50").unwrap().0, 5.5);
        assert_eq!(parse_input("2024-01-15").unwrap().0, 45306.0);
        assert_eq!(parse_input("1/15/2024").unwrap().0, 45306.0);
        assert_eq!(parse_input("6:00 PM").unwrap().0, 0.75);
        assert_eq!(parse_input("abc"), None);
        assert_eq!(parse_input("1,23"), None);
        assert_eq!(parse_input("(42)").unwrap().0, -42.0);
    }
}
