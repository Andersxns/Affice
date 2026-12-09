//! OpenDocument spreadsheets (.ods, .ots, flat .fods).

use crate::engine::address::{col_name, CellAddr, Range};
use crate::engine::parser::{lex, Tok};
use crate::engine::value::{CellValue, ErrorKind};
use crate::model::*;
use affice_core::package::{Package, PackageWriter};
use affice_core::units::parse_length_px;
use affice_core::xml::{self, Element, XmlWriter};
use affice_core::{Color, Error, Result};
use std::collections::HashMap;

/// Converts OpenFormula ("of:=SUM([.A1:.B2];[Sheet2.C3])") to Excel syntax ("SUM(A1:B2,Sheet2!C3)").
pub fn from_odf(f: &str) -> String {
    let f = f.trim();
    let f = f.strip_prefix("of:").or_else(|| f.strip_prefix("oooc:")).unwrap_or(f);
    let f = f.strip_prefix('=').unwrap_or(f);
    let mut out = String::new();
    let chars: Vec<char> = f.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            out.push(c);
            i += 1;
            while i < chars.len() {
                out.push(chars[i]);
                if chars[i] == '"' {
                    if chars.get(i + 1) == Some(&'"') {
                        out.push('"');
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        if c == '[' {
            let end = chars[i..].iter().position(|&x| x == ']').map(|p| i + p).unwrap_or(chars.len());
            let inner: String = chars[i + 1..end.min(chars.len())].iter().collect();
            out.push_str(&odf_ref(&inner));
            i = end + 1;
            continue;
        }
        out.push(if c == ';' { ',' } else { c });
        i += 1;
    }
    out
}

fn odf_ref(inner: &str) -> String {
    // "$Sheet1.A1:.B2", ".A1", "'My sheet'.A1:'My sheet'.B3"
    let parts: Vec<&str> = split_outside_quotes(inner, ':');
    let mut sheet: Option<String> = None;
    let mut cells = Vec::new();
    for p in parts {
        let p = p.trim();
        let (sh, cell) = match rfind_outside_quotes(p, '.') {
            Some(i) => (&p[..i], &p[i + 1..]),
            None => ("", p),
        };
        let sh = sh.trim_start_matches('$');
        if !sh.is_empty() && sheet.is_none() {
            let name = if sh.starts_with('\'') { sh[1..sh.len() - 1].replace("''", "'") } else { sh.to_string() };
            sheet = Some(name);
        }
        cells.push(cell.to_string());
    }
    let body = cells.join(":");
    match sheet {
        Some(s) => format!("{}!{}", crate::engine::address::quote_sheet(&s), body),
        None => body,
    }
}

fn split_outside_quotes(s: &str, d: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut in_q = false;
    let mut last = 0;
    for (i, c) in s.char_indices() {
        if c == '\'' {
            in_q = !in_q;
        } else if c == d && !in_q {
            out.push(&s[last..i]);
            last = i + 1;
        }
    }
    out.push(&s[last..]);
    out
}

fn rfind_outside_quotes(s: &str, d: char) -> Option<usize> {
    let mut in_q = false;
    let mut found = None;
    for (i, c) in s.char_indices() {
        if c == '\'' {
            in_q = !in_q;
        } else if c == d && !in_q {
            found = Some(i);
        }
    }
    found
}

/// Converts an Excel-syntax formula to OpenFormula.
pub fn to_odf(f: &str) -> String {
    let Ok(toks) = lex(f) else { return format!("of:={f}") };
    let mut out = String::from("of:=");
    let mut last = 0;
    for t in &toks {
        out.push_str(&f[last..t.start]);
        let text = &f[t.start..t.end];
        match &t.tok {
            Tok::Ref(r) => {
                let sheet =
                    r.sheet
                        .as_ref()
                        .map(|s| if s.chars().all(|c| c.is_alphanumeric() || c == '_') { s.clone() } else { format!("'{}'", s.replace('\'', "''")) });
                let a = r.a.text();
                let pre = match &sheet {
                    Some(s) => format!("${s}."),
                    None => ".".into(),
                };
                match &r.b {
                    Some(b) => out.push_str(&format!("[{pre}{a}:{pre}{}]", b.text())),
                    None => out.push_str(&format!("[{pre}{a}]")),
                }
            }
            Tok::Comma => out.push(';'),
            _ => out.push_str(text),
        }
        last = t.end;
    }
    out.push_str(&f[last..]);
    out
}

struct OdsStyles {
    cell: HashMap<String, Style>,
    col_w: HashMap<String, f32>,
    row_h: HashMap<String, f32>,
    data: HashMap<String, String>,
}

fn data_style_code(el: &Element) -> String {
    let mut s = String::new();
    let kind = el.local();
    for c in el.elements() {
        match c.local() {
            "number" | "scientific-number" => {
                let dec = c.attr("decimal-places").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                let grouping = c.attr("grouping") == Some("true");
                let min_int = c.attr("min-integer-digits").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1);
                let int = if grouping { "#,##0".to_string() } else { "0".repeat(min_int.max(1)) };
                s.push_str(&int);
                if dec > 0 {
                    s.push('.');
                    s.push_str(&"0".repeat(dec));
                }
                if c.local() == "scientific-number" {
                    s.push_str("E+00");
                }
            }
            "fraction" => s.push_str("# ?/?"),
            "text" => {
                let t = c.text();
                if t == "%" || kind == "percentage-style" && t.trim() == "%" {
                    s.push('%');
                } else if !t.is_empty() {
                    s.push('"');
                    s.push_str(&t.replace('"', ""));
                    s.push('"');
                }
            }
            "currency-symbol" => s.push_str(&c.text()),
            "year" => s.push_str(if c.attr("style") == Some("long") { "yyyy" } else { "yy" }),
            "month" => s.push_str(match (c.attr("textual") == Some("true"), c.attr("style") == Some("long")) {
                (true, true) => "mmmm",
                (true, false) => "mmm",
                (false, true) => "mm",
                _ => "m",
            }),
            "day" => s.push_str(if c.attr("style") == Some("long") { "dd" } else { "d" }),
            "day-of-week" => s.push_str(if c.attr("style") == Some("long") { "dddd" } else { "ddd" }),
            "hours" => s.push_str(if c.attr("style") == Some("long") { "hh" } else { "h" }),
            "minutes" => s.push_str("mm"),
            "seconds" => s.push_str("ss"),
            "am-pm" => s.push_str("AM/PM"),
            _ => {}
        }
    }
    if kind == "percentage-style" && !s.contains('%') {
        s.push('%');
    }
    if kind == "text-style" {
        return "@".into();
    }
    s.replace("\"\"", "")
}

fn read_styles(roots: &[&Element]) -> OdsStyles {
    let mut st = OdsStyles { cell: HashMap::new(), col_w: HashMap::new(), row_h: HashMap::new(), data: HashMap::new() };
    for root in roots {
        for container in root.elements().filter(|e| matches!(e.local(), "automatic-styles" | "styles")) {
            for e in container.elements() {
                if matches!(e.local(), "number-style" | "percentage-style" | "currency-style" | "date-style" | "time-style" | "text-style" | "boolean-style") {
                    if let Some(n) = e.attr("style:name") {
                        st.data.insert(n.to_string(), data_style_code(e));
                    }
                }
            }
        }
    }
    for root in roots {
        for container in root.elements().filter(|e| matches!(e.local(), "automatic-styles" | "styles")) {
            for e in container.children_named("style") {
                let Some(name) = e.attr("style:name") else { continue };
                match e.attr("style:family") {
                    Some("table-column") => {
                        if let Some(w) = e.child("table-column-properties").and_then(|p| p.attr("style:column-width")).and_then(parse_length_px) {
                            st.col_w.insert(name.into(), w.round());
                        }
                    }
                    Some("table-row") => {
                        if let Some(h) = e.child("table-row-properties").and_then(|p| p.attr("style:row-height")).and_then(parse_length_px) {
                            st.row_h.insert(name.into(), h.round());
                        }
                    }
                    Some("table-cell") => {
                        let mut s = e.attr("style:parent-style-name").and_then(|p| st.cell.get(p).cloned()).unwrap_or_default();
                        if let Some(t) = e.child("text-properties") {
                            if t.attr("fo:font-weight") == Some("bold") {
                                s.bold = true;
                            }
                            if t.attr("fo:font-style") == Some("italic") {
                                s.italic = true;
                            }
                            if t.attr("style:text-underline-style").is_some_and(|v| v != "none") {
                                s.underline = true;
                            }
                            if t.attr("style:text-line-through-style").is_some_and(|v| v != "none") {
                                s.strike = true;
                            }
                            if let Some(c) = t.attr("fo:color").and_then(Color::parse) {
                                s.color = Some(c).filter(|c| *c != Color::BLACK);
                            }
                            if let Some(sz) = t.attr("fo:font-size").and_then(|v| v.trim_end_matches("pt").parse::<f32>().ok()) {
                                s.size = Some(sz).filter(|x| (*x - DEFAULT_SIZE).abs() > 0.01);
                            }
                            if let Some(f) = t.attr("style:font-name").or(t.attr("fo:font-family")) {
                                s.font =
                                    Some(super::xlsx::map_font(f.trim_matches('\''))).filter(|f| f != DEFAULT_FONT && f != "Liberation Sans" && f != "Arial");
                            }
                        }
                        if let Some(p) = e.child("table-cell-properties") {
                            if let Some(c) = p.attr("fo:background-color").and_then(Color::parse) {
                                if c.a > 0 {
                                    s.fill = Some(c);
                                }
                            }
                            if p.attr("fo:wrap-option") == Some("wrap") {
                                s.wrap = true;
                            }
                            s.v_align = match p.attr("style:vertical-align") {
                                Some("top") => VAlign::Top,
                                Some("middle") => VAlign::Middle,
                                _ => s.v_align,
                            };
                            let parse_b = |v: Option<&str>| -> Option<Border> {
                                let v = v?;
                                if v == "none" {
                                    return None;
                                }
                                let parts: Vec<&str> = v.split_whitespace().collect();
                                let w = parts.first().and_then(|p| parse_length_px(p)).unwrap_or(1.0);
                                let style = if parts.contains(&"double") {
                                    BorderStyle::Double
                                } else if parts.contains(&"dashed") {
                                    BorderStyle::Dashed
                                } else if parts.contains(&"dotted") {
                                    BorderStyle::Dotted
                                } else if w >= 2.5 {
                                    BorderStyle::Thick
                                } else if w >= 1.5 {
                                    BorderStyle::Medium
                                } else {
                                    BorderStyle::Thin
                                };
                                let color = parts.iter().find_map(|p| Color::parse(p)).unwrap_or(Color::BLACK);
                                Some(Border { style, color })
                            };
                            if let Some(all) = p.attr("fo:border") {
                                let b = parse_b(Some(all));
                                s.borders = [b, b, b, b];
                            }
                            for (i, k) in ["fo:border-top", "fo:border-right", "fo:border-bottom", "fo:border-left"].iter().enumerate() {
                                if p.attr(k).is_some() {
                                    s.borders[i] = parse_b(p.attr(k));
                                }
                            }
                        }
                        if let Some(p) = e.child("paragraph-properties") {
                            s.h_align = match p.attr("fo:text-align") {
                                Some("center") => HAlign::Center,
                                Some("end") | Some("right") => HAlign::Right,
                                Some("start") | Some("left") => HAlign::Left,
                                _ => s.h_align,
                            };
                        }
                        if let Some(ds) = e.attr("style:data-style-name").and_then(|d| st.data.get(d)) {
                            if !ds.is_empty() && ds != "General" {
                                s.num_fmt = Some(ds.clone());
                            }
                        }
                        st.cell.insert(name.into(), s);
                    }
                    _ => {}
                }
            }
        }
    }
    st
}

pub fn read(bytes: &[u8]) -> Result<Workbook> {
    if bytes.starts_with(b"<?xml") || bytes.starts_with(b"<office") {
        let x = xml::parse(&String::from_utf8_lossy(bytes))?;
        return read_doc(&[&x], &x);
    }
    let pkg = Package::open(bytes)?;
    let content = pkg.xml("content.xml")?;
    let styles = pkg.xml("styles.xml").ok();
    let mut roots = vec![];
    if let Some(s) = &styles {
        roots.push(s);
    }
    roots.push(&content);
    read_doc(&roots, &content)
}

fn read_doc(style_roots: &[&Element], content: &Element) -> Result<Workbook> {
    let st = read_styles(style_roots);
    let sheet_root = content.find("spreadsheet").ok_or_else(|| Error::Format("not a spreadsheet".into()))?;
    let mut wb = Workbook::default();
    let mut style_ids: HashMap<String, u32> = HashMap::new();
    for t in sheet_root.children_named("table") {
        let mut sheet = Sheet::new(t.attr("table:name").unwrap_or("Sheet"));
        let mut col = 0u32;
        let mut col_default_style: HashMap<u32, String> = HashMap::new();
        let mut cols: Vec<&Element> = Vec::new();
        for e in t.elements() {
            match e.local() {
                "table-column" => cols.push(e),
                "table-columns" | "table-header-columns" | "table-column-group" => cols.extend(e.children_named("table-column")),
                _ => {}
            }
        }
        for c in cols {
            let rep = c.attr("table:number-columns-repeated").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1);
            let w = c.attr("table:style-name").and_then(|s| st.col_w.get(s)).copied();
            let hidden = c.attr("table:visibility") == Some("collapse");
            for _ in 0..rep.min(16384u32.saturating_sub(col)) {
                if rep < 1000 {
                    if let Some(w) = w {
                        if (w - DEFAULT_COL_W).abs() > 1.0 {
                            sheet.col_widths.insert(col, w);
                        }
                    }
                    if hidden {
                        sheet.hidden_cols.insert(col);
                    }
                    if let Some(ds) = c.attr("table:default-cell-style-name") {
                        if ds != "Default" {
                            col_default_style.insert(col, ds.to_string());
                        }
                    }
                }
                col += 1;
            }
        }
        let mut rows: Vec<&Element> = Vec::new();
        fn collect_rows<'a>(e: &'a Element, out: &mut Vec<&'a Element>) {
            for c in e.elements() {
                match c.local() {
                    "table-row" => out.push(c),
                    "table-rows" | "table-header-rows" | "table-row-group" => collect_rows(c, out),
                    _ => {}
                }
            }
        }
        collect_rows(t, &mut rows);
        let mut r = 0u32;
        for row in rows {
            let rep = row.attr("table:number-rows-repeated").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1);
            let has_content = row.elements().any(|c| c.attr("office:value-type").is_some() || c.attr("table:formula").is_some() || c.child("p").is_some());
            let reps = if has_content { rep.min(10_000) } else { rep.min(1) };
            for _ in 0..reps {
                if let Some(h) = row.attr("table:style-name").and_then(|s| st.row_h.get(s)) {
                    if (h - DEFAULT_ROW_H).abs() > 2.0 && rep < 1000 {
                        sheet.row_heights.insert(r, *h);
                    }
                }
                if row.attr("table:visibility") == Some("collapse") {
                    sheet.hidden_rows.insert(r);
                }
                let mut c = 0u32;
                for cell in row.elements().filter(|e| matches!(e.local(), "table-cell" | "covered-table-cell")) {
                    let crep = cell.attr("table:number-columns-repeated").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1);
                    let covered = cell.local() == "covered-table-cell";
                    let style_name = cell.attr("table:style-name").map(String::from).or_else(|| col_default_style.get(&c).cloned());
                    let value = cell_value(cell);
                    let formula = cell.attr("table:formula").map(from_odf);
                    let has_any = !value.is_empty() || formula.is_some();
                    for k in 0..crep.min(if has_any { 16384 } else { 256 }) {
                        if covered {
                            break;
                        }
                        let a = CellAddr::new(r, c + k);
                        let mut out = Cell { value: value.clone(), formula: formula.clone(), ..Default::default() };
                        if let Some(sn) = &style_name {
                            let id = match style_ids.get(sn) {
                                Some(i) => *i,
                                None => {
                                    let s = st.cell.get(sn).cloned().unwrap_or_default();
                                    let i = wb.intern_style(s);
                                    style_ids.insert(sn.clone(), i);
                                    i
                                }
                            };
                            if !has_any && crep > 64 {
                                // long runs of styled empty cells (whole rows) aren't worth keeping
                                break;
                            }
                            out.style = id;
                        }
                        if let Some(n) = cell.find("annotation") {
                            out.note = Some(n.children_named("p").map(|p| p.text()).collect::<Vec<_>>().join("\n"));
                        }
                        if let Some(href) = cell.find("a").and_then(|a| a.attr("xlink:href")) {
                            out.link = Some(href.to_string());
                        }
                        if !out.is_unused() {
                            sheet.cells.insert(a, out);
                        }
                    }
                    let cs = cell.attr("table:number-columns-spanned").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1);
                    let rs = cell.attr("table:number-rows-spanned").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1);
                    if cs > 1 || rs > 1 {
                        sheet.merges.push(Range::new(r, c, r + rs - 1, c + cs - 1));
                    }
                    c += crep;
                }
                r += 1;
            }
            if reps < rep {
                r += rep - reps;
            }
        }
        wb.sheets.push(sheet);
    }
    if let Some(ne) = sheet_root.child("named-expressions") {
        for n in ne.children_named("named-range") {
            if let (Some(name), Some(addr)) = (n.attr("table:name"), n.attr("table:cell-range-address")) {
                wb.names.push(DefinedName { name: name.into(), formula: odf_ref(addr).replace('$', "") });
            }
        }
    }
    if wb.sheets.is_empty() {
        wb.sheets.push(Sheet::new("Sheet1"));
    }
    crate::recalc(&mut wb);
    Ok(wb)
}

fn cell_value(c: &Element) -> CellValue {
    let text = || c.children_named("p").map(|p| p.text()).collect::<Vec<_>>().join("\n");
    match c.attr("office:value-type") {
        Some("float") | Some("percentage") | Some("currency") => c.attr_f64("office:value").map(CellValue::Num).unwrap_or_default(),
        Some("date") => c
            .attr("office:date-value")
            .and_then(|d| crate::numfmt::parse_number(&d.replace('T', " ").split('.').next().unwrap_or("").to_string()))
            .map(CellValue::Num)
            .unwrap_or_default(),
        Some("time") => c.attr("office:time-value").and_then(parse_duration).map(CellValue::Num).unwrap_or_default(),
        Some("boolean") => CellValue::Bool(c.attr("office:boolean-value") == Some("true")),
        Some("string") => CellValue::Text(c.attr("office:string-value").map(String::from).unwrap_or_else(text)),
        _ => {
            let t = text();
            if let Some(e) = ErrorKind::parse(&t) {
                CellValue::Err(e)
            } else if t.is_empty() {
                CellValue::Empty
            } else {
                CellValue::Text(t)
            }
        }
    }
}

/// "PT12H30M00S" → fraction of a day.
fn parse_duration(s: &str) -> Option<f64> {
    let s = s.strip_prefix("PT")?;
    let mut total = 0.0;
    let mut num = String::new();
    for c in s.chars() {
        match c {
            'H' => {
                total += num.parse::<f64>().ok()? * 3600.0;
                num.clear()
            }
            'M' => {
                total += num.parse::<f64>().ok()? * 60.0;
                num.clear()
            }
            'S' => {
                total += num.parse::<f64>().ok()?;
                num.clear()
            }
            c => num.push(c),
        }
    }
    Some(total / 86400.0)
}

// ------------------------------------------------------------------ write

fn data_style_xml(name: &str, code: &str) -> String {
    let mut w = String::new();
    let is_date = crate::numfmt::is_date_format(code);
    if is_date {
        w.push_str(&format!("<number:date-style style:name=\"{name}\">"));
        let mut rest = code.to_string();
        while !rest.is_empty() {
            let lower = rest.to_ascii_lowercase();
            let take = |n: usize, tag: &str| (n, tag.to_string());
            let (n, el) = if lower.starts_with("yyyy") {
                take(4, "<number:year number:style=\"long\"/>")
            } else if lower.starts_with("yy") {
                take(2, "<number:year/>")
            } else if lower.starts_with("mmmm") {
                take(4, "<number:month number:style=\"long\" number:textual=\"true\"/>")
            } else if lower.starts_with("mmm") {
                take(3, "<number:month number:textual=\"true\"/>")
            } else if lower.starts_with("mm") && w.contains("hours") {
                take(2, "<number:minutes number:style=\"long\"/>")
            } else if lower.starts_with("mm") {
                take(2, "<number:month number:style=\"long\"/>")
            } else if lower.starts_with('m') {
                take(1, if w.contains("hours") { "<number:minutes/>" } else { "<number:month/>" })
            } else if lower.starts_with("dddd") {
                take(4, "<number:day-of-week number:style=\"long\"/>")
            } else if lower.starts_with("ddd") {
                take(3, "<number:day-of-week/>")
            } else if lower.starts_with("dd") {
                take(2, "<number:day number:style=\"long\"/>")
            } else if lower.starts_with('d') {
                take(1, "<number:day/>")
            } else if lower.starts_with("hh") {
                take(2, "<number:hours number:style=\"long\"/>")
            } else if lower.starts_with('h') {
                take(1, "<number:hours/>")
            } else if lower.starts_with("ss") {
                take(2, "<number:seconds number:style=\"long\"/>")
            } else if lower.starts_with("am/pm") {
                take(5, "<number:am-pm/>")
            } else {
                let ch = rest.chars().next().unwrap();
                (ch.len_utf8(), if ch == '"' { String::new() } else { format!("<number:text>{}</number:text>", xml::escape(&ch.to_string())) })
            };
            w.push_str(&el);
            rest = rest[n..].to_string();
        }
        w.push_str("</number:date-style>");
        return w;
    }
    let first = code.split(';').next().unwrap_or(code);
    let pct = first.contains('%');
    let dec = first.split('.').nth(1).map(|d| d.chars().take_while(|c| *c == '0' || *c == '#').count()).unwrap_or(0);
    let grouping = first.contains(',');
    let prefix: String = first.chars().take_while(|c| !matches!(c, '0' | '#' | '?' | '.')).filter(|c| !matches!(c, '_' | '(' | '*' | ' ' | '"')).collect();
    let tag = if pct {
        "percentage-style"
    } else if !prefix.is_empty() {
        "currency-style"
    } else {
        "number-style"
    };
    w.push_str(&format!("<number:{tag} style:name=\"{name}\">"));
    if !prefix.is_empty() {
        w.push_str(&format!("<number:currency-symbol>{}</number:currency-symbol>", xml::escape(prefix.trim_start_matches('[').trim_start_matches('$'))));
    }
    w.push_str(&format!(
        "<number:number number:decimal-places=\"{dec}\" number:min-decimal-places=\"{dec}\" number:min-integer-digits=\"1\"{}/>",
        if grouping { " number:grouping=\"true\"" } else { "" }
    ));
    if pct {
        w.push_str("<number:text>%</number:text>");
    }
    w.push_str(&format!("</number:{tag}>"));
    w
}

fn cell_style_xml(name: &str, st: &Style, data: Option<&str>) -> String {
    let mut s = format!("<style:style style:name=\"{name}\" style:family=\"table-cell\" style:parent-style-name=\"Default\"");
    if let Some(d) = data {
        s.push_str(&format!(" style:data-style-name=\"{d}\""));
    }
    s.push('>');
    let mut cp = String::new();
    if let Some(f) = st.fill {
        cp.push_str(&format!(" fo:background-color=\"{}\"", f.hex()));
    }
    if st.wrap {
        cp.push_str(" fo:wrap-option=\"wrap\"");
    }
    match st.v_align {
        VAlign::Top => cp.push_str(" style:vertical-align=\"top\""),
        VAlign::Middle => cp.push_str(" style:vertical-align=\"middle\""),
        _ => {}
    }
    for (i, k) in ["fo:border-top", "fo:border-right", "fo:border-bottom", "fo:border-left"].iter().enumerate() {
        if let Some(b) = st.borders[i] {
            let kind = match b.style {
                BorderStyle::Double => "double",
                BorderStyle::Dashed => "dashed",
                BorderStyle::Dotted => "dotted",
                _ => "solid",
            };
            cp.push_str(&format!(" {k}=\"{}pt {kind} {}\"", b.width() * 0.75, b.color.hex()));
        }
    }
    if !cp.is_empty() {
        s.push_str(&format!("<style:table-cell-properties{cp}/>"));
    }
    let align = match st.h_align {
        HAlign::Left => Some("start"),
        HAlign::Center => Some("center"),
        HAlign::Right => Some("end"),
        HAlign::General => None,
    };
    if let Some(a) = align {
        s.push_str(&format!("<style:paragraph-properties fo:text-align=\"{a}\"/>"));
    }
    let mut tp = String::new();
    if st.bold {
        tp.push_str(" fo:font-weight=\"bold\"");
    }
    if st.italic {
        tp.push_str(" fo:font-style=\"italic\"");
    }
    if st.underline {
        tp.push_str(" style:text-underline-style=\"solid\" style:text-underline-width=\"auto\" style:text-underline-color=\"font-color\"");
    }
    if st.strike {
        tp.push_str(" style:text-line-through-style=\"solid\"");
    }
    if let Some(c) = st.color {
        tp.push_str(&format!(" fo:color=\"{}\"", c.hex()));
    }
    if let Some(sz) = st.size {
        tp.push_str(&format!(" fo:font-size=\"{sz}pt\""));
    }
    if let Some(f) = &st.font {
        tp.push_str(&format!(" fo:font-family=\"{}\"", xml::escape(f)));
    }
    if !tp.is_empty() {
        s.push_str(&format!("<style:text-properties{tp}/>"));
    }
    s.push_str("</style:style>");
    s
}

const NS: &[(&str, &str)] = &[
    ("xmlns:office", "urn:oasis:names:tc:opendocument:xmlns:office:1.0"),
    ("xmlns:style", "urn:oasis:names:tc:opendocument:xmlns:style:1.0"),
    ("xmlns:text", "urn:oasis:names:tc:opendocument:xmlns:text:1.0"),
    ("xmlns:table", "urn:oasis:names:tc:opendocument:xmlns:table:1.0"),
    ("xmlns:fo", "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0"),
    ("xmlns:number", "urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0"),
    ("xmlns:of", "urn:oasis:names:tc:opendocument:xmlns:of:1.2"),
    ("xmlns:xlink", "http://www.w3.org/1999/xlink"),
    ("xmlns:dc", "http://purl.org/dc/elements/1.1/"),
    ("xmlns:meta", "urn:oasis:names:tc:opendocument:xmlns:meta:1.0"),
    ("office:version", "1.3"),
];

pub fn write(wb: &Workbook) -> Result<Vec<u8>> {
    let mut w = XmlWriter::new();
    w.start("office:document-content", NS);
    w.start("office:automatic-styles", &[]);
    // data styles and cell styles
    let mut data_names: HashMap<String, String> = HashMap::new();
    let mut styles_xml = String::new();
    for (i, st) in wb.styles.iter().enumerate() {
        let data = match &st.num_fmt {
            Some(code) if code != "General" => {
                let n = data_names.len();
                let name = data_names.entry(code.clone()).or_insert_with(|| format!("N{}", n + 100)).clone();
                Some(name)
            }
            _ => None,
        };
        styles_xml.push_str(&cell_style_xml(&format!("ce{i}"), st, data.as_deref()));
    }
    for (code, name) in &data_names {
        w.raw(&data_style_xml(name, code));
    }
    w.raw(&styles_xml);
    // column and row size styles
    let mut widths: Vec<f32> = wb.sheets.iter().flat_map(|s| s.col_widths.values().copied()).collect();
    widths.push(DEFAULT_COL_W);
    widths.sort_by(|a, b| a.partial_cmp(b).unwrap());
    widths.dedup();
    for (i, wdt) in widths.iter().enumerate() {
        w.raw(&format!("<style:style style:name=\"co{i}\" style:family=\"table-column\"><style:table-column-properties fo:break-before=\"auto\" style:column-width=\"{}\"/></style:style>", affice_core::units::px_to_cm(*wdt)));
    }
    let mut heights: Vec<f32> = wb.sheets.iter().flat_map(|s| s.row_heights.values().copied()).collect();
    heights.push(DEFAULT_ROW_H);
    heights.sort_by(|a, b| a.partial_cmp(b).unwrap());
    heights.dedup();
    for (i, h) in heights.iter().enumerate() {
        w.raw(&format!("<style:style style:name=\"ro{i}\" style:family=\"table-row\"><style:table-row-properties style:row-height=\"{}\" style:use-optimal-row-height=\"false\" fo:break-before=\"auto\"/></style:style>", affice_core::units::px_to_cm(*h)));
    }
    w.end();
    w.start("office:body", &[]).start("office:spreadsheet", &[]);
    for s in &wb.sheets {
        w.start("table:table", &[("table:name", &s.name)]);
        let (mut mr, mut mc) = s.used_bounds().unwrap_or((0, 0));
        for m in &s.merges {
            mr = mr.max(m.r2);
            mc = mc.max(m.c2);
        }
        let max_c = mc.max(s.col_widths.keys().last().copied().unwrap_or(0));
        for c in 0..=max_c {
            let wd = s.col_widths.get(&c).copied().unwrap_or(DEFAULT_COL_W);
            let i = widths.iter().position(|x| *x == wd).unwrap_or(0);
            w.start("table:table-column", &[("table:style-name", &format!("co{i}"))]);
            if s.hidden_cols.contains(&c) {
                w.attr("table:visibility", "collapse");
            }
            w.end();
        }
        let max_r = mr.max(s.row_heights.keys().last().copied().unwrap_or(0));
        let covered: std::collections::HashSet<CellAddr> = s.merges.iter().flat_map(|m| m.cells().filter(move |a| *a != m.start())).collect();
        for r in 0..=max_r {
            let h = s.row_heights.get(&r).copied().unwrap_or(DEFAULT_ROW_H);
            let hi = heights.iter().position(|x| *x == h).unwrap_or(0);
            w.start("table:table-row", &[("table:style-name", &format!("ro{hi}"))]);
            if s.hidden_rows.contains(&r) {
                w.attr("table:visibility", "collapse");
            }
            let mut c = 0;
            while c <= max_c {
                let a = CellAddr::new(r, c);
                if covered.contains(&a) {
                    w.empty("table:covered-table-cell", &[]);
                    c += 1;
                    continue;
                }
                let blank = Cell::default();
                let starts_merge = s.merges.iter().any(|m| m.start() == a);
                let cell = s.cells.get(&a).or(if starts_merge { Some(&blank) } else { None });
                let Some(cell) = cell else {
                    // run of empty cells
                    let mut k = 1;
                    while c + k <= max_c
                        && !s.cells.contains_key(&CellAddr::new(r, c + k))
                        && !covered.contains(&CellAddr::new(r, c + k))
                        && !s.merges.iter().any(|m| m.start() == CellAddr::new(r, c + k))
                    {
                        k += 1;
                    }
                    if k > 1 {
                        w.empty("table:table-cell", &[("table:number-columns-repeated", &k.to_string())]);
                    } else {
                        w.empty("table:table-cell", &[]);
                    }
                    c += k;
                    continue;
                };
                w.start("table:table-cell", &[]);
                if cell.style != 0 {
                    w.attr("table:style-name", &format!("ce{}", cell.style));
                }
                if let Some(f) = &cell.formula {
                    w.attr("table:formula", &to_odf(f));
                }
                if let Some(m) = s.merges.iter().find(|m| m.start() == a) {
                    w.attr("table:number-columns-spanned", &m.cols().to_string());
                    w.attr("table:number-rows-spanned", &m.rows().to_string());
                }
                let shown = wb.display(wb.sheets.iter().position(|x| std::ptr::eq(x, s)).unwrap_or(0), a).text;
                match &cell.value {
                    CellValue::Num(n) => {
                        let fmt = wb.style(cell.style).num_fmt();
                        if crate::numfmt::is_date_format(fmt) && *n >= 1.0 {
                            let iso = crate::numfmt::format(&crate::Value::Num(*n), "yyyy-mm-dd\"T\"hh:mm:ss").text;
                            w.attr("office:value-type", "date").attr("office:date-value", &iso);
                        } else if fmt.contains('%') {
                            w.attr("office:value-type", "percentage").attr("office:value", &n.to_string());
                        } else {
                            w.attr("office:value-type", "float").attr("office:value", &n.to_string());
                        }
                    }
                    CellValue::Bool(b) => {
                        w.attr("office:value-type", "boolean").attr("office:boolean-value", if *b { "true" } else { "false" });
                    }
                    CellValue::Text(_) => {
                        w.attr("office:value-type", "string");
                    }
                    CellValue::Err(_) => {
                        w.attr("office:value-type", "string").attr("office:string-value", "");
                    }
                    CellValue::Empty => {}
                }
                if let Some(n) = &cell.note {
                    w.start("office:annotation", &[]);
                    for line in n.lines() {
                        w.elem("text:p", &[], line);
                    }
                    w.end();
                }
                if !cell.value.is_empty() {
                    w.start("text:p", &[]);
                    match &cell.link {
                        Some(l) => {
                            w.elem("text:a", &[("xlink:href", l), ("xlink:type", "simple")], &shown);
                        }
                        None => {
                            w.text(&shown);
                        }
                    }
                    w.end();
                }
                w.end();
                c += 1;
            }
            w.end();
        }
        w.end();
    }
    if !wb.names.is_empty() {
        w.start("table:named-expressions", &[]);
        for n in &wb.names {
            let odf = to_odf(&n.formula);
            let inner = odf.trim_start_matches("of:=").trim_start_matches('[').trim_end_matches(']').to_string();
            let base = format!("${}.$A$1", wb.sheets.first().map(|s| s.name.as_str()).unwrap_or("Sheet1"));
            w.empty("table:named-range", &[("table:name", &n.name), ("table:base-cell-address", &base), ("table:cell-range-address", &inner)]);
        }
        w.end();
    }
    w.end().end();
    let content = w.finish();

    let mut pkg = PackageWriter::new();
    pkg.add_stored("mimetype", b"application/vnd.oasis.opendocument.spreadsheet")?;
    pkg.add("META-INF/manifest.xml", br#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="meta.xml" manifest:media-type="text/xml"/></manifest:manifest>"#)?;
    pkg.add("content.xml", content.as_bytes())?;
    let styles = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-styles {}><office:styles><style:style style:name=\"Default\" style:family=\"table-cell\"><style:text-properties style:font-name=\"Carlito\" fo:font-family=\"Carlito\" fo:font-size=\"11pt\"/></style:style></office:styles></office:document-styles>",
        NS.iter().map(|(k, v)| format!("{k}=\"{v}\"")).collect::<Vec<_>>().join(" ")
    );
    pkg.add("styles.xml", styles.as_bytes())?;
    pkg.add("meta.xml", format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-meta {}><office:meta><meta:generator>Affice</meta:generator></office:meta></office:document-meta>", NS.iter().map(|(k, v)| format!("{k}=\"{v}\"")).collect::<Vec<_>>().join(" ")).as_bytes())?;
    pkg.finish()
}

#[allow(dead_code)]
fn _col(c: u32) -> String {
    col_name(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formulas() {
        assert_eq!(from_odf("of:=SUM([.A1:.B2];[$Sheet2.C3])"), "SUM(A1:B2,Sheet2!C3)");
        assert_eq!(from_odf("of:=[$'My sheet'.A1]&\";\""), "'My sheet'!A1&\";\"");
        assert_eq!(to_odf("SUM(A1:B2,Sheet2!C3)"), "of:=SUM([.A1:.B2];[$Sheet2.C3])");
    }
    #[test]
    fn roundtrip() {
        let mut wb = Workbook::new();
        wb.set_input(0, CellAddr::new(0, 0), "Hello");
        wb.set_input(0, CellAddr::new(1, 0), "2024-03-05");
        wb.set_input(0, CellAddr::new(2, 0), "42");
        wb.set_input(0, CellAddr::new(3, 0), "=A3*2");
        crate::ops::apply_style(&mut wb, 0, Range::cell(CellAddr::new(0, 0)), |s| s.bold = true);
        wb.sheets[0].merges.push(Range::new(5, 0, 6, 1));
        crate::recalc(&mut wb);
        let back = read(&write(&wb).unwrap()).unwrap();
        let s = &back.sheets[0];
        assert_eq!(s.value(CellAddr::new(0, 0)), CellValue::Text("Hello".into()));
        assert_eq!(s.value(CellAddr::new(1, 0)), CellValue::Num(45356.0));
        assert_eq!(s.value(CellAddr::new(3, 0)), CellValue::Num(84.0));
        assert_eq!(s.cells[&CellAddr::new(3, 0)].formula.as_deref(), Some("A3*2"));
        assert!(back.cell_style(0, CellAddr::new(0, 0)).bold);
        assert!(crate::numfmt::is_date_format(back.cell_style(0, CellAddr::new(1, 0)).num_fmt()));
        assert_eq!(s.merges, vec![Range::new(5, 0, 6, 1)]);
    }
}
