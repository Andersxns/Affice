//! Runtime values of the formula engine.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ErrorKind {
    Null,
    Div0,
    Value,
    Ref,
    Name,
    Num,
    NA,
    Spill,
    Calc,
    Circ,
}

impl ErrorKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ErrorKind::Null => "#NULL!",
            ErrorKind::Div0 => "#DIV/0!",
            ErrorKind::Value => "#VALUE!",
            ErrorKind::Ref => "#REF!",
            ErrorKind::Name => "#NAME?",
            ErrorKind::Num => "#NUM!",
            ErrorKind::NA => "#N/A",
            ErrorKind::Spill => "#SPILL!",
            ErrorKind::Calc => "#CALC!",
            ErrorKind::Circ => "#CIRC!",
        }
    }
    pub fn parse(s: &str) -> Option<ErrorKind> {
        Some(match s.to_ascii_uppercase().as_str() {
            "#NULL!" => ErrorKind::Null,
            "#DIV/0!" => ErrorKind::Div0,
            "#VALUE!" => ErrorKind::Value,
            "#REF!" => ErrorKind::Ref,
            "#NAME?" => ErrorKind::Name,
            "#NUM!" => ErrorKind::Num,
            "#N/A" => ErrorKind::NA,
            "#SPILL!" => ErrorKind::Spill,
            "#CALC!" => ErrorKind::Calc,
            "#CIRC!" => ErrorKind::Circ,
            _ => return None,
        })
    }
    /// ERROR.TYPE number.
    pub fn code(&self) -> f64 {
        match self {
            ErrorKind::Null => 1.0,
            ErrorKind::Div0 => 2.0,
            ErrorKind::Value => 3.0,
            ErrorKind::Ref => 4.0,
            ErrorKind::Name => 5.0,
            ErrorKind::Num => 6.0,
            ErrorKind::NA => 7.0,
            ErrorKind::Spill => 9.0,
            ErrorKind::Calc => 14.0,
            ErrorKind::Circ => 4.0,
        }
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A 2-D block of values (row-major).
#[derive(Clone, Debug, PartialEq)]
pub struct Array {
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<Value>,
}

impl Array {
    pub fn new(rows: usize, cols: usize, data: Vec<Value>) -> Array {
        debug_assert_eq!(rows * cols, data.len());
        Array { rows, cols, data }
    }
    pub fn filled(rows: usize, cols: usize, v: Value) -> Array {
        Array { rows, cols, data: vec![v; rows * cols] }
    }
    pub fn column(data: Vec<Value>) -> Array {
        Array { rows: data.len(), cols: 1, data }
    }
    pub fn row(data: Vec<Value>) -> Array {
        Array { rows: 1, cols: data.len(), data }
    }
    pub fn get(&self, r: usize, c: usize) -> &Value {
        &self.data[r * self.cols + c]
    }
    /// Broadcasting read: a 1-wide/1-tall array repeats; outside the array is #N/A.
    pub fn get_b(&self, r: usize, c: usize) -> Value {
        let rr = if self.rows == 1 { 0 } else { r };
        let cc = if self.cols == 1 { 0 } else { c };
        if rr < self.rows && cc < self.cols {
            self.data[rr * self.cols + cc].clone()
        } else {
            Value::Err(ErrorKind::NA)
        }
    }
    pub fn row_vec(&self, r: usize) -> Vec<Value> {
        self.data[r * self.cols..(r + 1) * self.cols].to_vec()
    }
    pub fn col_vec(&self, c: usize) -> Vec<Value> {
        (0..self.rows).map(|r| self.get(r, c).clone()).collect()
    }
    pub fn transpose(&self) -> Array {
        let mut d = Vec::with_capacity(self.data.len());
        for c in 0..self.cols {
            for r in 0..self.rows {
                d.push(self.get(r, c).clone());
            }
        }
        Array::new(self.cols, self.rows, d)
    }
}

/// A user-defined function made with LAMBDA.
#[derive(Debug)]
pub struct Lambda {
    pub params: Vec<String>,
    pub body: Rc<super::parser::Expr>,
    pub env: Vec<(String, super::eval::Ev)>,
}

#[derive(Clone, Debug, Default)]
pub enum Value {
    #[default]
    Empty,
    Num(f64),
    Text(Rc<str>),
    Bool(bool),
    Err(ErrorKind),
    Array(Rc<Array>),
    Lambda(Rc<Lambda>),
}

impl PartialEq for Value {
    fn eq(&self, o: &Value) -> bool {
        match (self, o) {
            (Value::Empty, Value::Empty) => true,
            (Value::Num(a), Value::Num(b)) => a == b,
            (Value::Text(a), Value::Text(b)) => a == b,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Err(a), Value::Err(b)) => a == b,
            (Value::Array(a), Value::Array(b)) => a == b,
            (Value::Lambda(a), Value::Lambda(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl From<f64> for Value {
    fn from(n: f64) -> Value {
        Value::num(n)
    }
}
impl From<bool> for Value {
    fn from(b: bool) -> Value {
        Value::Bool(b)
    }
}
impl From<&str> for Value {
    fn from(s: &str) -> Value {
        Value::Text(s.into())
    }
}
impl From<String> for Value {
    fn from(s: String) -> Value {
        Value::Text(s.into())
    }
}
impl From<ErrorKind> for Value {
    fn from(e: ErrorKind) -> Value {
        Value::Err(e)
    }
}
impl From<Array> for Value {
    fn from(a: Array) -> Value {
        if a.rows == 1 && a.cols == 1 {
            a.data.into_iter().next().unwrap()
        } else {
            Value::Array(Rc::new(a))
        }
    }
}

pub type VResult<T> = Result<T, ErrorKind>;

impl Value {
    /// A number, turning NaN and infinities into #NUM!.
    pub fn num(n: f64) -> Value {
        if n.is_finite() {
            Value::Num(if n == 0.0 { 0.0 } else { n })
        } else {
            Value::Err(ErrorKind::Num)
        }
    }
    pub fn text(s: impl Into<Rc<str>>) -> Value {
        Value::Text(s.into())
    }
    pub fn is_err(&self) -> bool {
        matches!(self, Value::Err(_))
    }
    pub fn is_empty(&self) -> bool {
        matches!(self, Value::Empty)
    }
    pub fn err(&self) -> Option<ErrorKind> {
        if let Value::Err(e) = self {
            Some(*e)
        } else {
            None
        }
    }

    /// Top-left value of an array, or the value itself.
    pub fn scalar(&self) -> Value {
        match self {
            Value::Array(a) => a.data.first().cloned().unwrap_or(Value::Empty),
            v => v.clone(),
        }
    }

    /// Coerces to a number as an operator would (`"3"` → 3, TRUE → 1, empty → 0).
    pub fn to_num(&self) -> VResult<f64> {
        match self {
            Value::Empty => Ok(0.0),
            Value::Num(n) => Ok(*n),
            Value::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
            Value::Text(t) => crate::numfmt::parse_number(t).ok_or(ErrorKind::Value),
            Value::Err(e) => Err(*e),
            Value::Array(_) => self.scalar().to_num(),
            Value::Lambda(_) => Err(ErrorKind::Calc),
        }
    }

    pub fn to_int(&self) -> VResult<i64> {
        Ok(self.to_num()?.trunc() as i64)
    }

    /// Coerces to text as `&` would.
    pub fn to_text(&self) -> VResult<String> {
        match self {
            Value::Empty => Ok(String::new()),
            Value::Num(n) => Ok(format_general(*n)),
            Value::Bool(b) => Ok(if *b { "TRUE" } else { "FALSE" }.into()),
            Value::Text(t) => Ok(t.to_string()),
            Value::Err(e) => Err(*e),
            Value::Array(_) => self.scalar().to_text(),
            Value::Lambda(_) => Err(ErrorKind::Calc),
        }
    }

    pub fn to_bool(&self) -> VResult<bool> {
        match self {
            Value::Empty => Ok(false),
            Value::Num(n) => Ok(*n != 0.0),
            Value::Bool(b) => Ok(*b),
            Value::Text(t) => match t.to_ascii_uppercase().as_str() {
                "TRUE" => Ok(true),
                "FALSE" => Ok(false),
                _ => Err(ErrorKind::Value),
            },
            Value::Err(e) => Err(*e),
            Value::Array(_) => self.scalar().to_bool(),
            Value::Lambda(_) => Err(ErrorKind::Calc),
        }
    }

    /// The text shown for the value with the General format.
    pub fn display(&self) -> String {
        match self {
            Value::Err(e) => e.as_str().into(),
            Value::Array(_) => self.scalar().display(),
            Value::Lambda(_) => "#CALC!".into(),
            v => v.to_text().unwrap_or_default(),
        }
    }

    /// Excel's type rank used to sort and compare mixed values: numbers < text < logical.
    fn rank(&self) -> u8 {
        match self {
            Value::Num(_) | Value::Empty => 1,
            Value::Text(_) => 2,
            Value::Bool(_) => 3,
            Value::Err(_) => 4,
            _ => 5,
        }
    }

    /// Comparison used by `=`, `<`, MATCH, SORT: case-insensitive for text, empty equals 0 / "".
    pub fn compare(&self, o: &Value) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        match (self, o) {
            (Value::Empty, Value::Empty) => Ordering::Equal,
            (Value::Empty, Value::Text(t)) => "".cmp(&t.to_lowercase().as_str()),
            (Value::Text(t), Value::Empty) => t.to_lowercase().as_str().cmp(""),
            (Value::Empty, Value::Bool(b)) => false.cmp(b),
            (Value::Bool(b), Value::Empty) => b.cmp(&false),
            (Value::Num(a), Value::Empty) => a.partial_cmp(&0.0).unwrap_or(Ordering::Equal),
            (Value::Empty, Value::Num(b)) => 0.0.partial_cmp(b).unwrap_or(Ordering::Equal),
            (Value::Num(a), Value::Num(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
            (Value::Text(a), Value::Text(b)) => compare_text(a, b),
            (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
            (a, b) => a.rank().cmp(&b.rank()),
        }
    }
}

pub fn compare_text(a: &str, b: &str) -> std::cmp::Ordering {
    let la = a.to_lowercase();
    let lb = b.to_lowercase();
    la.cmp(&lb)
}

/// Formats a number like Excel's General format (up to 11 significant characters).
pub fn format_general(n: f64) -> String {
    if n == 0.0 {
        return "0".into();
    }
    if !n.is_finite() {
        return "#NUM!".into();
    }
    let a = n.abs();
    if (1e-9..1e11).contains(&a) {
        // up to 10 significant digits, no trailing zeros
        let digits_before = if a >= 1.0 { (a.log10().floor() as i32 + 1).max(1) } else { 1 };
        let decimals = (10 - digits_before).clamp(0, 15) as usize;
        let mut s = format!("{:.*}", decimals, n);
        if s.contains('.') {
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
        }
        if s == "-0" {
            s = "0".into();
        }
        if s.trim_start_matches('-').len() <= 11 || a >= 1.0 {
            return s;
        }
    }
    // scientific
    let s = format!("{:.5E}", n);
    let (mant, exp) = s.split_once('E').unwrap();
    let mut mant = mant.to_string();
    if mant.contains('.') {
        while mant.ends_with('0') {
            mant.pop();
        }
        if mant.ends_with('.') {
            mant.pop();
        }
    }
    let e: i32 = exp.parse().unwrap_or(0);
    format!("{}E{}{:02}", mant, if e < 0 { '-' } else { '+' }, e.abs())
}

/// Stored (serialisable) form of a cell value.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CellValue {
    #[default]
    Empty,
    Num(f64),
    Bool(bool),
    Text(String),
    Err(ErrorKind),
}

impl CellValue {
    pub fn to_value(&self) -> Value {
        match self {
            CellValue::Empty => Value::Empty,
            CellValue::Num(n) => Value::Num(*n),
            CellValue::Bool(b) => Value::Bool(*b),
            CellValue::Text(t) => Value::Text(t.as_str().into()),
            CellValue::Err(e) => Value::Err(*e),
        }
    }
    pub fn from_value(v: &Value) -> CellValue {
        match v.scalar() {
            Value::Empty => CellValue::Empty,
            Value::Num(n) => CellValue::Num(n),
            Value::Bool(b) => CellValue::Bool(b),
            Value::Text(t) => CellValue::Text(t.to_string()),
            Value::Err(e) => CellValue::Err(e),
            Value::Array(_) => CellValue::Empty,
            Value::Lambda(_) => CellValue::Err(ErrorKind::Calc),
        }
    }
    pub fn is_empty(&self) -> bool {
        matches!(self, CellValue::Empty)
    }
    pub fn as_num(&self) -> Option<f64> {
        if let CellValue::Num(n) = self {
            Some(*n)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn general() {
        assert_eq!(format_general(1.0 / 3.0), "0.333333333");
        assert_eq!(format_general(1234.5), "1234.5");
        assert_eq!(format_general(0.1 + 0.2), "0.3");
        assert_eq!(format_general(1e20), "1E+20");
        assert_eq!(format_general(-42.0), "-42");
        assert_eq!(format_general(123456789012.0), "1.23457E+11");
    }
}
