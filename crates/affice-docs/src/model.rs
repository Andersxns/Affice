//! The document model: a list of blocks (paragraphs, tables, images, breaks), each paragraph a list of
//! formatted runs. Offsets inside a paragraph are counted in `char`s.

use affice_core::Color;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CharFmt {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    #[serde(skip_serializing_if = "is_zero")]
    pub script: i8, // -1 subscript, 1 superscript
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>, // pt
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub code: bool,
}

fn is_zero(v: &i8) -> bool {
    *v == 0
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub text: String,
    #[serde(default)]
    pub fmt: CharFmt,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum ParaStyle {
    #[default]
    Normal,
    Title,
    Subtitle,
    H1,
    H2,
    H3,
    H4,
    H5,
    H6,
    Quote,
    Code,
}

impl ParaStyle {
    pub const ALL: [ParaStyle; 11] = [
        ParaStyle::Normal,
        ParaStyle::Title,
        ParaStyle::Subtitle,
        ParaStyle::H1,
        ParaStyle::H2,
        ParaStyle::H3,
        ParaStyle::H4,
        ParaStyle::H5,
        ParaStyle::H6,
        ParaStyle::Quote,
        ParaStyle::Code,
    ];
    pub fn label(self) -> &'static str {
        match self {
            ParaStyle::Normal => "Normal",
            ParaStyle::Title => "Title",
            ParaStyle::Subtitle => "Subtitle",
            ParaStyle::H1 => "Heading 1",
            ParaStyle::H2 => "Heading 2",
            ParaStyle::H3 => "Heading 3",
            ParaStyle::H4 => "Heading 4",
            ParaStyle::H5 => "Heading 5",
            ParaStyle::H6 => "Heading 6",
            ParaStyle::Quote => "Quote",
            ParaStyle::Code => "Code",
        }
    }
    /// Heading level 1–6, if a heading.
    pub fn heading_level(self) -> Option<u8> {
        Some(match self {
            ParaStyle::H1 => 1,
            ParaStyle::H2 => 2,
            ParaStyle::H3 => 3,
            ParaStyle::H4 => 4,
            ParaStyle::H5 => 5,
            ParaStyle::H6 => 6,
            _ => return None,
        })
    }
    pub fn heading(level: u8) -> ParaStyle {
        match level {
            1 => ParaStyle::H1,
            2 => ParaStyle::H2,
            3 => ParaStyle::H3,
            4 => ParaStyle::H4,
            5 => ParaStyle::H5,
            _ => ParaStyle::H6,
        }
    }
    /// Word's built-in style id.
    pub fn docx_id(self) -> &'static str {
        match self {
            ParaStyle::Normal => "Normal",
            ParaStyle::Title => "Title",
            ParaStyle::Subtitle => "Subtitle",
            ParaStyle::H1 => "Heading1",
            ParaStyle::H2 => "Heading2",
            ParaStyle::H3 => "Heading3",
            ParaStyle::H4 => "Heading4",
            ParaStyle::H5 => "Heading5",
            ParaStyle::H6 => "Heading6",
            ParaStyle::Quote => "Quote",
            ParaStyle::Code => "Code",
        }
    }
    /// Maps a style id or display name from Word/ODF/HTML to ours.
    pub fn from_name(name: &str) -> Option<ParaStyle> {
        let n: String = name.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_ascii_lowercase();
        Some(match n.as_str() {
            "normal" | "standard" | "textbody" | "bodytext" | "default" | "p" => ParaStyle::Normal,
            "title" => ParaStyle::Title,
            "subtitle" => ParaStyle::Subtitle,
            "heading1" | "h1" | "heading" => ParaStyle::H1,
            "heading2" | "h2" => ParaStyle::H2,
            "heading3" | "h3" => ParaStyle::H3,
            "heading4" | "h4" => ParaStyle::H4,
            "heading5" | "h5" => ParaStyle::H5,
            "heading6" | "h6" => ParaStyle::H6,
            "quote" | "intensequote" | "blockquote" | "blocktext" | "quotations" => ParaStyle::Quote,
            "code" | "htmlpreformatted" | "preformattedtext" | "sourcetext" | "pre" => ParaStyle::Code,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListKind {
    Bullet,
    Number,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListInfo {
    pub kind: ListKind,
    pub level: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paragraph {
    pub runs: Vec<Run>,
    pub style: ParaStyle,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list: Option<ListInfo>,
    /// Left indent in pt (on top of list indentation).
    #[serde(skip_serializing_if = "is_zero_f")]
    pub indent: f32,
    #[serde(skip_serializing_if = "is_zero_f")]
    pub first_line: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_before: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_after: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shading: Option<Color>,
    /// Starts on a new page.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub page_break_before: bool,
    /// Checklist state, when the paragraph is a task item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
}

fn is_zero_f(v: &f32) -> bool {
    *v == 0.0
}

impl Paragraph {
    pub fn new(text: &str) -> Paragraph {
        let mut p = Paragraph::default();
        if !text.is_empty() {
            p.runs.push(Run { text: text.into(), fmt: CharFmt::default() });
        }
        p
    }
    pub fn styled(style: ParaStyle, text: &str) -> Paragraph {
        Paragraph { style, ..Paragraph::new(text) }
    }
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }
    pub fn len(&self) -> usize {
        self.runs.iter().map(|r| r.text.chars().count()).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.runs.iter().all(|r| r.text.is_empty())
    }
    /// Run index and char offset inside it for a paragraph offset. `prefer_prev` picks the run that
    /// ends at the offset rather than the one that starts there.
    fn locate(&self, off: usize, prefer_prev: bool) -> Option<(usize, usize)> {
        let mut acc = 0;
        for (i, r) in self.runs.iter().enumerate() {
            let n = r.text.chars().count();
            if off < acc + n || (off == acc + n && prefer_prev) {
                return Some((i, off - acc));
            }
            acc += n;
        }
        None
    }
    /// The formatting a character typed at `off` would get.
    pub fn fmt_at(&self, off: usize) -> CharFmt {
        let r = if off == 0 { self.locate(0, false) } else { self.locate(off, true) };
        match r {
            Some((i, _)) => {
                let mut f = self.runs[i].fmt.clone();
                // don't extend links past their end
                if off > 0 && self.locate(off, false).map(|(j, _)| j) != Some(i) {
                    f.link = None;
                }
                f
            }
            None => self.runs.last().map(|r| CharFmt { link: None, ..r.fmt.clone() }).unwrap_or_default(),
        }
    }
    /// Splits runs so that `off` falls on a run boundary; returns the index of the run starting there.
    fn split_at_run(&mut self, off: usize) -> usize {
        let mut acc = 0;
        for i in 0..self.runs.len() {
            let n = self.runs[i].text.chars().count();
            if off == acc {
                return i;
            }
            if off < acc + n {
                let k = off - acc;
                let b = byte_idx(&self.runs[i].text, k);
                let tail = self.runs[i].text.split_off(b);
                let fmt = self.runs[i].fmt.clone();
                self.runs.insert(i + 1, Run { text: tail, fmt });
                return i + 1;
            }
            acc += n;
        }
        self.runs.len()
    }
    pub fn insert(&mut self, off: usize, text: &str, fmt: &CharFmt) {
        if text.is_empty() {
            return;
        }
        let i = self.split_at_run(off);
        if i > 0 && self.runs[i - 1].fmt == *fmt {
            self.runs[i - 1].text.push_str(text);
        } else if i < self.runs.len() && self.runs[i].fmt == *fmt {
            self.runs[i].text.insert_str(0, text);
        } else {
            self.runs.insert(i, Run { text: text.into(), fmt: fmt.clone() });
        }
        self.normalize();
    }
    pub fn delete(&mut self, from: usize, to: usize) {
        if to <= from {
            return;
        }
        let a = self.split_at_run(from);
        let b = self.split_at_run(to);
        self.runs.drain(a..b);
        self.normalize();
    }
    /// The formatted slice [from, to).
    pub fn slice(&self, from: usize, to: usize) -> Vec<Run> {
        let mut out = Vec::new();
        let mut acc = 0;
        for r in &self.runs {
            let n = r.text.chars().count();
            let s = from.max(acc);
            let e = to.min(acc + n);
            if s < e {
                let t: String = r.text.chars().skip(s - acc).take(e - s).collect();
                out.push(Run { text: t, fmt: r.fmt.clone() });
            }
            acc += n;
        }
        out
    }
    pub fn insert_runs(&mut self, off: usize, runs: &[Run]) {
        let i = self.split_at_run(off);
        for (k, r) in runs.iter().enumerate() {
            self.runs.insert(i + k, r.clone());
        }
        self.normalize();
    }
    /// Splits at `off`; `self` keeps the head, the returned paragraph (same paragraph formatting) the tail.
    pub fn split(&mut self, off: usize) -> Paragraph {
        let i = self.split_at_run(off);
        let tail = self.runs.split_off(i);
        let mut p = Paragraph { runs: tail, page_break_before: false, ..self.clone_format() };
        p.normalize();
        self.normalize();
        p
    }
    /// Paragraph-level formatting without runs.
    pub fn clone_format(&self) -> Paragraph {
        Paragraph { runs: vec![], ..self.clone() }
    }
    pub fn append(&mut self, other: Paragraph) {
        self.runs.extend(other.runs);
        self.normalize();
    }
    pub fn format_range(&mut self, from: usize, to: usize, f: &dyn Fn(&mut CharFmt)) {
        if to <= from {
            return;
        }
        let a = self.split_at_run(from);
        let b = self.split_at_run(to);
        for r in &mut self.runs[a..b] {
            f(&mut r.fmt);
        }
        self.normalize();
    }
    /// True when every character in the range satisfies `pred` (an empty range checks the typing format).
    pub fn range_all(&self, from: usize, to: usize, pred: &dyn Fn(&CharFmt) -> bool) -> bool {
        if from >= to {
            return pred(&self.fmt_at(from));
        }
        let s = self.slice(from, to);
        !s.is_empty() && s.iter().all(|r| pred(&r.fmt))
    }
    pub fn normalize(&mut self) {
        self.runs.retain(|r| !r.text.is_empty());
        let mut i = 1;
        while i < self.runs.len() {
            if self.runs[i].fmt == self.runs[i - 1].fmt {
                let t = std::mem::take(&mut self.runs[i].text);
                self.runs[i - 1].text.push_str(&t);
                self.runs.remove(i);
            } else {
                i += 1;
            }
        }
    }
}

pub fn byte_idx(s: &str, chars: usize) -> usize {
    s.char_indices().nth(chars).map(|(b, _)| b).unwrap_or(s.len())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TableCell {
    pub paras: Vec<Paragraph>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub colspan: u32,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub rowspan: u32,
    /// Covered by a neighbour's span.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub merged: bool,
}

fn one() -> u32 {
    1
}
fn is_one(v: &u32) -> bool {
    *v == 1
}

impl Default for TableCell {
    fn default() -> Self {
        TableCell { paras: vec![Paragraph::default()], fill: None, colspan: 1, rowspan: 1, merged: false }
    }
}

impl TableCell {
    pub fn text(&self, s: &str) -> TableCell {
        TableCell { paras: vec![Paragraph::new(s)], ..Default::default() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Table {
    pub rows: Vec<Vec<TableCell>>,
    /// Column widths in pt; empty means equal widths.
    #[serde(default)]
    pub col_widths: Vec<f32>,
    /// First row is a header row.
    #[serde(default)]
    pub header: bool,
    #[serde(default = "yes")]
    pub borders: bool,
    /// A table of contents made by References ▸ Table of Contents (rebuilt by Update Table).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub toc: bool,
}

fn yes() -> bool {
    true
}

impl Table {
    pub fn new(rows: usize, cols: usize) -> Table {
        Table {
            rows: (0..rows).map(|_| (0..cols).map(|_| TableCell::default()).collect()).collect(),
            col_widths: vec![],
            header: false,
            borders: true,
            toc: false,
        }
    }
    pub fn cols(&self) -> usize {
        self.rows.iter().map(|r| r.len()).max().unwrap_or(0)
    }
    /// Pads short rows so every row has the same number of cells.
    pub fn normalize(&mut self) {
        let c = self.cols().max(1);
        for r in &mut self.rows {
            while r.len() < c {
                r.push(TableCell::default());
            }
            for cell in r.iter_mut() {
                if cell.paras.is_empty() {
                    cell.paras.push(Paragraph::default());
                }
            }
        }
        if self.rows.is_empty() {
            self.rows.push(vec![TableCell::default()]);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Image {
    #[serde(with = "b64")]
    pub data: Vec<u8>,
    /// Display size in pt.
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub align: Align,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub alt: String,
}

impl Image {
    pub fn mime(&self) -> &'static str {
        affice_core::package::sniff_image(&self.data)
    }
    /// Pixel size read from the image header, when recognisable.
    pub fn natural_size(data: &[u8]) -> Option<(u32, u32)> {
        if data.starts_with(b"\x89PNG") && data.len() > 24 {
            let w = u32::from_be_bytes(data[16..20].try_into().ok()?);
            let h = u32::from_be_bytes(data[20..24].try_into().ok()?);
            return Some((w, h));
        }
        if data.starts_with(&[0xFF, 0xD8]) {
            let mut i = 2;
            while i + 9 < data.len() {
                if data[i] != 0xFF {
                    i += 1;
                    continue;
                }
                let marker = data[i + 1];
                let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
                if (0xC0..=0xCF).contains(&marker) && marker != 0xC4 && marker != 0xC8 && marker != 0xCC {
                    let h = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
                    let w = u16::from_be_bytes([data[i + 7], data[i + 8]]) as u32;
                    return Some((w, h));
                }
                i += 2 + len;
            }
        }
        if data.starts_with(b"GIF8") && data.len() > 10 {
            return Some((u16::from_le_bytes([data[6], data[7]]) as u32, u16::from_le_bytes([data[8], data[9]]) as u32));
        }
        if data.starts_with(b"BM") && data.len() > 26 {
            let w = i32::from_le_bytes(data[18..22].try_into().ok()?);
            let h = i32::from_le_bytes(data[22..26].try_into().ok()?);
            return Some((w.unsigned_abs(), h.unsigned_abs()));
        }
        None
    }
    /// An image sized to fit `max_w` pt, using its natural size at 96 dpi.
    pub fn from_bytes(data: Vec<u8>, max_w: f32) -> Image {
        let (w, h) = Image::natural_size(&data).unwrap_or((400, 300));
        let mut wpt = w as f32 * 0.75;
        let mut hpt = h as f32 * 0.75;
        if wpt > max_w {
            hpt *= max_w / wpt;
            wpt = max_w;
        }
        Image { data, width: wpt, height: hpt, align: Align::Left, alt: String::new() }
    }
}

pub(crate) mod b64 {
    use base64::Engine;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&base64::engine::general_purpose::STANDARD.encode(v))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let s = String::deserialize(d)?;
        base64::engine::general_purpose::STANDARD.decode(s).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Block {
    Para(Paragraph),
    Table(Table),
    Image(Image),
    PageBreak,
    Rule,
}

impl Block {
    pub fn para(&self) -> Option<&Paragraph> {
        if let Block::Para(p) = self {
            Some(p)
        } else {
            None
        }
    }
    pub fn para_mut(&mut self) -> Option<&mut Paragraph> {
        if let Block::Para(p) = self {
            Some(p)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Margins {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

/// Page size and margins, in inches.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageSetup {
    pub size: String,
    pub width: f32,
    pub height: f32,
    pub landscape: bool,
    pub margins: Margins,
}

pub struct PaperSize {
    pub id: &'static str,
    pub label: &'static str,
    pub width: f32,
    pub height: f32,
}

pub const PAPER_SIZES: &[PaperSize] = &[
    PaperSize { id: "letter", label: "Letter (8.5 × 11 in)", width: 8.5, height: 11.0 },
    PaperSize { id: "legal", label: "Legal (8.5 × 14 in)", width: 8.5, height: 14.0 },
    PaperSize { id: "a4", label: "A4 (21 × 29.7 cm)", width: 8.2677, height: 11.6929 },
    PaperSize { id: "a5", label: "A5 (14.8 × 21 cm)", width: 5.8268, height: 8.2677 },
    PaperSize { id: "a3", label: "A3 (29.7 × 42 cm)", width: 11.6929, height: 16.5354 },
    PaperSize { id: "b5", label: "B5 (17.6 × 25 cm)", width: 6.9291, height: 9.8425 },
    PaperSize { id: "executive", label: "Executive (7.25 × 10.5 in)", width: 7.25, height: 10.5 },
    PaperSize { id: "tabloid", label: "Tabloid (11 × 17 in)", width: 11.0, height: 17.0 },
];

pub const MARGIN_PRESETS: &[(&str, Margins)] = &[
    ("Normal", Margins { top: 1.0, right: 1.0, bottom: 1.0, left: 1.0 }),
    ("Narrow", Margins { top: 0.5, right: 0.5, bottom: 0.5, left: 0.5 }),
    ("Moderate", Margins { top: 1.0, right: 0.75, bottom: 1.0, left: 0.75 }),
    ("Wide", Margins { top: 1.0, right: 2.0, bottom: 1.0, left: 2.0 }),
];

impl Default for PageSetup {
    fn default() -> Self {
        let letter = matches!(std::env::var("LANG").unwrap_or_default().split(['.', '_']).nth(1), Some("US" | "CA" | "MX" | "PH"));
        let p = if letter { &PAPER_SIZES[0] } else { &PAPER_SIZES[2] };
        PageSetup { size: p.id.into(), width: p.width, height: p.height, landscape: false, margins: MARGIN_PRESETS[0].1 }
    }
}

impl PageSetup {
    /// Page width and height in pt, honouring orientation.
    pub fn dims_pt(&self) -> (f32, f32) {
        let (w, h) = if self.landscape { (self.height, self.width) } else { (self.width, self.height) };
        (w * 72.0, h * 72.0)
    }
    pub fn content_width_pt(&self) -> f32 {
        self.dims_pt().0 - (self.margins.left + self.margins.right) * 72.0
    }
    pub fn content_height_pt(&self) -> f32 {
        self.dims_pt().1 - (self.margins.top + self.margins.bottom) * 72.0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HeaderFooter {
    pub left: String,
    pub center: String,
    pub right: String,
}

impl HeaderFooter {
    pub fn is_empty(&self) -> bool {
        self.left.is_empty() && self.center.is_empty() && self.right.is_empty()
    }
}

/// Font and spacing for one paragraph style.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StyleDef {
    pub font: String,
    pub size: f32,
    pub color: Color,
    pub bold: bool,
    pub italic: bool,
    pub before: f32,
    pub after: f32,
    pub line: f32,
    pub align: Align,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StyleSet {
    #[default]
    Standard,
    Classic,
    Modern,
    Academic,
}

impl StyleSet {
    pub const ALL: [StyleSet; 4] = [StyleSet::Standard, StyleSet::Classic, StyleSet::Modern, StyleSet::Academic];
    pub fn label(self) -> &'static str {
        match self {
            StyleSet::Standard => "Standard",
            StyleSet::Classic => "Classic (serif)",
            StyleSet::Modern => "Modern",
            StyleSet::Academic => "Academic (double-spaced)",
        }
    }
    pub fn def(self, s: ParaStyle) -> StyleDef {
        let (body, head, accent) = match self {
            StyleSet::Standard => ("Carlito", "Carlito", Color::rgb(0x2f, 0x54, 0x96)),
            StyleSet::Classic => ("Caladea", "Caladea", Color::rgb(0x17, 0x36, 0x5d)),
            StyleSet::Modern => ("Inter", "Inter", Color::rgb(0x1f, 0x1f, 0x1f)),
            StyleSet::Academic => ("Caladea", "Caladea", Color::BLACK),
        };
        let academic = self == StyleSet::Academic;
        let normal = StyleDef {
            font: body.into(),
            size: if academic { 12.0 } else { 11.0 },
            color: Color::BLACK,
            bold: false,
            italic: false,
            before: 0.0,
            after: if academic { 0.0 } else { 8.0 },
            line: if academic { 2.0 } else { 1.15 },
            align: Align::Left,
        };
        let h = |size: f32, before: f32, after: f32, bold: bool, color: Color| StyleDef {
            font: head.into(),
            size: if academic { 12.0 } else { size },
            color,
            bold: bold || academic || self != StyleSet::Standard,
            italic: false,
            before: if academic { 0.0 } else { before },
            after: if academic { 0.0 } else { after },
            line: if academic { 2.0 } else { 1.1 },
            align: Align::Left,
        };
        match s {
            ParaStyle::Normal => normal,
            ParaStyle::Title => StyleDef {
                size: if academic { 12.0 } else { 26.0 },
                line: if academic { 2.0 } else { 1.05 },
                after: if academic { 0.0 } else { 4.0 },
                font: head.into(),
                align: if academic { Align::Center } else { Align::Left },
                bold: academic,
                ..normal
            },
            ParaStyle::Subtitle => StyleDef {
                size: if academic { 12.0 } else { 13.0 },
                color: if academic { Color::BLACK } else { Color::rgb(0x59, 0x59, 0x59) },
                after: if academic { 0.0 } else { 12.0 },
                align: if academic { Align::Center } else { Align::Left },
                ..normal
            },
            ParaStyle::H1 => StyleDef { align: if academic { Align::Center } else { Align::Left }, ..h(16.0, 16.0, 4.0, false, accent) },
            ParaStyle::H2 => h(13.0, 10.0, 3.0, false, accent),
            ParaStyle::H3 => h(12.0, 8.0, 2.0, false, if academic { Color::BLACK } else { Color::rgb(0x1f, 0x37, 0x63) }),
            ParaStyle::H4 => StyleDef { italic: true, ..h(11.0, 6.0, 2.0, true, accent) },
            ParaStyle::H5 => h(11.0, 6.0, 2.0, true, accent),
            ParaStyle::H6 => StyleDef { italic: true, ..h(11.0, 6.0, 2.0, false, accent) },
            ParaStyle::Quote => StyleDef { italic: true, color: Color::rgb(0x40, 0x40, 0x40), before: 8.0, after: 8.0, ..normal },
            ParaStyle::Code => StyleDef { font: "Liberation Mono".into(), size: 10.0, after: 0.0, line: 1.2, ..normal },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocSettings {
    pub page: PageSetup,
    pub header: HeaderFooter,
    pub footer: HeaderFooter,
    pub different_first_page: bool,
    pub style_set: StyleSet,
    pub page_color: Option<Color>,
    pub watermark: String,
    pub title: String,
    pub author: String,
    pub subject: String,
    pub keywords: String,
}

impl Default for DocSettings {
    fn default() -> Self {
        DocSettings {
            page: PageSetup::default(),
            header: HeaderFooter::default(),
            footer: HeaderFooter::default(),
            different_first_page: false,
            style_set: StyleSet::Standard,
            page_color: None,
            watermark: String::new(),
            title: String::new(),
            author: String::new(),
            subject: String::new(),
            keywords: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub author: String,
    pub date: String,
    pub text: String,
    /// The commented text, for display (comments are not anchored to ranges).
    #[serde(default)]
    pub quote: String,
    #[serde(default)]
    pub resolved: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Document {
    pub settings: DocSettings,
    pub blocks: Vec<Block>,
    pub comments: Vec<Comment>,
}

impl Default for Document {
    fn default() -> Self {
        Document { settings: DocSettings::default(), blocks: vec![Block::Para(Paragraph::default())], comments: vec![] }
    }
}

impl Document {
    pub fn from_paragraphs(ps: Vec<Paragraph>) -> Document {
        let mut d = Document { blocks: ps.into_iter().map(Block::Para).collect(), ..Default::default() };
        d.ensure_editable();
        d
    }
    /// Makes sure the document starts and ends with a paragraph and tables are rectangular,
    /// so the caret always has somewhere to go.
    pub fn ensure_editable(&mut self) {
        if !matches!(self.blocks.last(), Some(Block::Para(_))) {
            self.blocks.push(Block::Para(Paragraph::default()));
        }
        for b in &mut self.blocks {
            if let Block::Table(t) = b {
                t.normalize();
            }
        }
    }
    /// Plain text, one line per paragraph; tables are tab-separated.
    pub fn plain_text(&self) -> String {
        let mut out = Vec::new();
        for b in &self.blocks {
            match b {
                Block::Para(p) => {
                    let prefix = match p.list {
                        Some(ListInfo { kind: ListKind::Bullet, level }) => format!("{}• ", "  ".repeat(level as usize)),
                        Some(ListInfo { kind: ListKind::Number, level }) => format!("{}- ", "  ".repeat(level as usize)),
                        None => String::new(),
                    };
                    out.push(prefix + &p.text())
                }
                Block::Table(t) => {
                    for r in &t.rows {
                        out.push(r.iter().map(|c| c.paras.iter().map(|p| p.text()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\t"));
                    }
                }
                Block::Image(i) => out.push(if i.alt.is_empty() { String::new() } else { format!("[{}]", i.alt) }),
                Block::PageBreak => out.push("\u{c}".into()),
                Block::Rule => out.push("----".into()),
            }
        }
        out.join("\n")
    }
    pub fn word_count(&self) -> (usize, usize) {
        let t = self.plain_text();
        (t.split_whitespace().count(), t.chars().filter(|c| !c.is_whitespace()).count())
    }
    /// Headings for the outline/navigation pane: (block index, level, text).
    pub fn outline(&self) -> Vec<(usize, u8, String)> {
        self.blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                let p = b.para()?;
                let lvl = p.style.heading_level().or(if p.style == ParaStyle::Title { Some(0) } else { None })?;
                Some((i, lvl, p.text()))
            })
            .filter(|(_, _, t)| !t.trim().is_empty())
            .collect()
    }
    /// Number shown for each numbered list paragraph (by block index); restarts after non-list blocks.
    pub fn list_numbers(&self) -> Vec<Option<String>> {
        let mut counters = [0u32; 9];
        let mut kinds: [Option<ListKind>; 9] = [None; 9];
        let mut out = Vec::with_capacity(self.blocks.len());
        for b in &self.blocks {
            match b.para().and_then(|p| p.list) {
                Some(ListInfo { kind, level }) => {
                    let l = (level as usize).min(8);
                    if kinds[l] != Some(kind) {
                        counters[l] = 0;
                        kinds[l] = Some(kind);
                    }
                    counters[l] += 1;
                    for c in &mut counters[l + 1..] {
                        *c = 0;
                    }
                    for k in &mut kinds[l + 1..] {
                        *k = None;
                    }
                    out.push(Some(match kind {
                        ListKind::Bullet => ["•", "◦", "▪"][l % 3].to_string(),
                        ListKind::Number => list_label(counters[l], l),
                    }));
                }
                None => {
                    if !matches!(b, Block::Para(p) if p.is_empty()) {
                        counters = [0; 9];
                        kinds = [None; 9];
                    }
                    out.push(None)
                }
            }
        }
        out
    }
}

/// "1.", "a.", "i." by level.
pub fn list_label(n: u32, level: usize) -> String {
    match level % 3 {
        0 => format!("{n}."),
        1 => {
            let mut s = String::new();
            let mut k = n;
            while k > 0 {
                k -= 1;
                s.insert(0, (b'a' + (k % 26) as u8) as char);
                k /= 26;
            }
            format!("{s}.")
        }
        _ => format!("{}.", roman(n).to_lowercase()),
    }
}

pub fn roman(mut n: u32) -> String {
    const T: [(u32, &str); 13] =
        [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];
    let mut s = String::new();
    for (v, r) in T {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

/// Replaces {PAGE}, {PAGES}, {DATE} and {TITLE} in header and footer text.
pub fn expand_fields(text: &str, page: usize, pages: usize, title: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        let end = after.find('}');
        let token = end.map(|e| after[1..e].to_ascii_uppercase());
        match token.as_deref() {
            Some("PAGE") => out.push_str(&page.to_string()),
            Some("PAGES") => out.push_str(&pages.to_string()),
            Some("DATE") => out.push_str(&today()),
            Some("TITLE") => out.push_str(title),
            _ => {
                out.push('{');
                rest = &after[1..];
                continue;
            }
        }
        rest = &after[end.unwrap() + 1..];
    }
    out.push_str(rest);
    out
}

fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = (secs / 86400) as i64;
    // civil-from-days (Howard Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn para_editing() {
        let mut p = Paragraph::new("Hello world");
        let bold = CharFmt { bold: true, ..Default::default() };
        p.format_range(6, 11, &|f| f.bold = true);
        assert_eq!(p.runs.len(), 2);
        assert!(p.fmt_at(11).bold);
        assert!(!p.fmt_at(6).bold);
        p.insert(11, "!", &bold);
        assert_eq!(p.text(), "Hello world!");
        assert_eq!(p.runs.len(), 2);
        let tail = p.split(5);
        assert_eq!(p.text(), "Hello");
        assert_eq!(tail.text(), " world!");
        p.append(tail);
        p.delete(0, 6);
        assert_eq!(p.text(), "world!");
        assert_eq!(p.runs.len(), 1);
        assert!(p.range_all(0, 6, &|f| f.bold));
    }
    #[test]
    fn numbering() {
        let mut d = Document::default();
        d.blocks.clear();
        for i in 0..3 {
            let mut p = Paragraph::new("x");
            p.list = Some(ListInfo { kind: ListKind::Number, level: if i == 1 { 1 } else { 0 } });
            d.blocks.push(Block::Para(p));
        }
        let n = d.list_numbers();
        assert_eq!(n[0].as_deref(), Some("1."));
        assert_eq!(n[1].as_deref(), Some("a."));
        assert_eq!(n[2].as_deref(), Some("2."));
        assert_eq!(expand_fields("Page {PAGE} of {pages} {x}", 2, 5, ""), "Page 2 of 5 {x}");
    }
}
