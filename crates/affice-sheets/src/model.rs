//! The workbook model: sheets of sparse cells, a shared style table, merges, sizes and charts.

use crate::engine::address::{CellAddr, Range};
use crate::engine::value::CellValue;
use affice_core::Color;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

pub const DEFAULT_COL_W: f32 = 72.0;
pub const DEFAULT_ROW_H: f32 = 21.0;
pub const DEFAULT_FONT: &str = "Carlito";
pub const DEFAULT_SIZE: f32 = 11.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HAlign {
    #[default]
    General,
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VAlign {
    Top,
    Middle,
    #[default]
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BorderStyle {
    Thin,
    Medium,
    Thick,
    Dashed,
    Dotted,
    Double,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Border {
    pub style: BorderStyle,
    pub color: Color,
}

impl Border {
    pub fn thin() -> Border {
        Border { style: BorderStyle::Thin, color: Color::BLACK }
    }
    pub fn width(&self) -> f32 {
        match self.style {
            BorderStyle::Medium => 2.0,
            BorderStyle::Thick | BorderStyle::Double => 3.0,
            _ => 1.0,
        }
    }
}

/// Cell formatting. Every field is optional so `Style::default()` is the workbook default.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    #[serde(skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub underline: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub strike: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    pub h_align: HAlign,
    pub v_align: VAlign,
    #[serde(skip_serializing_if = "is_false")]
    pub wrap: bool,
    #[serde(skip_serializing_if = "is_zero")]
    pub indent: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_fmt: Option<String>,
    /// top, right, bottom, left
    pub borders: [Option<Border>; 4],
}

fn is_false(b: &bool) -> bool {
    !*b
}
fn is_zero(b: &u8) -> bool {
    *b == 0
}

impl Style {
    pub fn key(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
    pub fn font_size(&self) -> f32 {
        self.size.unwrap_or(DEFAULT_SIZE)
    }
    pub fn num_fmt(&self) -> &str {
        self.num_fmt.as_deref().unwrap_or("General")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cell {
    /// The literal value, or the cached result of the formula.
    pub value: CellValue,
    /// Formula text without the leading '='.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    #[serde(skip_serializing_if = "is_zero32")]
    pub style: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

fn is_zero32(v: &u32) -> bool {
    *v == 0
}

impl Cell {
    pub fn is_blank(&self) -> bool {
        self.value.is_empty() && self.formula.is_none()
    }
    /// Blank and unformatted: safe to drop from the map.
    pub fn is_unused(&self) -> bool {
        self.is_blank() && self.style == 0 && self.note.is_none() && self.link.is_none()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChartKind {
    Column,
    Bar,
    Line,
    Area,
    Pie,
    Scatter,
}

impl ChartKind {
    pub const ALL: [ChartKind; 6] = [ChartKind::Column, ChartKind::Bar, ChartKind::Line, ChartKind::Area, ChartKind::Pie, ChartKind::Scatter];
    pub fn label(&self) -> &'static str {
        match self {
            ChartKind::Column => "Column",
            ChartKind::Bar => "Bar",
            ChartKind::Line => "Line",
            ChartKind::Area => "Area",
            ChartKind::Pie => "Pie",
            ChartKind::Scatter => "Scatter",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chart {
    pub kind: ChartKind,
    /// Source data on the chart's sheet; the first row holds series names and the first column categories.
    pub source: Range,
    pub title: String,
    /// Position in pixels from the sheet's top-left corner.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default)]
    pub series_in_rows: bool,
}

/// Highlights cells that meet a condition, or shades them by value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CondRule {
    Greater(f64),
    Less(f64),
    Between(f64, f64),
    Equal(String),
    Contains(String),
    Duplicate,
    Formula(String),
    /// Two-colour scale from the minimum to the maximum.
    Scale(Color, Color),
    /// A bar proportional to the value.
    DataBar(Color),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CondFormat {
    pub range: Range,
    pub rule: CondRule,
    #[serde(default)]
    pub fill: Option<Color>,
    #[serde(default)]
    pub color: Option<Color>,
    #[serde(default)]
    pub bold: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DefinedName {
    pub name: String,
    /// Formula text without '=' (usually an absolute reference).
    pub formula: String,
}

/// An AutoFilter: `range` includes the header row; `hidden` holds, per absolute column,
/// the displayed values the user unticked ("" stands for blanks).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoFilter {
    pub range: Range,
    pub hidden: BTreeMap<u32, BTreeSet<String>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Sheet {
    pub name: String,
    #[serde(with = "cell_map")]
    pub cells: HashMap<CellAddr, Cell>,
    pub col_widths: BTreeMap<u32, f32>,
    pub row_heights: BTreeMap<u32, f32>,
    pub hidden_rows: BTreeSet<u32>,
    pub hidden_cols: BTreeSet<u32>,
    pub merges: Vec<Range>,
    /// Frozen rows and columns.
    pub freeze: (u32, u32),
    pub charts: Vec<Chart>,
    pub cond_formats: Vec<CondFormat>,
    pub tab_color: Option<Color>,
    pub hide_grid: bool,
    /// AutoFilter on a header row and the rows beneath it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<AutoFilter>,
    /// Values spilled by dynamic-array formulas (recomputed, not saved).
    #[serde(skip)]
    pub spill: HashMap<CellAddr, CellValue>,
    /// Spill ranges by anchor cell.
    #[serde(skip)]
    pub spill_ranges: HashMap<CellAddr, Range>,
}

impl Sheet {
    pub fn new(name: &str) -> Sheet {
        Sheet { name: name.to_string(), ..Default::default() }
    }

    pub fn get(&self, a: CellAddr) -> Option<&Cell> {
        self.cells.get(&a)
    }

    /// The displayed value of a cell, including values spilled into it.
    pub fn value(&self, a: CellAddr) -> CellValue {
        match self.cells.get(&a) {
            Some(c) if !c.is_blank() => c.value.clone(),
            _ => self.spill.get(&a).cloned().unwrap_or_default(),
        }
    }

    pub fn col_width(&self, c: u32) -> f32 {
        if self.hidden_cols.contains(&c) {
            return 0.0;
        }
        self.col_widths.get(&c).copied().unwrap_or(DEFAULT_COL_W)
    }
    pub fn row_height(&self, r: u32) -> f32 {
        if self.hidden_rows.contains(&r) {
            return 0.0;
        }
        self.row_heights.get(&r).copied().unwrap_or(DEFAULT_ROW_H)
    }

    /// The last used row and column (inclusive), counting values, formulas and spills.
    pub fn used_bounds(&self) -> Option<(u32, u32)> {
        let mut out: Option<(u32, u32)> = None;
        for (a, c) in &self.cells {
            if c.is_blank() && c.style == 0 {
                continue;
            }
            out = Some(match out {
                Some((r, cc)) => (r.max(a.row), cc.max(a.col)),
                None => (a.row, a.col),
            });
        }
        for a in self.spill.keys() {
            out = Some(match out {
                Some((r, cc)) => (r.max(a.row), cc.max(a.col)),
                None => (a.row, a.col),
            });
        }
        out
    }

    pub fn merge_at(&self, a: CellAddr) -> Option<Range> {
        self.merges.iter().copied().find(|m| m.contains(a))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Workbook {
    pub sheets: Vec<Sheet>,
    /// Style 0 is the default style.
    pub styles: Vec<Style>,
    pub names: Vec<DefinedName>,
    pub active: usize,
    #[serde(skip)]
    style_index: HashMap<String, u32>,
    #[serde(skip)]
    pub(crate) parse_cache: HashMap<String, Result<Arc<crate::engine::parser::Expr>, String>>,
}

impl Default for Workbook {
    fn default() -> Self {
        Workbook { sheets: vec![], styles: vec![Style::default()], names: vec![], active: 0, style_index: HashMap::new(), parse_cache: HashMap::new() }
    }
}

impl Workbook {
    pub fn new() -> Workbook {
        let mut wb = Workbook::default();
        wb.sheets.push(Sheet::new("Sheet1"));
        wb
    }

    pub fn sheet_index(&self, name: &str) -> Option<usize> {
        self.sheets.iter().position(|s| s.name.eq_ignore_ascii_case(name))
    }

    pub fn style(&self, id: u32) -> &Style {
        self.styles.get(id as usize).unwrap_or(&self.styles[0])
    }

    /// Returns the id of a style, adding it to the table if new.
    pub fn intern_style(&mut self, s: Style) -> u32 {
        if s == Style::default() {
            return 0;
        }
        if self.style_index.len() + 1 < self.styles.len() || self.style_index.is_empty() {
            self.style_index = self.styles.iter().enumerate().map(|(i, s)| (s.key(), i as u32)).collect();
        }
        let k = s.key();
        if let Some(&id) = self.style_index.get(&k) {
            return id;
        }
        let id = self.styles.len() as u32;
        self.styles.push(s);
        self.style_index.insert(k, id);
        id
    }

    pub fn cell_style(&self, sheet: usize, a: CellAddr) -> &Style {
        let id = self.sheets[sheet].cells.get(&a).map(|c| c.style).unwrap_or(0);
        self.style(id)
    }

    /// Sets what the user typed into a cell: a formula ("=..."), a number, a date, TRUE/FALSE or text.
    /// Applies an implied number format (e.g. "12%" → 0%) when the cell has none.
    pub fn set_input(&mut self, sheet: usize, a: CellAddr, input: &str) {
        let (value, formula, fmt) = interpret_input(input);
        let style_id = self.sheets[sheet].cells.get(&a).map(|c| c.style).unwrap_or(0);
        let mut new_style = None;
        if let Some(f) = fmt {
            let st = self.style(style_id);
            let current = st.num_fmt();
            if current == "General" || (crate::numfmt::is_date_format(f) && !crate::numfmt::is_date_format(current)) {
                let mut st = st.clone();
                st.num_fmt = Some(f.to_string());
                new_style = Some(self.intern_style(st));
            }
        }
        let cell = self.sheets[sheet].cells.entry(a).or_default();
        cell.value = value;
        cell.formula = formula;
        if let Some(s) = new_style {
            cell.style = s;
        }
        if cell.is_unused() {
            self.sheets[sheet].cells.remove(&a);
        }
    }

    /// The text shown in the formula bar / cell editor for a cell.
    pub fn input_text(&self, sheet: usize, a: CellAddr) -> String {
        let Some(c) = self.sheets[sheet].cells.get(&a) else { return String::new() };
        if let Some(f) = &c.formula {
            return format!("={f}");
        }
        match &c.value {
            CellValue::Empty => String::new(),
            CellValue::Num(n) => {
                let fmt = self.style(c.style).num_fmt();
                if crate::numfmt::is_date_format(fmt) {
                    let code = if n.fract() == 0.0 {
                        "yyyy-mm-dd"
                    } else if *n < 1.0 {
                        "h:mm:ss"
                    } else {
                        "yyyy-mm-dd h:mm:ss"
                    };
                    crate::numfmt::format(&crate::Value::Num(*n), code).text
                } else if fmt.contains('%') {
                    format!("{}%", crate::engine::value::format_general(n * 100.0))
                } else {
                    crate::engine::value::format_general(*n)
                }
            }
            CellValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
            CellValue::Text(t) => {
                // keep text that looks like a number as text
                if interpret_input(t).0 != CellValue::Text(t.clone()) {
                    format!("'{t}")
                } else {
                    t.clone()
                }
            }
            CellValue::Err(e) => e.as_str().into(),
        }
    }

    /// The formatted text of a cell and the colour its number format asks for.
    pub fn display(&self, sheet: usize, a: CellAddr) -> crate::numfmt::Formatted {
        let v = self.sheets[sheet].value(a);
        let st = self.cell_style(sheet, a);
        crate::numfmt::format(&v.to_value(), st.num_fmt())
    }

    pub fn add_sheet(&mut self, name: Option<&str>) -> usize {
        let name = match name {
            Some(n) => n.to_string(),
            None => {
                let mut i = self.sheets.len() + 1;
                loop {
                    let n = format!("Sheet{i}");
                    if self.sheet_index(&n).is_none() {
                        break n;
                    }
                    i += 1;
                }
            }
        };
        self.sheets.push(Sheet::new(&name));
        self.sheets.len() - 1
    }
}

/// Splits typed input into a value, a formula and an implied number format.
pub fn interpret_input(input: &str) -> (CellValue, Option<String>, Option<&'static str>) {
    if input.is_empty() {
        return (CellValue::Empty, None, None);
    }
    if let Some(f) = input.strip_prefix('=') {
        if !f.trim().is_empty() {
            return (CellValue::Empty, Some(f.to_string()), None);
        }
    }
    if let Some(t) = input.strip_prefix('\'') {
        return (CellValue::Text(t.to_string()), None, None);
    }
    match input.trim().to_ascii_uppercase().as_str() {
        "TRUE" => return (CellValue::Bool(true), None, None),
        "FALSE" => return (CellValue::Bool(false), None, None),
        _ => {}
    }
    if let Some(e) = crate::ErrorKind::parse(input.trim()) {
        return (CellValue::Err(e), None, None);
    }
    if let Some((n, fmt)) = crate::numfmt::parse_input(input) {
        return (CellValue::Num(n), None, fmt);
    }
    (CellValue::Text(input.to_string()), None, None)
}

mod cell_map {
    use super::*;
    use serde::{Deserializer, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Entry {
        r: u32,
        c: u32,
        #[serde(flatten)]
        cell: Cell,
    }

    pub fn serialize<S: Serializer>(m: &HashMap<CellAddr, Cell>, s: S) -> Result<S::Ok, S::Error> {
        let mut v: Vec<Entry> = m.iter().filter(|(_, c)| !c.is_unused()).map(|(a, c)| Entry { r: a.row, c: a.col, cell: c.clone() }).collect();
        v.sort_by_key(|e| (e.r, e.c));
        v.serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<HashMap<CellAddr, Cell>, D::Error> {
        let v: Vec<Entry> = Vec::deserialize(d)?;
        Ok(v.into_iter().map(|e| (CellAddr::new(e.r, e.c), e.cell)).collect())
    }
}
