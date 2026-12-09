//! Opening and saving workbooks in every supported format.

pub mod csv;
pub mod formula_names;
pub mod ods;
pub mod xlsx;

use crate::engine::address::CellAddr;
use crate::model::Workbook;
use affice_core::{Error, Result};

/// Reads a workbook, choosing the format from the file extension (and the content when unsure).
pub fn open(bytes: &[u8], ext: &str) -> Result<Workbook> {
    let ext = ext.to_ascii_lowercase();
    match ext.as_str() {
        "xlsx" | "xlsm" | "xltx" | "xltm" => xlsx::read(bytes),
        "ods" | "ots" | "fods" => ods::read(bytes),
        "csv" => Ok(csv::read(bytes, None)),
        "tsv" | "tab" => Ok(csv::read(bytes, Some('\t'))),
        "txt" => Ok(csv::read(bytes, None)),
        "afsheet" => {
            let mut wb: Workbook = affice_core::native::read("sheet", bytes)?;
            crate::recalc(&mut wb);
            Ok(wb)
        }
        "xls" | "xlsb" | "xla" => legacy(bytes),
        _ => {
            if bytes.starts_with(b"PK") {
                xlsx::read(bytes).or_else(|_| ods::read(bytes))
            } else if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
                legacy(bytes)
            } else {
                Ok(csv::read(bytes, None))
            }
        }
    }
}

/// Old binary Excel files, read with calamine (values and formulas, no formatting).
fn legacy(bytes: &[u8]) -> Result<Workbook> {
    use calamine::{open_workbook_auto_from_rs, Data, Reader};
    let mut src = open_workbook_auto_from_rs(std::io::Cursor::new(bytes.to_vec())).map_err(|e| Error::Format(e.to_string()))?;
    let mut wb = Workbook::default();
    let names: Vec<String> = src.sheet_names().to_vec();
    for name in names {
        let si = wb.add_sheet(Some(&name));
        if let Ok(range) = src.worksheet_range(&name) {
            let (r0, c0) = range.start().unwrap_or((0, 0));
            for (r, row) in range.rows().enumerate() {
                for (c, v) in row.iter().enumerate() {
                    let a = CellAddr::new(r0 + r as u32, c0 + c as u32);
                    let input = match v {
                        Data::Empty => continue,
                        Data::String(s) => {
                            wb.sheets[si].cells.entry(a).or_default().value = crate::CellValue::Text(s.clone());
                            continue;
                        }
                        Data::Float(f) => f.to_string(),
                        Data::Int(i) => i.to_string(),
                        Data::Bool(b) => {
                            if *b {
                                "TRUE".into()
                            } else {
                                "FALSE".into()
                            }
                        }
                        Data::DateTime(d) => {
                            wb.sheets[si].cells.entry(a).or_default().value = crate::CellValue::Num(d.as_f64());
                            let st = crate::Style { num_fmt: Some("yyyy-mm-dd".into()), ..Default::default() };
                            let id = wb.intern_style(st);
                            wb.sheets[si].cells.get_mut(&a).unwrap().style = id;
                            continue;
                        }
                        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
                        Data::Error(e) => format!("{e}"),
                    };
                    wb.set_input(si, a, &input);
                }
            }
        }
        if let Ok(fr) = src.worksheet_formula(&name) {
            let (r0, c0) = fr.start().unwrap_or((0, 0));
            for (r, row) in fr.rows().enumerate() {
                for (c, f) in row.iter().enumerate() {
                    if !f.is_empty() {
                        let a = CellAddr::new(r0 + r as u32, c0 + c as u32);
                        wb.sheets[si].cells.entry(a).or_default().formula = Some(formula_names::strip_prefixes(f));
                    }
                }
            }
        }
    }
    if wb.sheets.is_empty() {
        wb.sheets.push(crate::Sheet::new("Sheet1"));
    }
    crate::recalc(&mut wb);
    Ok(wb)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveFormat {
    Xlsx,
    Ods,
    Csv,
    Tsv,
    Native,
    Html,
    Markdown,
    Json,
}

impl SaveFormat {
    pub fn from_ext(ext: &str) -> Option<SaveFormat> {
        Some(match ext.to_ascii_lowercase().as_str() {
            "xlsx" | "xlsm" => SaveFormat::Xlsx,
            "ods" => SaveFormat::Ods,
            "csv" => SaveFormat::Csv,
            "tsv" => SaveFormat::Tsv,
            "afsheet" => SaveFormat::Native,
            "html" | "htm" => SaveFormat::Html,
            "md" => SaveFormat::Markdown,
            "json" => SaveFormat::Json,
            _ => return None,
        })
    }
}

/// Writes a workbook. Text formats (CSV, HTML, …) export the active sheet.
pub fn save(wb: &Workbook, fmt: SaveFormat) -> Result<Vec<u8>> {
    let s = wb.active.min(wb.sheets.len() - 1);
    Ok(match fmt {
        SaveFormat::Xlsx => xlsx::write(wb)?,
        SaveFormat::Ods => ods::write(wb)?,
        SaveFormat::Csv => csv::write(wb, s, ','),
        SaveFormat::Tsv => csv::write(wb, s, '\t'),
        SaveFormat::Native => affice_core::native::write("sheet", wb)?,
        SaveFormat::Html => html(wb, s).into_bytes(),
        SaveFormat::Markdown => markdown(wb, s).into_bytes(),
        SaveFormat::Json => json(wb, s).into_bytes(),
    })
}

fn grid(wb: &Workbook, s: usize) -> Vec<Vec<String>> {
    let Some((mr, mc)) = wb.sheets[s].used_bounds() else { return vec![] };
    (0..=mr).map(|r| (0..=mc).map(|c| wb.display(s, CellAddr::new(r, c)).text).collect()).collect()
}

pub fn html(wb: &Workbook, s: usize) -> String {
    use affice_core::xml::escape;
    let sheet = &wb.sheets[s];
    let mut out = format!("<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>{}</title><style>table{{border-collapse:collapse;font-family:Carlito,Calibri,sans-serif;font-size:11pt}}td{{border:1px solid #ccc;padding:2px 6px}}</style></head><body><table>\n", escape(&sheet.name));
    let Some((mr, mc)) = sheet.used_bounds() else { return out + "</table></body></html>" };
    for r in 0..=mr {
        out.push_str("<tr>");
        for c in 0..=mc {
            let a = CellAddr::new(r, c);
            let st = wb.cell_style(s, a);
            let mut css = String::new();
            if st.bold {
                css.push_str("font-weight:bold;");
            }
            if st.italic {
                css.push_str("font-style:italic;");
            }
            if let Some(f) = st.fill {
                css.push_str(&format!("background:{};", f.hex()));
            }
            if let Some(col) = st.color {
                css.push_str(&format!("color:{};", col.hex()));
            }
            if matches!(sheet.value(a), crate::CellValue::Num(_)) || st.h_align == crate::model::HAlign::Right {
                css.push_str("text-align:right;");
            }
            out.push_str(&format!("<td style=\"{css}\">{}</td>", escape(&wb.display(s, a).text)));
        }
        out.push_str("</tr>\n");
    }
    out + "</table></body></html>\n"
}

pub fn markdown(wb: &Workbook, s: usize) -> String {
    let g = grid(wb, s);
    if g.is_empty() {
        return String::new();
    }
    let esc = |t: &str| t.replace('|', "\\|");
    let mut out = format!("| {} |\n", g[0].iter().map(|x| esc(x)).collect::<Vec<_>>().join(" | "));
    out.push_str(&format!("|{}|\n", vec![" --- "; g[0].len()].join("|")));
    for row in &g[1..] {
        out.push_str(&format!("| {} |\n", row.iter().map(|x| esc(x)).collect::<Vec<_>>().join(" | ")));
    }
    out
}

/// Rows as JSON objects keyed by the header row.
pub fn json(wb: &Workbook, s: usize) -> String {
    let sheet = &wb.sheets[s];
    let Some((mr, mc)) = sheet.used_bounds() else { return "[]".into() };
    let headers: Vec<String> = (0..=mc).map(|c| wb.display(s, CellAddr::new(0, c)).text).collect();
    let rows: Vec<serde_json::Value> = (1..=mr)
        .map(|r| {
            let mut obj = serde_json::Map::new();
            for c in 0..=mc {
                let v = match sheet.value(CellAddr::new(r, c)) {
                    crate::CellValue::Num(n) => serde_json::json!(n),
                    crate::CellValue::Bool(b) => serde_json::json!(b),
                    crate::CellValue::Empty => serde_json::Value::Null,
                    v => serde_json::json!(v.to_value().display()),
                };
                let key = if headers[c as usize].is_empty() { crate::col_name(c) } else { headers[c as usize].clone() };
                obj.insert(key, v);
            }
            serde_json::Value::Object(obj)
        })
        .collect();
    serde_json::to_string_pretty(&rows).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_roundtrip() {
        let mut wb = Workbook::new();
        wb.set_input(0, CellAddr::new(0, 0), "=1+1");
        crate::recalc(&mut wb);
        let b = save(&wb, SaveFormat::Native).unwrap();
        let back = open(&b, "afsheet").unwrap();
        assert_eq!(back.sheets[0].value(CellAddr::new(0, 0)), crate::CellValue::Num(2.0));
        assert!(markdown(&back, 0).starts_with("| 2 |"));
    }
}
