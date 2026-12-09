//! Argument handling shared by the function modules.

use crate::engine::eval::{Ev, Evaluator};
use crate::engine::parser::Expr;
use crate::engine::value::{Array, ErrorKind, VResult, Value};

/// One flattened argument value and whether it came from a reference or array
/// (references ignore text and logicals in SUM-like functions; direct arguments coerce them).
pub struct Item {
    pub v: Value,
    pub direct: bool,
}

pub fn flatten(ev: &Evaluator, args: &[Expr]) -> Vec<Item> {
    let mut out = Vec::new();
    for a in args {
        if matches!(a, Expr::Missing) {
            continue;
        }
        match ev.eval(a) {
            Ev::R(r) => {
                for v in ev.range_array(r).data {
                    out.push(Item { v, direct: false });
                }
            }
            Ev::V(Value::Array(arr)) => {
                for v in arr.data.iter() {
                    out.push(Item { v: v.clone(), direct: false });
                }
            }
            Ev::V(v) => out.push(Item { v, direct: true }),
        }
    }
    out
}

/// Numbers for SUM/AVERAGE/MAX…: numbers from references, coerced direct arguments; errors propagate.
pub fn numbers(ev: &Evaluator, args: &[Expr]) -> VResult<Vec<f64>> {
    let mut out = Vec::new();
    for it in flatten(ev, args) {
        match (&it.v, it.direct) {
            (Value::Num(n), _) => out.push(*n),
            (Value::Err(e), _) => return Err(*e),
            (Value::Bool(b), true) => out.push(if *b { 1.0 } else { 0.0 }),
            (Value::Text(_), true) => out.push(it.v.to_num()?),
            _ => {}
        }
    }
    Ok(out)
}

/// Numbers for the "A" variants (AVERAGEA, MAXA): text counts as 0, logicals as 0/1.
pub fn numbers_a(ev: &Evaluator, args: &[Expr]) -> VResult<Vec<f64>> {
    let mut out = Vec::new();
    for it in flatten(ev, args) {
        match &it.v {
            Value::Num(n) => out.push(*n),
            Value::Err(e) => return Err(*e),
            Value::Bool(b) => out.push(if *b { 1.0 } else { 0.0 }),
            Value::Text(_) => out.push(if it.direct { it.v.to_num()? } else { 0.0 }),
            _ => {}
        }
    }
    Ok(out)
}

/// Numbers from an array value (skipping non-numbers), for functions taking one data argument.
pub fn array_numbers(a: &Array) -> VResult<Vec<f64>> {
    let mut out = Vec::new();
    for v in &a.data {
        match v {
            Value::Num(n) => out.push(*n),
            Value::Err(e) => return Err(*e),
            _ => {}
        }
    }
    Ok(out)
}

/// Pairs of numbers at the same positions in two arrays (CORREL, SLOPE…).
pub fn paired(a: &Array, b: &Array) -> VResult<(Vec<f64>, Vec<f64>)> {
    if a.data.len() != b.data.len() {
        return Err(ErrorKind::NA);
    }
    let mut x = Vec::new();
    let mut y = Vec::new();
    for (p, q) in a.data.iter().zip(&b.data) {
        if let Value::Err(e) = p {
            return Err(*e);
        }
        if let Value::Err(e) = q {
            return Err(*e);
        }
        if let (Value::Num(m), Value::Num(n)) = (p, q) {
            x.push(*m);
            y.push(*n);
        }
    }
    Ok((x, y))
}

pub fn opt_num(ev: &Evaluator, args: &[Expr], i: usize, default: f64) -> VResult<f64> {
    match args.get(i) {
        None | Some(Expr::Missing) => Ok(default),
        Some(e) => ev.num(e),
    }
}

pub fn opt(args: &[Value], i: usize) -> Option<&Value> {
    match args.get(i) {
        None | Some(Value::Empty) => None,
        Some(v) => Some(v),
    }
}

pub fn opt_n(args: &[Value], i: usize, default: f64) -> VResult<f64> {
    match opt(args, i) {
        None => Ok(default),
        Some(v) => v.to_num(),
    }
}

pub fn opt_b(args: &[Value], i: usize, default: bool) -> VResult<bool> {
    match opt(args, i) {
        None => Ok(default),
        Some(v) => v.to_bool(),
    }
}

pub fn n(args: &[Value], i: usize) -> VResult<f64> {
    args[i].to_num()
}
pub fn t(args: &[Value], i: usize) -> VResult<String> {
    args[i].to_text()
}

pub fn num(n: f64) -> VResult<Value> {
    Ok(Value::num(n))
}

/// A COUNTIF-style criterion: "=5", ">3", "<>a*", "apple", 7.
pub struct Criteria {
    op: &'static str,
    num: Option<f64>,
    text: String,
    pattern: Option<Vec<PatTok>>,
    boolean: Option<bool>,
    err: Option<ErrorKind>,
}

#[derive(Clone, Debug)]
enum PatTok {
    Any,
    One,
    Ch(char),
}

impl Criteria {
    pub fn new(c: &Value) -> Criteria {
        let mut cr = Criteria { op: "=", num: None, text: String::new(), pattern: None, boolean: None, err: None };
        match c {
            Value::Num(n) => cr.num = Some(*n),
            Value::Bool(b) => cr.boolean = Some(*b),
            Value::Err(e) => cr.err = Some(*e),
            Value::Empty => {
                cr.text = String::new();
            }
            _ => {
                let s = c.to_text().unwrap_or_default();
                let (op, rest) =
                    ["<=", ">=", "<>", "=", "<", ">"].iter().find(|o| s.starts_with(**o)).map(|o| (*o, &s[o.len()..])).unwrap_or(("=", s.as_str()));
                cr.op = op;
                if let Some(n) = crate::numfmt::parse_number(rest) {
                    cr.num = Some(n);
                } else if rest.eq_ignore_ascii_case("TRUE") {
                    cr.boolean = Some(true);
                } else if rest.eq_ignore_ascii_case("FALSE") {
                    cr.boolean = Some(false);
                } else if let Some(e) = ErrorKind::parse(rest) {
                    cr.err = Some(e);
                }
                cr.text = rest.to_lowercase();
                if (op == "=" || op == "<>") && (rest.contains('*') || rest.contains('?')) {
                    cr.pattern = Some(compile(&cr.text));
                }
            }
        }
        cr
    }

    pub fn matches(&self, v: &Value) -> bool {
        use std::cmp::Ordering;
        let eqop = |ord: Ordering| match self.op {
            "=" => ord == Ordering::Equal,
            "<>" => ord != Ordering::Equal,
            "<" => ord == Ordering::Less,
            "<=" => ord != Ordering::Greater,
            ">" => ord == Ordering::Greater,
            _ => ord != Ordering::Less,
        };
        if let Some(e) = self.err {
            return match v {
                Value::Err(x) => eqop(if *x == e { Ordering::Equal } else { Ordering::Less }),
                _ => self.op == "<>",
            };
        }
        if let Some(b) = self.boolean {
            return match v {
                Value::Bool(x) => eqop(x.cmp(&b)),
                _ => self.op == "<>",
            };
        }
        if let Some(n) = self.num {
            return match v {
                Value::Num(x) => eqop(x.partial_cmp(&n).unwrap_or(Ordering::Less)),
                Value::Text(t) if self.op == "=" || self.op == "<>" => {
                    let same = crate::numfmt::parse_number(t) == Some(n);
                    if self.op == "=" {
                        same
                    } else {
                        !same
                    }
                }
                _ => self.op == "<>",
            };
        }
        // text criterion
        match v {
            Value::Err(_) => false,
            Value::Num(_) | Value::Bool(_) => {
                if self.text.is_empty() {
                    self.op == "<>"
                } else {
                    self.op == "<>"
                }
            }
            Value::Empty => match self.op {
                "=" => self.text.is_empty(),
                "<>" => !self.text.is_empty(),
                _ => false,
            },
            Value::Text(t) => {
                let tl = t.to_lowercase();
                if let Some(p) = &self.pattern {
                    let m = wildcard(p, &tl);
                    return if self.op == "=" { m } else { !m };
                }
                if self.text.is_empty() && self.op == "=" {
                    return t.is_empty();
                }
                eqop(tl.as_str().cmp(self.text.as_str()))
            }
            _ => false,
        }
    }
}

fn compile(p: &str) -> Vec<PatTok> {
    let mut out = Vec::new();
    let mut it = p.chars();
    while let Some(c) = it.next() {
        match c {
            '~' => {
                if let Some(n) = it.next() {
                    out.push(PatTok::Ch(n))
                }
            }
            '*' => out.push(PatTok::Any),
            '?' => out.push(PatTok::One),
            c => out.push(PatTok::Ch(c)),
        }
    }
    out
}

fn wildcard(p: &[PatTok], s: &str) -> bool {
    let s: Vec<char> = s.chars().collect();
    // iterative matcher with backtracking on '*'
    let (mut pi, mut si) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while si < s.len() {
        match p.get(pi) {
            Some(PatTok::One) => {
                pi += 1;
                si += 1;
            }
            Some(PatTok::Ch(c)) if *c == s[si] => {
                pi += 1;
                si += 1;
            }
            Some(PatTok::Any) => {
                star = Some(pi);
                pi += 1;
                mark = si;
            }
            _ => match star {
                Some(sp) => {
                    pi = sp + 1;
                    mark += 1;
                    si = mark;
                }
                None => return false,
            },
        }
    }
    while let Some(PatTok::Any) = p.get(pi) {
        pi += 1;
    }
    pi == p.len()
}

/// Wildcard match used by MATCH/XLOOKUP/SEARCH (case-insensitive).
pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    wildcard(&compile(&pattern.to_lowercase()), &text.to_lowercase())
}

/// Evaluates (range, criteria) pairs into a mask over cells of the first range's shape.
pub fn criteria_mask(ev: &Evaluator, pairs: &[Expr], rows: usize, cols: usize) -> VResult<Vec<bool>> {
    let mut mask = vec![true; rows * cols];
    for ch in pairs.chunks(2) {
        if ch.len() < 2 {
            return Err(ErrorKind::Value);
        }
        let range = ev.array(&ch[0]);
        if range.rows != rows || range.cols != cols {
            return Err(ErrorKind::Value);
        }
        let crit = Criteria::new(&ev.scalar(&ch[1]));
        for (i, v) in range.data.iter().enumerate() {
            if mask[i] && !crit.matches(v) {
                mask[i] = false;
            }
        }
    }
    Ok(mask)
}

pub fn to_array(v: Value) -> Array {
    match v {
        Value::Array(a) => (*a).clone(),
        v => Array::filled(1, 1, v),
    }
}

pub fn err(e: ErrorKind) -> Ev {
    Ev::V(Value::Err(e))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn criteria() {
        let c = Criteria::new(&Value::from(">5"));
        assert!(c.matches(&Value::Num(6.0)));
        assert!(!c.matches(&Value::Num(5.0)));
        let w = Criteria::new(&Value::from("ap*"));
        assert!(w.matches(&Value::from("Apple")));
        assert!(!w.matches(&Value::from("banana")));
        let ne = Criteria::new(&Value::from("<>"));
        assert!(ne.matches(&Value::from("x")));
        assert!(!ne.matches(&Value::Empty));
        assert!(Criteria::new(&Value::Num(3.0)).matches(&Value::from("3")));
        assert!(wildcard_match("a?c*", "abcdef"));
    }
}
