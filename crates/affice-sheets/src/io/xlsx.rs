//! Office Open XML spreadsheets (.xlsx, .xlsm, .xltx).

use super::formula_names::{add_prefixes, strip_prefixes};
use crate::engine::address::{CellAddr, Range};
use crate::engine::refshift::shift_formula;
use crate::engine::value::{CellValue, ErrorKind};
use crate::model::*;
use affice_core::package::{Package, PackageWriter};
use affice_core::xml::{Element, XmlWriter};
use affice_core::{Color, Error, Result};
use std::collections::HashMap;

pub fn builtin_numfmt(id: u32) -> Option<&'static str> {
    Some(match id {
        0 => "General",
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        5 => "$#,##0;($#,##0)",
        6 => "$#,##0;[Red]($#,##0)",
        7 => "$#,##0.00;($#,##0.00)",
        8 => "$#,##0.00;[Red]($#,##0.00)",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 => "m/d/yyyy",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "m/d/yyyy h:mm",
        37 => "#,##0 ;(#,##0)",
        38 => "#,##0 ;[Red](#,##0)",
        39 => "#,##0.00;(#,##0.00)",
        40 => "#,##0.00;[Red](#,##0.00)",
        41 => "_(* #,##0_);_(* (#,##0);_(* \"-\"_);_(@_)",
        42 => "_($* #,##0_);_($* (#,##0);_($* \"-\"_);_(@_)",
        43 => "_(* #,##0.00_);_(* (#,##0.00);_(* \"-\"??_);_(@_)",
        44 => "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mm:ss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => return None,
    })
}

const DEFAULT_THEME: [&str; 12] = ["FFFFFF", "000000", "E7E6E6", "44546A", "4472C4", "ED7D31", "A5A5A5", "FFC000", "5B9BD5", "70AD47", "0563C1", "954F72"];

struct Ctx {
    theme: Vec<Color>,
}

impl Ctx {
    fn color(&self, el: Option<&Element>) -> Option<Color> {
        let el = el?;
        let base = if let Some(rgb) = el.attr("rgb") {
            Color::parse(rgb)?
        } else if let Some(t) = el.attr("theme") {
            let i: usize = t.parse().ok()?;
            *self.theme.get(i)?
        } else if let Some(ix) = el.attr("indexed") {
            indexed(ix.parse().ok()?)?
        } else {
            return None;
        };
        let tint = el.attr_f32("tint").unwrap_or(0.0);
        Some(if tint != 0.0 { base.tint(tint) } else { base })
    }
}

fn indexed(i: usize) -> Option<Color> {
    const P: [u32; 56] = [
        0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF,
        0x00FFFF, 0x800000, 0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080, 0x9999FF, 0x993366, 0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080,
        0x0066CC, 0xCCCCFF, 0x000080, 0xFF00FF, 0xFFFF00, 0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF, 0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99, 0x99CCFF,
        0xFF99CC, 0xCC99FF, 0xFFCC99, 0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900, 0xFF6600, 0x666699, 0x969696,
    ];
    if i == 64 {
        return None; // system foreground
    }
    let v = *P.get(i)?;
    Some(Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

fn border(ctx: &Ctx, el: Option<&Element>) -> Option<Border> {
    let el = el?;
    let style = match el.attr("style")? {
        "thin" | "hair" => BorderStyle::Thin,
        "medium" => BorderStyle::Medium,
        "thick" => BorderStyle::Thick,
        "dashed" | "mediumDashed" | "dashDot" | "mediumDashDot" | "dashDotDot" | "mediumDashDotDot" | "slantDashDot" => BorderStyle::Dashed,
        "dotted" => BorderStyle::Dotted,
        "double" => BorderStyle::Double,
        _ => return None,
    };
    Some(Border { style, color: ctx.color(el.child("color")).unwrap_or(Color::BLACK) })
}

fn read_styles(pkg: &Package, path: &str, ctx: &Ctx) -> Vec<Style> {
    let Ok(x) = pkg.xml(path) else { return vec![Style::default()] };
    let mut fmts: HashMap<u32, String> = HashMap::new();
    if let Some(nf) = x.child("numFmts") {
        for f in nf.children_named("numFmt") {
            if let (Some(id), Some(code)) = (f.attr("numFmtId").and_then(|v| v.parse().ok()), f.attr("formatCode")) {
                fmts.insert(id, code.to_string());
            }
        }
    }
    let fonts: Vec<&Element> = x.child("fonts").map(|f| f.children_named("font").collect()).unwrap_or_default();
    let fills: Vec<&Element> = x.child("fills").map(|f| f.children_named("fill").collect()).unwrap_or_default();
    let borders: Vec<&Element> = x.child("borders").map(|f| f.children_named("border").collect()).unwrap_or_default();
    let mut out = Vec::new();
    let Some(xfs) = x.child("cellXfs") else { return vec![Style::default()] };
    for xf in xfs.children_named("xf") {
        let mut st = Style::default();
        let idx = |k: &str| xf.attr(k).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
        if let Some(f) = fonts.get(idx("fontId")) {
            st.bold = f.child("b").is_some_and(|b| b.attr_bool("val").unwrap_or(true));
            st.italic = f.child("i").is_some_and(|b| b.attr_bool("val").unwrap_or(true));
            st.strike = f.child("strike").is_some_and(|b| b.attr_bool("val").unwrap_or(true));
            st.underline = f.child("u").is_some_and(|u| u.attr("val") != Some("none"));
            st.size = f.child("sz").and_then(|s| s.attr_f32("val")).filter(|s| (*s - DEFAULT_SIZE).abs() > 0.01);
            st.font = f.child("name").and_then(|n| n.attr("val")).map(map_font).filter(|n| n != DEFAULT_FONT);
            st.color = ctx.color(f.child("color")).filter(|c| *c != Color::BLACK);
        }
        if let Some(f) = fills.get(idx("fillId")) {
            if let Some(p) = f.child("patternFill") {
                if p.attr("patternType").is_some_and(|t| t != "none") {
                    st.fill = ctx.color(p.child("fgColor")).or_else(|| ctx.color(p.child("bgColor")));
                }
            }
        }
        if let Some(b) = borders.get(idx("borderId")) {
            st.borders = [
                border(ctx, b.child("top")),
                border(ctx, b.child("right")),
                border(ctx, b.child("bottom")),
                border(ctx, b.child("left").or_else(|| b.child("start"))),
            ];
        }
        let nf = idx("numFmtId") as u32;
        let code = fmts.get(&nf).cloned().or_else(|| builtin_numfmt(nf).map(String::from));
        st.num_fmt = code.filter(|c| c != "General");
        if let Some(al) = xf.child("alignment") {
            st.h_align = match al.attr("horizontal") {
                Some("left") => HAlign::Left,
                Some("center") | Some("centerContinuous") => HAlign::Center,
                Some("right") => HAlign::Right,
                _ => HAlign::General,
            };
            st.v_align = match al.attr("vertical") {
                Some("top") => VAlign::Top,
                Some("center") => VAlign::Middle,
                _ => VAlign::Bottom,
            };
            st.wrap = al.attr_bool("wrapText").unwrap_or(false);
            st.indent = al.attr_f32("indent").unwrap_or(0.0) as u8;
        }
        out.push(st);
    }
    if out.is_empty() {
        out.push(Style::default());
    }
    out
}

/// Office fonts are shown with their metric-compatible open replacements.
pub fn map_font(name: &str) -> String {
    match name {
        "Calibri" | "Calibri Light" | "Aptos" | "Aptos Narrow" => "Carlito".into(),
        "Cambria" => "Caladea".into(),
        n => n.into(),
    }
}

fn shared_strings(pkg: &Package, path: &str) -> Vec<String> {
    let Ok(x) = pkg.xml(path) else { return vec![] };
    x.children_named("si")
        .map(|si| {
            let mut s = String::new();
            for e in si.elements() {
                match e.local() {
                    "t" => s.push_str(&e.text()),
                    "r" => {
                        if let Some(t) = e.child("t") {
                            s.push_str(&t.text())
                        }
                    }
                    _ => {}
                }
            }
            s
        })
        .collect()
}

pub fn read(bytes: &[u8]) -> Result<Workbook> {
    let pkg = Package::open(bytes)?;
    let rels = pkg.rels("xl/workbook.xml");
    let wbx = pkg.xml("xl/workbook.xml")?;
    let find_rel = |kind: &str| rels.values().find(|(t, _)| t.ends_with(kind)).map(|(_, p)| p.clone());
    let mut theme: Vec<Color> = DEFAULT_THEME.iter().map(|h| Color::parse(h).unwrap()).collect();
    if let Some(tp) = find_rel("/theme") {
        if let Ok(tx) = pkg.xml(&tp) {
            if let Some(cs) = tx.find("clrScheme") {
                let get = |n: &str| cs.child(n).and_then(|e| e.elements().next()).and_then(|c| c.attr("val").or(c.attr("lastClr"))).and_then(Color::parse);
                // SpreadsheetML theme indexes: lt1, dk1, lt2, dk2, accent1..6, hlink, folHlink
                let names = ["lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
                for (i, n) in names.iter().enumerate() {
                    if let Some(c) = get(n) {
                        theme[i] = c;
                    }
                }
            }
        }
    }
    let ctx = Ctx { theme };
    let mut wb = Workbook::default();
    wb.styles = find_rel("/styles").map(|p| read_styles(&pkg, &p, &ctx)).unwrap_or_else(|| vec![Style::default()]);
    if wb.styles.is_empty() {
        wb.styles.push(Style::default());
    }
    // style 0 must be the default; if the file's first xf has formatting, keep it but put a blank first
    let shift_styles = wb.styles[0] != Style::default();
    if shift_styles {
        // cell style ids are shifted by one when reading the sheets
        wb.styles.insert(0, Style::default());
    }
    let sst = find_rel("/sharedStrings").map(|p| shared_strings(&pkg, &p)).unwrap_or_default();
    let date1904 = wbx.child("workbookPr").and_then(|p| p.attr_bool("date1904")).unwrap_or(false);

    let sheets_el = wbx.child("sheets").ok_or_else(|| Error::Format("workbook has no sheets".into()))?;
    let mut sheet_names = Vec::new();
    for s in sheets_el.children_named("sheet") {
        let name = s.attr("name").unwrap_or("Sheet").to_string();
        let rid = s.attr("r:id").or_else(|| s.attr("id")).unwrap_or_default();
        let hidden = s.attr("state").is_some_and(|v| v != "visible");
        sheet_names.push((name, rels.get(rid).map(|r| r.1.clone()), hidden));
    }
    for (name, path, _hidden) in &sheet_names {
        let mut sheet = Sheet::new(name);
        if let Some(p) = path {
            if let Ok(x) = pkg.xml(p) {
                read_sheet(&x, &mut sheet, &sst, &ctx, date1904, shift_styles);
            }
        }
        wb.sheets.push(sheet);
    }
    if let Some(dn) = wbx.child("definedNames") {
        for d in dn.children_named("definedName") {
            let name = d.attr("name").unwrap_or_default();
            if name.starts_with("_xlnm") || d.attr("localSheetId").is_some() {
                continue;
            }
            wb.names.push(DefinedName { name: name.to_string(), formula: strip_prefixes(&d.text()) });
        }
    }
    if let Some(bv) = wbx.path(&["bookViews", "workbookView"]) {
        wb.active = bv.attr("activeTab").and_then(|v| v.parse().ok()).unwrap_or(0).min(wb.sheets.len().saturating_sub(1));
    }
    if wb.sheets.is_empty() {
        wb.sheets.push(Sheet::new("Sheet1"));
    }
    crate::recalc(&mut wb);
    Ok(wb)
}

fn read_sheet(x: &Element, s: &mut Sheet, sst: &[String], ctx: &Ctx, date1904: bool, style_offset: bool) {
    let default_w = x.child("sheetFormatPr").and_then(|f| f.attr_f32("defaultColWidth")).map(|w| (w * 7.0 + 5.0).round());
    if let Some(cols) = x.child("cols") {
        for c in cols.children_named("col") {
            let (Some(min), Some(max)) = (c.attr_i64("min"), c.attr_i64("max")) else { continue };
            let w = c.attr_f32("width").map(|w| (w * 7.0 + 5.0).round()).or(default_w);
            let hidden = c.attr_bool("hidden").unwrap_or(false);
            for col in (min - 1)..max.min(16384) {
                if max - min > 1000 {
                    break; // whole-sheet column styles
                }
                if let Some(w) = w {
                    if (w - DEFAULT_COL_W).abs() > 0.5 {
                        s.col_widths.insert(col as u32, w);
                    }
                }
                if hidden {
                    s.hidden_cols.insert(col as u32);
                }
            }
        }
    }
    if let Some(v) = x.path(&["sheetViews", "sheetView"]) {
        s.hide_grid = v.attr("showGridLines") == Some("0");
        if let Some(p) = v.child("pane") {
            if matches!(p.attr("state"), Some("frozen") | Some("frozenSplit")) {
                s.freeze = (p.attr_f32("ySplit").unwrap_or(0.0) as u32, p.attr_f32("xSplit").unwrap_or(0.0) as u32);
            }
        }
    }
    if let Some(c) = x.path(&["sheetPr", "tabColor"]) {
        s.tab_color = ctx.color(Some(c));
    }
    let mut shared: HashMap<String, (String, CellAddr)> = HashMap::new();
    if let Some(data) = x.child("sheetData") {
        let mut next_row = 0u32;
        for row in data.children_named("row") {
            let r = row.attr("r").and_then(|v| v.parse::<u32>().ok()).map(|v| v - 1).unwrap_or(next_row);
            next_row = r + 1;
            if let Some(ht) = row.attr_f32("ht") {
                if row.attr_bool("customHeight").unwrap_or(false) || (ht - 15.0).abs() > 0.5 {
                    s.row_heights.insert(r, (ht * 96.0 / 72.0).round());
                }
            }
            if row.attr_bool("hidden").unwrap_or(false) {
                s.hidden_rows.insert(r);
            }
            let mut next_col = 0u32;
            for c in row.children_named("c") {
                let a = c.attr("r").and_then(CellAddr::parse).unwrap_or(CellAddr::new(r, next_col));
                next_col = a.col + 1;
                let mut cell = Cell { style: c.attr("s").and_then(|v| v.parse().ok()).unwrap_or(0) + if style_offset { 1 } else { 0 }, ..Default::default() };
                if style_offset && c.attr("s").is_none() {
                    cell.style = 1;
                }
                let v = c.child("v").map(|v| v.text());
                cell.value = match c.attr("t") {
                    Some("s") => v.and_then(|i| i.parse::<usize>().ok()).and_then(|i| sst.get(i).cloned()).map(CellValue::Text).unwrap_or_default(),
                    Some("str") => v.map(CellValue::Text).unwrap_or_default(),
                    Some("inlineStr") => c.child("is").map(|i| CellValue::Text(i.text())).unwrap_or_default(),
                    Some("b") => CellValue::Bool(v.as_deref() == Some("1")),
                    Some("e") => v.and_then(|e| ErrorKind::parse(&e)).map(CellValue::Err).unwrap_or_default(),
                    Some("d") => v.and_then(|d| crate::numfmt::parse_number(&d.replace('T', " "))).map(CellValue::Num).unwrap_or_default(),
                    _ => v.and_then(|n| n.parse::<f64>().ok()).map(|n| CellValue::Num(if date1904 && n > 0.0 { n + 1462.0 } else { n })).unwrap_or_default(),
                };
                if let Some(f) = c.child("f") {
                    let text = f.text();
                    let formula = if f.attr("t") == Some("shared") {
                        let si = f.attr("si").unwrap_or_default().to_string();
                        if !text.is_empty() {
                            shared.insert(si, (text.clone(), a));
                            Some(text)
                        } else {
                            shared.get(&si).map(|(base, at)| shift_formula(base, a.row as i64 - at.row as i64, a.col as i64 - at.col as i64))
                        }
                    } else if text.is_empty() {
                        None
                    } else {
                        Some(text)
                    };
                    cell.formula = formula.map(|f| strip_prefixes(&f));
                }
                if !cell.is_unused() {
                    s.cells.insert(a, cell);
                }
            }
        }
    }
    if let Some(m) = x.child("mergeCells") {
        for mc in m.children_named("mergeCell") {
            if let Some(r) = mc.attr("ref").and_then(Range::parse) {
                s.merges.push(r);
            }
        }
    }
    for h in x.children_named("hyperlinks").flat_map(|h| h.children_named("hyperlink")) {
        if let (Some(a), Some(loc)) = (h.attr("ref").and_then(CellAddr::parse), h.attr("location").or(h.attr("display"))) {
            if let Some(c) = s.cells.get_mut(&a) {
                c.link = Some(loc.to_string());
            }
        }
    }
}

// ------------------------------------------------------------------ write

struct StyleTables {
    fonts: Vec<String>,
    fills: Vec<String>,
    borders: Vec<String>,
    numfmts: Vec<(u32, String)>,
    xfs: Vec<String>,
}

fn font_xml(st: &Style) -> String {
    let mut s = String::from("<font>");
    if st.bold {
        s.push_str("<b/>");
    }
    if st.italic {
        s.push_str("<i/>");
    }
    if st.strike {
        s.push_str("<strike/>");
    }
    if st.underline {
        s.push_str("<u/>");
    }
    s.push_str(&format!("<sz val=\"{}\"/>", st.font_size()));
    if let Some(c) = st.color {
        s.push_str(&format!("<color rgb=\"{}\"/>", c.argb()));
    }
    let name = match st.font.as_deref().unwrap_or(DEFAULT_FONT) {
        "Carlito" => "Calibri",
        "Caladea" => "Cambria",
        n => n,
    };
    s.push_str(&format!("<name val=\"{}\"/><family val=\"2\"/></font>", affice_core::xml::escape(name)));
    s
}

fn border_xml(st: &Style) -> String {
    let side = |tag: &str, b: &Option<Border>| match b {
        Some(b) => {
            let style = match b.style {
                BorderStyle::Thin => "thin",
                BorderStyle::Medium => "medium",
                BorderStyle::Thick => "thick",
                BorderStyle::Dashed => "dashed",
                BorderStyle::Dotted => "dotted",
                BorderStyle::Double => "double",
            };
            format!("<{tag} style=\"{style}\"><color rgb=\"{}\"/></{tag}>", b.color.argb())
        }
        None => format!("<{tag}/>"),
    };
    format!(
        "<border>{}{}{}{}<diagonal/></border>",
        side("left", &st.borders[3]),
        side("right", &st.borders[1]),
        side("top", &st.borders[0]),
        side("bottom", &st.borders[2])
    )
}

fn build_styles(wb: &Workbook) -> StyleTables {
    let mut t = StyleTables {
        fonts: vec![font_xml(&Style::default())],
        fills: vec!["<fill><patternFill patternType=\"none\"/></fill>".into(), "<fill><patternFill patternType=\"gray125\"/></fill>".into()],
        borders: vec![border_xml(&Style::default())],
        numfmts: vec![],
        xfs: vec![],
    };
    let idx = |v: &mut Vec<String>, s: String| -> usize {
        match v.iter().position(|x| *x == s) {
            Some(i) => i,
            None => {
                v.push(s);
                v.len() - 1
            }
        }
    };
    for st in &wb.styles {
        let font = idx(&mut t.fonts, font_xml(st));
        let fill = match st.fill {
            Some(c) => idx(
                &mut t.fills,
                format!("<fill><patternFill patternType=\"solid\"><fgColor rgb=\"{}\"/><bgColor indexed=\"64\"/></patternFill></fill>", c.argb()),
            ),
            None => 0,
        };
        let border = idx(&mut t.borders, border_xml(st));
        let code = st.num_fmt();
        let nf = (0..=49).find(|i| builtin_numfmt(*i) == Some(code)).unwrap_or_else(|| match t.numfmts.iter().find(|(_, c)| c == code) {
            Some((i, _)) => *i,
            None => {
                let id = 164 + t.numfmts.len() as u32;
                t.numfmts.push((id, code.to_string()));
                id
            }
        });
        let mut al = String::new();
        let h = match st.h_align {
            HAlign::Left => Some("left"),
            HAlign::Center => Some("center"),
            HAlign::Right => Some("right"),
            HAlign::General => None,
        };
        let v = match st.v_align {
            VAlign::Top => Some("top"),
            VAlign::Middle => Some("center"),
            VAlign::Bottom => None,
        };
        if h.is_some() || v.is_some() || st.wrap || st.indent > 0 {
            al.push_str("<alignment");
            if let Some(h) = h {
                al.push_str(&format!(" horizontal=\"{h}\""));
            }
            if let Some(v) = v {
                al.push_str(&format!(" vertical=\"{v}\""));
            }
            if st.wrap {
                al.push_str(" wrapText=\"1\"");
            }
            if st.indent > 0 {
                al.push_str(&format!(" indent=\"{}\"", st.indent));
            }
            al.push_str("/>");
        }
        t.xfs.push(format!(
            "<xf numFmtId=\"{nf}\" fontId=\"{font}\" fillId=\"{fill}\" borderId=\"{border}\" xfId=\"0\"{}{}{}{}{}>{al}</xf>",
            if nf != 0 { " applyNumberFormat=\"1\"" } else { "" },
            if font != 0 { " applyFont=\"1\"" } else { "" },
            if fill != 0 { " applyFill=\"1\"" } else { "" },
            if border != 0 { " applyBorder=\"1\"" } else { "" },
            if !al.is_empty() { " applyAlignment=\"1\"" } else { "" },
        ));
    }
    t
}

pub fn write(wb: &Workbook) -> Result<Vec<u8>> {
    let mut pkg = PackageWriter::new();
    let n = wb.sheets.len();
    let mut ct = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/>"#,
    );
    for i in 1..=n {
        ct.push_str(&format!(
            "<Override PartName=\"/xl/worksheets/sheet{i}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"
        ));
    }
    ct.push_str("</Types>");
    pkg.add("[Content_Types].xml", ct.as_bytes())?;
    pkg.add("_rels/.rels", br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/></Relationships>"#)?;
    pkg.add("docProps/app.xml", br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Affice</Application></Properties>"#)?;
    pkg.add("docProps/core.xml", core_xml().as_bytes())?;

    // workbook
    let mut w = XmlWriter::new();
    w.start(
        "workbook",
        &[
            ("xmlns", "http://schemas.openxmlformats.org/spreadsheetml/2006/main"),
            ("xmlns:r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships"),
        ],
    );
    w.start("bookViews", &[]).empty("workbookView", &[("activeTab", &wb.active.to_string())]).end();
    w.start("sheets", &[]);
    for (i, s) in wb.sheets.iter().enumerate() {
        w.empty("sheet", &[("name", &s.name), ("sheetId", &(i + 1).to_string()), ("r:id", &format!("rId{}", i + 1))]);
    }
    w.end();
    if !wb.names.is_empty() {
        w.start("definedNames", &[]);
        for d in &wb.names {
            w.elem("definedName", &[("name", &d.name)], &add_prefixes(&d.formula));
        }
        w.end();
    }
    w.empty("calcPr", &[("calcId", "191029"), ("fullCalcOnLoad", "1")]);
    pkg.add("xl/workbook.xml", w.finish().as_bytes())?;

    let mut rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    for i in 1..=n {
        rels.push_str(&format!("<Relationship Id=\"rId{i}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{i}.xml\"/>"));
    }
    rels.push_str(&format!(
        "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>",
        n + 1
    ));
    rels.push_str(&format!(
        "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings\" Target=\"sharedStrings.xml\"/>",
        n + 2
    ));
    rels.push_str("</Relationships>");
    pkg.add("xl/_rels/workbook.xml.rels", rels.as_bytes())?;

    // styles
    let t = build_styles(wb);
    let mut st = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
    );
    if !t.numfmts.is_empty() {
        st.push_str(&format!("<numFmts count=\"{}\">", t.numfmts.len()));
        for (id, code) in &t.numfmts {
            st.push_str(&format!("<numFmt numFmtId=\"{id}\" formatCode=\"{}\"/>", affice_core::xml::escape(code)));
        }
        st.push_str("</numFmts>");
    }
    st.push_str(&format!("<fonts count=\"{}\">{}</fonts>", t.fonts.len(), t.fonts.concat()));
    st.push_str(&format!("<fills count=\"{}\">{}</fills>", t.fills.len(), t.fills.concat()));
    st.push_str(&format!("<borders count=\"{}\">{}</borders>", t.borders.len(), t.borders.concat()));
    st.push_str("<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>");
    st.push_str(&format!("<cellXfs count=\"{}\">{}</cellXfs>", t.xfs.len(), t.xfs.concat()));
    st.push_str("<cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>");
    pkg.add("xl/styles.xml", st.as_bytes())?;

    // sheets
    let mut sst: Vec<String> = Vec::new();
    let mut sst_idx: HashMap<String, usize> = HashMap::new();
    for (i, s) in wb.sheets.iter().enumerate() {
        let xml = write_sheet(wb, s, i == wb.active, &mut sst, &mut sst_idx);
        pkg.add(&format!("xl/worksheets/sheet{}.xml", i + 1), xml.as_bytes())?;
    }
    let mut w = XmlWriter::new();
    w.start(
        "sst",
        &[("xmlns", "http://schemas.openxmlformats.org/spreadsheetml/2006/main"), ("count", &sst.len().to_string()), ("uniqueCount", &sst.len().to_string())],
    );
    for s in &sst {
        w.start("si", &[]);
        if s.starts_with(' ') || s.ends_with(' ') || s.contains('\n') {
            w.elem("t", &[("xml:space", "preserve")], s);
        } else {
            w.elem("t", &[], s);
        }
        w.end();
    }
    pkg.add("xl/sharedStrings.xml", w.finish().as_bytes())?;
    pkg.finish()
}

fn core_xml() -> String {
    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:creator>Affice</dc:creator><dcterms:created xsi:type="dcterms:W3CDTF">{now}</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">{now}</dcterms:modified></cp:coreProperties>"#
    )
}

fn write_sheet(wb: &Workbook, s: &Sheet, active: bool, sst: &mut Vec<String>, idx: &mut HashMap<String, usize>) -> String {
    let mut w = XmlWriter::new();
    w.start(
        "worksheet",
        &[
            ("xmlns", "http://schemas.openxmlformats.org/spreadsheetml/2006/main"),
            ("xmlns:r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships"),
        ],
    );
    if let Some(c) = s.tab_color {
        w.start("sheetPr", &[]).empty("tabColor", &[("rgb", &c.argb())]).end();
    }
    if let Some((r, c)) = s.used_bounds() {
        w.empty("dimension", &[("ref", &Range::new(0, 0, r, c).a1())]);
    }
    w.start("sheetViews", &[]);
    w.start("sheetView", &[("workbookViewId", "0")]);
    if s.hide_grid {
        w.attr("showGridLines", "0");
    }
    if active {
        w.attr("tabSelected", "1");
    }
    if s.freeze != (0, 0) {
        let tl = CellAddr::new(s.freeze.0, s.freeze.1).a1();
        let pane = match (s.freeze.0 > 0, s.freeze.1 > 0) {
            (true, true) => "bottomRight",
            (true, false) => "bottomLeft",
            _ => "topRight",
        };
        w.start("pane", &[("topLeftCell", &tl), ("activePane", pane), ("state", "frozen")]);
        if s.freeze.1 > 0 {
            w.attr("xSplit", &s.freeze.1.to_string());
        }
        if s.freeze.0 > 0 {
            w.attr("ySplit", &s.freeze.0.to_string());
        }
        w.end();
    }
    w.end().end();
    w.empty("sheetFormatPr", &[("defaultRowHeight", "15")]);
    let mut cols: Vec<u32> = s.col_widths.keys().chain(s.hidden_cols.iter()).copied().collect();
    cols.sort();
    cols.dedup();
    if !cols.is_empty() {
        w.start("cols", &[]);
        for c in cols {
            let px = s.col_widths.get(&c).copied().unwrap_or(DEFAULT_COL_W);
            let width = ((px - 5.0) / 7.0 * 100.0).round() / 100.0;
            w.start("col", &[("min", &(c + 1).to_string()), ("max", &(c + 1).to_string()), ("width", &width.max(0.0).to_string()), ("customWidth", "1")]);
            if s.hidden_cols.contains(&c) {
                w.attr("hidden", "1");
            }
            w.end();
        }
        w.end();
    }
    w.start("sheetData", &[]);
    let mut rows: std::collections::BTreeMap<u32, Vec<(u32, &Cell)>> = std::collections::BTreeMap::new();
    for (a, c) in &s.cells {
        rows.entry(a.row).or_default().push((a.col, c));
    }
    for r in s.row_heights.keys().chain(s.hidden_rows.iter()) {
        rows.entry(*r).or_default();
    }
    for (r, mut cells) in rows {
        cells.sort_by_key(|(c, _)| *c);
        w.start("row", &[("r", &(r + 1).to_string())]);
        if let Some(h) = s.row_heights.get(&r) {
            w.attr("ht", &format!("{:.2}", h * 72.0 / 96.0)).attr("customHeight", "1");
        }
        if s.hidden_rows.contains(&r) {
            w.attr("hidden", "1");
        }
        for (c, cell) in cells {
            let a = CellAddr::new(r, c).a1();
            w.start("c", &[("r", &a)]);
            if cell.style != 0 {
                w.attr("s", &cell.style.to_string());
            }
            match (&cell.formula, &cell.value) {
                (Some(_), CellValue::Text(_)) => {
                    w.attr("t", "str");
                }
                (_, CellValue::Bool(_)) => {
                    w.attr("t", "b");
                }
                (_, CellValue::Err(_)) => {
                    w.attr("t", "e");
                }
                (None, CellValue::Text(_)) => {
                    w.attr("t", "s");
                }
                _ => {}
            }
            if let Some(f) = &cell.formula {
                match s.spill_ranges.get(&CellAddr::new(r, c)) {
                    Some(rg) => w.elem("f", &[("t", "array"), ("ref", &rg.a1())], &add_prefixes(f)),
                    None => w.elem("f", &[], &add_prefixes(f)),
                };
            }
            match &cell.value {
                CellValue::Num(n) => {
                    w.elem("v", &[], &format!("{}", n));
                }
                CellValue::Bool(b) => {
                    w.elem("v", &[], if *b { "1" } else { "0" });
                }
                CellValue::Err(e) => {
                    w.elem("v", &[], e.as_str());
                }
                CellValue::Text(t) => {
                    if cell.formula.is_some() {
                        w.elem("v", &[], t);
                    } else {
                        let i = *idx.entry(t.clone()).or_insert_with(|| {
                            sst.push(t.clone());
                            sst.len() - 1
                        });
                        w.elem("v", &[], &i.to_string());
                    }
                }
                CellValue::Empty => {}
            }
            w.end();
        }
        w.end();
    }
    w.end();
    if !s.merges.is_empty() {
        w.start("mergeCells", &[("count", &s.merges.len().to_string())]);
        for m in &s.merges {
            w.empty("mergeCell", &[("ref", &m.a1())]);
        }
        w.end();
    }
    write_cond_formats(&mut w, wb, s);
    w.empty("pageMargins", &[("left", "0.7"), ("right", "0.7"), ("top", "0.75"), ("bottom", "0.75"), ("header", "0.3"), ("footer", "0.3")]);
    w.finish()
}

fn write_cond_formats(w: &mut XmlWriter, _wb: &Workbook, s: &Sheet) {
    for (i, cf) in s.cond_formats.iter().enumerate() {
        let prio = (i + 1).to_string();
        let sqref = cf.range.a1();
        match &cf.rule {
            CondRule::Scale(a, b) => {
                w.start("conditionalFormatting", &[("sqref", &sqref)]);
                w.start("cfRule", &[("type", "colorScale"), ("priority", &prio)]);
                w.start("colorScale", &[])
                    .empty("cfvo", &[("type", "min")])
                    .empty("cfvo", &[("type", "max")])
                    .empty("color", &[("rgb", &a.argb())])
                    .empty("color", &[("rgb", &b.argb())])
                    .end();
                w.end().end();
            }
            CondRule::DataBar(c) => {
                w.start("conditionalFormatting", &[("sqref", &sqref)]);
                w.start("cfRule", &[("type", "dataBar"), ("priority", &prio)]);
                w.start("dataBar", &[]).empty("cfvo", &[("type", "min")]).empty("cfvo", &[("type", "max")]).empty("color", &[("rgb", &c.argb())]).end();
                w.end().end();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recalc;

    #[test]
    fn roundtrip() {
        let mut wb = Workbook::new();
        wb.set_input(0, CellAddr::new(0, 0), "Total");
        wb.set_input(0, CellAddr::new(1, 0), "12.5%");
        wb.set_input(0, CellAddr::new(2, 0), "=SEQUENCE(2)");
        wb.set_input(0, CellAddr::new(0, 1), "=XLOOKUP(1,A3:A4,A3:A4)");
        crate::ops::apply_style(&mut wb, 0, Range::cell(CellAddr::new(0, 0)), |s| {
            s.bold = true;
            s.fill = Some(Color::rgb(255, 255, 0));
        });
        wb.sheets[0].merges.push(Range::new(5, 0, 5, 2));
        wb.sheets[0].col_widths.insert(0, 120.0);
        wb.add_sheet(Some("Two"));
        recalc(&mut wb);
        let bytes = write(&wb).unwrap();
        let back = read(&bytes).unwrap();
        assert_eq!(back.sheets.len(), 2);
        let s = &back.sheets[0];
        assert_eq!(s.value(CellAddr::new(0, 0)), CellValue::Text("Total".into()));
        assert_eq!(s.value(CellAddr::new(1, 0)), CellValue::Num(0.125));
        assert_eq!(back.cell_style(0, CellAddr::new(1, 0)).num_fmt(), "0.00%");
        assert!(back.cell_style(0, CellAddr::new(0, 0)).bold);
        assert_eq!(back.cell_style(0, CellAddr::new(0, 0)).fill, Some(Color::rgb(255, 255, 0)));
        assert_eq!(s.cells[&CellAddr::new(0, 1)].formula.as_deref(), Some("XLOOKUP(1,A3:A4,A3:A4)"));
        assert_eq!(s.value(CellAddr::new(3, 0)), CellValue::Num(2.0));
        assert_eq!(s.merges, vec![Range::new(5, 0, 5, 2)]);
        assert_eq!(s.col_widths.get(&0), Some(&120.0));
    }
}
