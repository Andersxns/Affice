//! A1-style cell addresses and ranges. Rows and columns are 0-based internally.

use serde::{Deserialize, Serialize};

pub const MAX_ROWS: u32 = 1_048_576;
pub const MAX_COLS: u32 = 16_384;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub struct CellAddr {
    pub row: u32,
    pub col: u32,
}

impl CellAddr {
    pub const fn new(row: u32, col: u32) -> Self {
        CellAddr { row, col }
    }
    pub fn a1(&self) -> String {
        format!("{}{}", col_name(self.col), self.row + 1)
    }
    pub fn parse(s: &str) -> Option<CellAddr> {
        let s = s.trim().replace('$', "");
        let split = s.find(|c: char| c.is_ascii_digit())?;
        let col = parse_col(&s[..split])?;
        let row: u32 = s[split..].parse().ok()?;
        if row == 0 || row > MAX_ROWS {
            return None;
        }
        Some(CellAddr { row: row - 1, col })
    }
}

/// An inclusive rectangle of cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Range {
    pub r1: u32,
    pub c1: u32,
    pub r2: u32,
    pub c2: u32,
}

impl Range {
    pub fn new(r1: u32, c1: u32, r2: u32, c2: u32) -> Range {
        Range { r1: r1.min(r2), c1: c1.min(c2), r2: r1.max(r2), c2: c1.max(c2) }
    }
    pub fn cell(a: CellAddr) -> Range {
        Range { r1: a.row, c1: a.col, r2: a.row, c2: a.col }
    }
    pub fn from_corners(a: CellAddr, b: CellAddr) -> Range {
        Range::new(a.row, a.col, b.row, b.col)
    }
    pub fn rows(&self) -> u32 {
        self.r2 - self.r1 + 1
    }
    pub fn cols(&self) -> u32 {
        self.c2 - self.c1 + 1
    }
    pub fn contains(&self, a: CellAddr) -> bool {
        a.row >= self.r1 && a.row <= self.r2 && a.col >= self.c1 && a.col <= self.c2
    }
    pub fn intersects(&self, o: &Range) -> bool {
        self.r1 <= o.r2 && o.r1 <= self.r2 && self.c1 <= o.c2 && o.c1 <= self.c2
    }
    pub fn union(&self, o: &Range) -> Range {
        Range { r1: self.r1.min(o.r1), c1: self.c1.min(o.c1), r2: self.r2.max(o.r2), c2: self.c2.max(o.c2) }
    }
    pub fn is_single(&self) -> bool {
        self.r1 == self.r2 && self.c1 == self.c2
    }
    pub fn start(&self) -> CellAddr {
        CellAddr::new(self.r1, self.c1)
    }
    pub fn cells(&self) -> impl Iterator<Item = CellAddr> + '_ {
        (self.r1..=self.r2).flat_map(move |r| (self.c1..=self.c2).map(move |c| CellAddr::new(r, c)))
    }
    pub fn a1(&self) -> String {
        if self.is_single() {
            self.start().a1()
        } else if self.r1 == 0 && self.r2 == MAX_ROWS - 1 {
            format!("{}:{}", col_name(self.c1), col_name(self.c2))
        } else if self.c1 == 0 && self.c2 == MAX_COLS - 1 {
            format!("{}:{}", self.r1 + 1, self.r2 + 1)
        } else {
            format!("{}:{}", self.start().a1(), CellAddr::new(self.r2, self.c2).a1())
        }
    }
    pub fn abs_a1(&self) -> String {
        let a = |r: u32, c: u32| format!("${}${}", col_name(c), r + 1);
        if self.is_single() {
            a(self.r1, self.c1)
        } else {
            format!("{}:{}", a(self.r1, self.c1), a(self.r2, self.c2))
        }
    }
    /// Parses "A1", "A1:B5", "A:C", "2:4" (no sheet prefix).
    pub fn parse(s: &str) -> Option<Range> {
        let s = s.trim().replace('$', "");
        let (a, b) = match s.split_once(':') {
            Some((a, b)) => (a.to_string(), b.to_string()),
            None => (s.clone(), s.clone()),
        };
        if let (Some(x), Some(y)) = (CellAddr::parse(&a), CellAddr::parse(&b)) {
            return Some(Range::from_corners(x, y));
        }
        if let (Some(x), Some(y)) = (parse_col(&a), parse_col(&b)) {
            return Some(Range::new(0, x, MAX_ROWS - 1, y));
        }
        if let (Ok(x), Ok(y)) = (a.parse::<u32>(), b.parse::<u32>()) {
            if x >= 1 && y >= 1 {
                return Some(Range::new(x - 1, 0, y - 1, MAX_COLS - 1));
            }
        }
        None
    }
}

pub fn col_name(mut c: u32) -> String {
    let mut s = Vec::new();
    c += 1;
    while c > 0 {
        let rem = (c - 1) % 26;
        s.push(b'A' + rem as u8);
        c = (c - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap()
}

pub fn parse_col(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 3 || !s.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let mut n: u32 = 0;
    for ch in s.chars() {
        n = n * 26 + (ch.to_ascii_uppercase() as u32 - 'A' as u32 + 1);
    }
    if n == 0 || n > MAX_COLS {
        return None;
    }
    Some(n - 1)
}

/// Quotes a sheet name for use in a formula when needed.
pub fn quote_sheet(name: &str) -> String {
    let plain = !name.is_empty()
        && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        && !name.chars().next().unwrap().is_ascii_digit()
        && CellAddr::parse(name).is_none();
    if plain {
        name.to_string()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cols() {
        assert_eq!(col_name(0), "A");
        assert_eq!(col_name(25), "Z");
        assert_eq!(col_name(26), "AA");
        assert_eq!(col_name(16383), "XFD");
        assert_eq!(parse_col("xfd"), Some(16383));
        assert_eq!(CellAddr::parse("$B$12"), Some(CellAddr::new(11, 1)));
        assert_eq!(Range::parse("B2:A1").unwrap(), Range::new(0, 0, 1, 1));
        assert_eq!(Range::parse("C:D").unwrap().a1(), "C:D");
        assert_eq!(quote_sheet("My Sheet"), "'My Sheet'");
    }
}
