//! Delimited text (CSV, TSV, semicolon-separated).

use crate::engine::address::CellAddr;
use crate::model::Workbook;

/// Guesses the delimiter from the first lines.
pub fn sniff(text: &str) -> char {
    let sample: String = text.lines().take(10).collect::<Vec<_>>().join("\n");
    let mut best = (',', 0usize);
    for d in [',', ';', '\t', '|'] {
        let counts: Vec<usize> = sample.lines().map(|l| split_line(l, d).len()).collect();
        let consistent = counts.windows(2).all(|w| w[0] == w[1]);
        let n = counts.first().copied().unwrap_or(0);
        if n > 1 && consistent && n > best.1 {
            best = (d, n);
        }
    }
    best.0
}

fn split_line(line: &str, d: char) -> Vec<String> {
    parse(line, d).into_iter().next().unwrap_or_default()
}

/// Parses delimited text into rows of fields (RFC 4180 quoting, embedded newlines).
pub fn parse(text: &str, d: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_q = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_q {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_q = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.is_empty() {
            in_q = true;
        } else if c == d {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            rows.push(std::mem::take(&mut row));
        } else {
            field.push(c);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

pub fn read(bytes: &[u8], delimiter: Option<char>) -> Workbook {
    let text = decode(bytes);
    let d = delimiter.unwrap_or_else(|| sniff(&text));
    let mut wb = Workbook::new();
    for (r, row) in parse(&text, d).into_iter().enumerate() {
        for (c, v) in row.into_iter().enumerate() {
            if !v.is_empty() {
                // formulas in CSV files are treated as text for safety
                let input = if v.starts_with('=') { format!("'{v}") } else { v };
                wb.set_input(0, CellAddr::new(r as u32, c as u32), &input);
            }
        }
    }
    wb
}

/// UTF-8 (with or without BOM), UTF-16 with BOM, or Windows-1252.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(b) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(b).into_owned();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let le = bytes[0] == 0xFF;
        let units: Vec<u16> = bytes[2..]
            .chunks(2)
            .filter(|c| c.len() == 2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        return String::from_utf16_lossy(&units);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

pub fn write(wb: &Workbook, sheet: usize, d: char) -> Vec<u8> {
    let s = &wb.sheets[sheet];
    let Some((mr, mc)) = s.used_bounds() else { return vec![] };
    let mut out = String::new();
    for r in 0..=mr {
        let fields: Vec<String> = (0..=mc)
            .map(|c| {
                let t = wb.display(sheet, CellAddr::new(r, c)).text;
                if t.contains(d) || t.contains('"') || t.contains('\n') || t.contains('\r') {
                    format!("\"{}\"", t.replace('"', "\"\""))
                } else {
                    t
                }
            })
            .collect();
        out.push_str(&fields.join(&d.to_string()));
        out.push_str("\r\n");
    }
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quoting() {
        let rows = parse("a,\"b,c\",\"say \"\"hi\"\"\"\n1,2,3\n", ',');
        assert_eq!(rows, vec![vec!["a", "b,c", "say \"hi\""], vec!["1", "2", "3"]]);
        assert_eq!(sniff("a;b;c\n1;2;3"), ';');
        let wb = read(b"x,y\n1,=2+2\n", None);
        assert_eq!(wb.sheets[0].value(CellAddr::new(1, 0)), crate::CellValue::Num(1.0));
        assert!(wb.sheets[0].cells[&CellAddr::new(1, 1)].formula.is_none());
        assert_eq!(String::from_utf8(write(&wb, 0, ',')).unwrap(), "x,y\r\n1,=2+2\r\n");
    }
}
