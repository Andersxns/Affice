//! Formula evaluation against a workbook.

use super::address::{CellAddr, Range, MAX_COLS, MAX_ROWS};
use super::parser::{BinOp, Expr, RefTok};
use super::value::{Array, ErrorKind, Lambda, VResult, Value};
use crate::functions;
use crate::model::Workbook;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// A reference to a block of cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RangeRef {
    pub sheet: usize,
    pub range: Range,
}

/// The result of evaluating an expression: a value or a reference (which functions like
/// ROW, OFFSET, SUMIF and INDEX need to see unevaluated).
#[derive(Clone, Debug)]
pub enum Ev {
    V(Value),
    R(RangeRef),
}

impl From<Value> for Ev {
    fn from(v: Value) -> Ev {
        Ev::V(v)
    }
}
impl From<ErrorKind> for Ev {
    fn from(e: ErrorKind) -> Ev {
        Ev::V(Value::Err(e))
    }
}

type Key = (usize, CellAddr);

pub struct Evaluator<'a> {
    pub wb: &'a Workbook,
    asts: &'a HashMap<Key, Result<Arc<Expr>, String>>,
    computed: RefCell<HashMap<Key, Value>>,
    in_progress: RefCell<HashSet<Key>>,
    scopes: RefCell<Vec<Vec<(String, Ev)>>>,
    /// The cell being calculated (for ROW(), COLUMN() and relative references in names).
    pub cur: Cell<Key>,
    depth: Cell<usize>,
    /// Used extent of each sheet, to clip whole-column references.
    bounds: Vec<(u32, u32)>,
    pub now: f64,
    rng: Cell<u64>,
    pub circular: Cell<bool>,
}

const MAX_DEPTH: usize = 12_000;

impl<'a> Evaluator<'a> {
    pub fn new(wb: &'a Workbook, asts: &'a HashMap<Key, Result<Arc<Expr>, String>>) -> Self {
        let bounds = wb.sheets.iter().map(|s| s.used_bounds().unwrap_or((0, 0))).collect();
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(42);
        Evaluator {
            wb,
            asts,
            computed: RefCell::new(HashMap::new()),
            in_progress: RefCell::new(HashSet::new()),
            scopes: RefCell::new(vec![]),
            cur: Cell::new((0, CellAddr::default())),
            depth: Cell::new(0),
            bounds,
            now: crate::dates::now(),
            rng: Cell::new(seed | 1),
            circular: Cell::new(false),
        }
    }

    pub fn take_results(self) -> HashMap<Key, Value> {
        self.computed.into_inner()
    }

    /// A uniform random number in [0, 1).
    pub fn random(&self) -> f64 {
        // xorshift64*
        let mut x = self.rng.get();
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng.set(x);
        (x.wrapping_mul(0x2545F4914F6CDD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// The full (possibly array) result of a formula cell, computing it if needed.
    pub fn compute(&self, k: Key) -> Value {
        if let Some(v) = self.computed.borrow().get(&k) {
            return v.clone();
        }
        let Some(ast) = self.asts.get(&k) else {
            return self.wb.sheets.get(k.0).map(|s| s.value(k.1).to_value()).unwrap_or(Value::Err(ErrorKind::Ref));
        };
        if self.in_progress.borrow().contains(&k) {
            self.circular.set(true);
            return Value::Err(ErrorKind::Circ);
        }
        if self.depth.get() > MAX_DEPTH {
            return Value::Err(ErrorKind::Calc);
        }
        let v = match ast {
            Err(_) => Value::Err(ErrorKind::Name),
            Ok(ast) => {
                self.in_progress.borrow_mut().insert(k);
                self.depth.set(self.depth.get() + 1);
                let saved = self.cur.replace(k);
                let saved_scopes = std::mem::take(&mut *self.scopes.borrow_mut());
                let ev = self.eval(ast);
                let v = self.deref(ev);
                *self.scopes.borrow_mut() = saved_scopes;
                self.cur.set(saved);
                self.depth.set(self.depth.get() - 1);
                self.in_progress.borrow_mut().remove(&k);
                match v {
                    Value::Empty => Value::Num(0.0),
                    Value::Array(a) if a.rows == 0 || a.cols == 0 => Value::Err(ErrorKind::Calc),
                    v => v,
                }
            }
        };
        self.computed.borrow_mut().insert(k, v.clone());
        v
    }

    /// The value of one cell as seen by a reference to it.
    pub fn cell(&self, sheet: usize, a: CellAddr) -> Value {
        let k = (sheet, a);
        if self.asts.contains_key(&k) {
            return match self.compute(k) {
                Value::Array(arr) => arr.data.first().cloned().unwrap_or(Value::Empty),
                v => v,
            };
        }
        match self.wb.sheets.get(sheet) {
            Some(s) => s.value(a).to_value(),
            None => Value::Err(ErrorKind::Ref),
        }
    }

    pub fn range_array(&self, r: RangeRef) -> Array {
        let Some((mr, mc)) = self.bounds.get(r.sheet).copied() else {
            return Array::filled(1, 1, Value::Err(ErrorKind::Ref));
        };
        let mut range = r.range;
        // clip whole rows/columns to the used area
        if range.r2 == MAX_ROWS - 1 {
            range.r2 = mr.max(range.r1);
        }
        if range.c2 == MAX_COLS - 1 {
            range.c2 = mc.max(range.c1);
        }
        let rows = range.rows() as usize;
        let cols = range.cols() as usize;
        if rows.saturating_mul(cols) > 20_000_000 {
            return Array::filled(1, 1, Value::Err(ErrorKind::Num));
        }
        let mut data = Vec::with_capacity(rows * cols);
        for rr in range.r1..=range.r2 {
            for cc in range.c1..=range.c2 {
                data.push(self.cell(r.sheet, CellAddr::new(rr, cc)));
            }
        }
        Array::new(rows, cols, data)
    }

    /// Turns a reference into its value (a single cell's value or an array).
    pub fn deref(&self, ev: Ev) -> Value {
        match ev {
            Ev::V(v) => v,
            Ev::R(r) => {
                if r.range.is_single() {
                    self.cell(r.sheet, r.range.start())
                } else {
                    Value::Array(Rc::new(self.range_array(r)))
                }
            }
        }
    }

    pub fn value(&self, e: &Expr) -> Value {
        let ev = self.eval(e);
        self.deref(ev)
    }

    /// Evaluates to a single value (top-left of an array).
    pub fn scalar(&self, e: &Expr) -> Value {
        self.value(e).scalar()
    }

    pub fn num(&self, e: &Expr) -> VResult<f64> {
        self.scalar(e).to_num()
    }
    pub fn text(&self, e: &Expr) -> VResult<String> {
        self.scalar(e).to_text()
    }
    pub fn boolean(&self, e: &Expr) -> VResult<bool> {
        self.scalar(e).to_bool()
    }

    /// Evaluates an expression to an array (scalars become 1×1).
    pub fn array(&self, e: &Expr) -> Array {
        match self.value(e) {
            Value::Array(a) => (*a).clone(),
            v => Array::filled(1, 1, v),
        }
    }

    pub fn reference(&self, e: &Expr) -> Option<RangeRef> {
        match self.eval(e) {
            Ev::R(r) => Some(r),
            _ => None,
        }
    }

    fn resolve_sheet(&self, name: &Option<String>) -> Option<usize> {
        match name {
            None => Some(self.cur.get().0),
            Some(n) => self.wb.sheet_index(n),
        }
    }

    pub fn resolve_ref(&self, r: &RefTok) -> Ev {
        let Some(sheet) = self.resolve_sheet(&r.sheet) else {
            return Ev::V(Value::Err(ErrorKind::Ref));
        };
        if r.spill {
            let a = CellAddr::new(r.a.row.unwrap_or(0), r.a.col.unwrap_or(0));
            if let Some(range) = self.wb.sheets[sheet].spill_ranges.get(&a) {
                // compute the anchor first so the range is current
                let v = self.compute((sheet, a));
                if let Value::Array(arr) = &v {
                    let range = Range::new(a.row, a.col, a.row + arr.rows as u32 - 1, a.col + arr.cols as u32 - 1);
                    return Ev::R(RangeRef { sheet, range });
                }
                return Ev::R(RangeRef { sheet, range: *range });
            }
            let v = self.compute((sheet, a));
            if let Value::Array(arr) = &v {
                let range = Range::new(a.row, a.col, a.row + arr.rows as u32 - 1, a.col + arr.cols as u32 - 1);
                return Ev::R(RangeRef { sheet, range });
            }
            return Ev::R(RangeRef { sheet, range: Range::cell(a) });
        }
        let range = match (&r.a, &r.b) {
            (a, None) => Range::cell(CellAddr::new(a.row.unwrap(), a.col.unwrap())),
            (a, Some(b)) => {
                let r1 = a.row.unwrap_or(0);
                let r2 = b.row.unwrap_or(MAX_ROWS - 1);
                let c1 = a.col.unwrap_or(0);
                let c2 = b.col.unwrap_or(MAX_COLS - 1);
                if a.row.is_none() || b.row.is_none() {
                    Range::new(0, c1.min(c2), MAX_ROWS - 1, c1.max(c2))
                } else if a.col.is_none() || b.col.is_none() {
                    Range::new(r1.min(r2), 0, r1.max(r2), MAX_COLS - 1)
                } else {
                    Range::new(r1, c1, r2, c2)
                }
            }
        };
        Ev::R(RangeRef { sheet, range })
    }

    pub fn lookup_name(&self, name: &str) -> Option<Ev> {
        for scope in self.scopes.borrow().iter().rev() {
            if let Some((_, v)) = scope.iter().rev().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                return Some(v.clone());
            }
        }
        None
    }

    pub fn push_scope(&self, vars: Vec<(String, Ev)>) {
        self.scopes.borrow_mut().push(vars);
    }
    pub fn bind(&self, name: String, v: Ev) {
        let mut s = self.scopes.borrow_mut();
        if s.is_empty() {
            s.push(vec![]);
        }
        s.last_mut().unwrap().push((name, v));
    }
    pub fn pop_scope(&self) {
        self.scopes.borrow_mut().pop();
    }
    /// Everything currently bound, for closures.
    pub fn capture(&self) -> Vec<(String, Ev)> {
        self.scopes.borrow().iter().flatten().cloned().collect()
    }

    pub fn eval(&self, e: &Expr) -> Ev {
        match e {
            Expr::Num(n) => Value::Num(*n).into(),
            Expr::Str(s) => Value::text(s.as_str()).into(),
            Expr::Bool(b) => Value::Bool(*b).into(),
            Expr::Err(e) => Value::Err(*e).into(),
            Expr::Missing => Value::Empty.into(),
            Expr::Ref(r) => self.resolve_ref(r),
            Expr::Name(n) => {
                if let Some(v) = self.lookup_name(n) {
                    return v;
                }
                if let Some(dn) = self.wb.names.iter().find(|d| d.name.eq_ignore_ascii_case(n)) {
                    return match super::parser::parse(&dn.formula) {
                        Ok(ast) => {
                            let saved = self.cur.get();
                            let ev = self.eval(&ast);
                            self.cur.set(saved);
                            ev
                        }
                        Err(_) => ErrorKind::Name.into(),
                    };
                }
                ErrorKind::Name.into()
            }
            Expr::Neg(x) => {
                let v = self.value(x);
                map1(v, |v| v.to_num().map(|n| Value::num(-n)).unwrap_or_else(Value::Err)).into()
            }
            Expr::Pct(x) => {
                let v = self.value(x);
                map1(v, |v| v.to_num().map(|n| Value::num(n / 100.0)).unwrap_or_else(Value::Err)).into()
            }
            Expr::At(x) => self.value(x).scalar().into(),
            Expr::Bin(BinOp::Range, a, b) => {
                let (ra, rb) = (self.eval(a), self.eval(b));
                match (ra, rb) {
                    (Ev::R(x), Ev::R(y)) if x.sheet == y.sheet => Ev::R(RangeRef { sheet: x.sheet, range: x.range.union(&y.range) }),
                    _ => ErrorKind::Value.into(),
                }
            }
            Expr::Bin(op, a, b) => {
                let va = self.value(a);
                let vb = self.value(b);
                binary(*op, va, vb).into()
            }
            Expr::Call(name, args) => functions::call(self, name, args),
            Expr::Invoke(f, args) => {
                let fv = self.value(f);
                match fv {
                    Value::Lambda(l) => {
                        let vals: Vec<Ev> = args.iter().map(|a| self.eval(a)).collect();
                        self.invoke(&l, vals)
                    }
                    Value::Err(e) => e.into(),
                    _ => ErrorKind::Value.into(),
                }
            }
            Expr::Array(rows) => {
                let r = rows.len();
                let c = rows.first().map(|x| x.len()).unwrap_or(0);
                let data = rows.iter().flatten().map(|e| self.scalar(e)).collect();
                Value::from(Array::new(r, c, data)).into()
            }
        }
    }

    /// Calls a LAMBDA with already-evaluated arguments.
    pub fn invoke(&self, l: &Lambda, args: Vec<Ev>) -> Ev {
        if args.len() > l.params.len() {
            return ErrorKind::Value.into();
        }
        let mut frame = l.env.clone();
        for (i, p) in l.params.iter().enumerate() {
            let v = args.get(i).cloned().unwrap_or(Ev::V(Value::Empty));
            frame.push((p.clone(), v));
        }
        if self.depth.get() > MAX_DEPTH {
            return ErrorKind::Calc.into();
        }
        self.depth.set(self.depth.get() + 1);
        self.push_scope(frame);
        let r = self.eval(&l.body);
        let r = Ev::V(self.deref(r));
        self.pop_scope();
        self.depth.set(self.depth.get() - 1);
        r
    }

    pub fn invoke_values(&self, l: &Lambda, args: Vec<Value>) -> Value {
        let ev = self.invoke(l, args.into_iter().map(Ev::V).collect());
        self.deref(ev)
    }
}

/// Applies a scalar function to every element of an array value.
pub fn map1(v: Value, f: impl Fn(&Value) -> Value) -> Value {
    match v {
        Value::Array(a) => Value::from(Array::new(a.rows, a.cols, a.data.iter().map(&f).collect())),
        v => f(&v),
    }
}

/// Broadcasts a binary operation over arrays.
pub fn broadcast2(a: Value, b: Value, f: impl Fn(&Value, &Value) -> Value) -> Value {
    match (&a, &b) {
        (Value::Array(x), Value::Array(y)) => {
            let rows = x.rows.max(y.rows);
            let cols = x.cols.max(y.cols);
            let mut d = Vec::with_capacity(rows * cols);
            for r in 0..rows {
                for c in 0..cols {
                    d.push(f(&x.get_b(r, c), &y.get_b(r, c)));
                }
            }
            Value::from(Array::new(rows, cols, d))
        }
        (Value::Array(x), _) => Value::from(Array::new(x.rows, x.cols, x.data.iter().map(|v| f(v, &b)).collect())),
        (_, Value::Array(y)) => Value::from(Array::new(y.rows, y.cols, y.data.iter().map(|v| f(&a, v)).collect())),
        _ => f(&a, &b),
    }
}

pub fn binary(op: BinOp, a: Value, b: Value) -> Value {
    broadcast2(a, b, |x, y| scalar_op(op, x, y))
}

fn scalar_op(op: BinOp, a: &Value, b: &Value) -> Value {
    use BinOp::*;
    match op {
        Concat => match (a.to_text(), b.to_text()) {
            (Ok(x), Ok(y)) => Value::text(x + &y),
            (Err(e), _) | (_, Err(e)) => Value::Err(e),
        },
        Eq | Ne | Lt | Le | Gt | Ge => {
            if let Value::Err(e) = a {
                return Value::Err(*e);
            }
            if let Value::Err(e) = b {
                return Value::Err(*e);
            }
            let ord = a.compare(b);
            use std::cmp::Ordering::*;
            Value::Bool(match op {
                Eq => ord == Equal,
                Ne => ord != Equal,
                Lt => ord == Less,
                Le => ord != Greater,
                Gt => ord == Greater,
                _ => ord != Less,
            })
        }
        _ => {
            let x = match a.to_num() {
                Ok(v) => v,
                Err(e) => return Value::Err(e),
            };
            let y = match b.to_num() {
                Ok(v) => v,
                Err(e) => return Value::Err(e),
            };
            match op {
                Add => Value::num(x + y),
                Sub => Value::num(x - y),
                Mul => Value::num(x * y),
                Div => {
                    if y == 0.0 {
                        Value::Err(ErrorKind::Div0)
                    } else {
                        Value::num(x / y)
                    }
                }
                Pow => {
                    if x == 0.0 && y == 0.0 {
                        Value::Err(ErrorKind::Num)
                    } else if x == 0.0 && y < 0.0 {
                        Value::Err(ErrorKind::Div0)
                    } else {
                        Value::num(x.powf(y))
                    }
                }
                _ => unreachable!(),
            }
        }
    }
}
