//! The worksheet function library.
//!
//! Functions come in two kinds. Scalar functions receive evaluated values and are applied element
//! by element when an argument is an array (so `=LEN(A1:A5)` returns five lengths). Raw functions
//! receive the unevaluated argument expressions; they handle ranges, laziness (IF) and arrays
//! themselves.

mod datetime;
mod engineering;
mod financial;
pub mod helpers;
mod info;
mod logical;
mod lookup;
mod math;
mod stats;
mod text;

use crate::engine::eval::{Ev, Evaluator};
use crate::engine::parser::Expr;
use crate::engine::value::{Array, ErrorKind, VResult, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

pub type ScalarFn = fn(&[Value]) -> VResult<Value>;
pub type RawFn = fn(&Evaluator, &[Expr]) -> Ev;

#[derive(Clone, Copy)]
pub enum Imp {
    Scalar(ScalarFn),
    Raw(RawFn),
}

#[derive(Clone, Copy)]
pub struct Def {
    pub min: usize,
    pub max: usize,
    pub imp: Imp,
    pub category: &'static str,
}

pub struct Registry {
    map: HashMap<&'static str, Def>,
    current: &'static str,
}

impl Registry {
    pub fn category(&mut self, c: &'static str) {
        self.current = c;
    }
    pub fn scalar(&mut self, name: &'static str, min: usize, max: usize, f: ScalarFn) {
        self.map.insert(name, Def { min, max, imp: Imp::Scalar(f), category: self.current });
    }
    pub fn raw(&mut self, name: &'static str, min: usize, max: usize, f: RawFn) {
        self.map.insert(name, Def { min, max, imp: Imp::Raw(f), category: self.current });
    }
    pub fn alias(&mut self, name: &'static str, of: &str) {
        if let Some(d) = self.map.get(of).copied() {
            self.map.insert(name, d);
        }
    }
}

fn registry() -> &'static HashMap<&'static str, Def> {
    static REG: OnceLock<HashMap<&'static str, Def>> = OnceLock::new();
    REG.get_or_init(|| {
        let mut r = Registry { map: HashMap::new(), current: "" };
        r.category("Math");
        math::register(&mut r);
        r.category("Statistical");
        stats::register(&mut r);
        r.category("Logical");
        logical::register(&mut r);
        r.category("Text");
        text::register(&mut r);
        r.category("Lookup");
        lookup::register(&mut r);
        r.category("Date and time");
        datetime::register(&mut r);
        r.category("Information");
        info::register(&mut r);
        r.category("Financial");
        financial::register(&mut r);
        r.category("Engineering");
        engineering::register(&mut r);
        r.map
    })
}

/// Every function name with its category, sorted (for the function picker and autocomplete).
pub fn catalog() -> Vec<(&'static str, &'static str)> {
    let mut v: Vec<_> = registry().iter().map(|(k, d)| (*k, d.category)).collect();
    v.sort();
    v
}

pub fn exists(name: &str) -> bool {
    registry().contains_key(name)
}

pub fn call(ev: &Evaluator, name: &str, args: &[Expr]) -> Ev {
    let Some(def) = registry().get(name) else {
        // a LET/LAMBDA-bound function called by name
        if let Some(Ev::V(Value::Lambda(l))) = ev.lookup_name(name) {
            let vals = args.iter().map(|a| ev.eval(a)).collect();
            return ev.invoke(&l, vals);
        }
        return ErrorKind::Name.into();
    };
    if args.len() < def.min || args.len() > def.max {
        return ErrorKind::Value.into();
    }
    match def.imp {
        Imp::Raw(f) => f(ev, args),
        Imp::Scalar(f) => {
            let vals: Vec<Value> = args.iter().map(|a| ev.value(a)).collect();
            Ev::V(apply_scalar(f, &vals))
        }
    }
}

pub fn apply_scalar(f: ScalarFn, vals: &[Value]) -> Value {
    let mut rows = 0;
    let mut cols = 0;
    for v in vals {
        if let Value::Array(a) = v {
            rows = rows.max(a.rows);
            cols = cols.max(a.cols);
        }
    }
    let run = |args: &[Value]| match f(args) {
        Ok(v) => v,
        Err(e) => Value::Err(e),
    };
    if rows == 0 {
        return run(vals);
    }
    let mut out = Vec::with_capacity(rows * cols);
    let mut buf = vec![Value::Empty; vals.len()];
    for r in 0..rows {
        for c in 0..cols {
            for (i, v) in vals.iter().enumerate() {
                buf[i] = match v {
                    Value::Array(a) => a.get_b(r, c),
                    v => v.clone(),
                };
            }
            out.push(run(&buf));
        }
    }
    Value::from(Array::new(rows, cols, out))
}
