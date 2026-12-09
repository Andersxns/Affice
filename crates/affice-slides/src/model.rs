//! Presentation model. Geometry is in CSS pixels on the slide canvas (1280 × 720 by default).

use affice_core::Color;
use serde::{Deserialize, Serialize};

pub const DEFAULT_W: f32 = 1280.0;
pub const DEFAULT_H: f32 = 720.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum ThemeSlot {
    Background,
    Text,
    Background2,
    Text2,
    Accent1,
    Accent2,
    Accent3,
    Accent4,
    Accent5,
    Accent6,
    Link,
}

impl ThemeSlot {
    pub const ALL: [ThemeSlot; 11] = [
        ThemeSlot::Background,
        ThemeSlot::Text,
        ThemeSlot::Background2,
        ThemeSlot::Text2,
        ThemeSlot::Accent1,
        ThemeSlot::Accent2,
        ThemeSlot::Accent3,
        ThemeSlot::Accent4,
        ThemeSlot::Accent5,
        ThemeSlot::Accent6,
        ThemeSlot::Link,
    ];
    pub fn ooxml(self) -> &'static str {
        match self {
            ThemeSlot::Background => "bg1",
            ThemeSlot::Text => "tx1",
            ThemeSlot::Background2 => "bg2",
            ThemeSlot::Text2 => "tx2",
            ThemeSlot::Accent1 => "accent1",
            ThemeSlot::Accent2 => "accent2",
            ThemeSlot::Accent3 => "accent3",
            ThemeSlot::Accent4 => "accent4",
            ThemeSlot::Accent5 => "accent5",
            ThemeSlot::Accent6 => "accent6",
            ThemeSlot::Link => "hlink",
        }
    }
    pub fn from_ooxml(s: &str) -> Option<ThemeSlot> {
        Some(match s {
            "bg1" | "lt1" => ThemeSlot::Background,
            "tx1" | "dk1" => ThemeSlot::Text,
            "bg2" | "lt2" => ThemeSlot::Background2,
            "tx2" | "dk2" => ThemeSlot::Text2,
            "accent1" => ThemeSlot::Accent1,
            "accent2" => ThemeSlot::Accent2,
            "accent3" => ThemeSlot::Accent3,
            "accent4" => ThemeSlot::Accent4,
            "accent5" => ThemeSlot::Accent5,
            "accent6" => ThemeSlot::Accent6,
            "hlink" | "folHlink" => ThemeSlot::Link,
            _ => return None,
        })
    }
}

/// A colour that is either fixed or follows the theme (with a brightness shift −1..1).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Paint {
    Rgb(Color),
    Theme(ThemeSlot, f32),
}

impl Paint {
    pub fn theme(slot: ThemeSlot) -> Paint {
        Paint::Theme(slot, 0.0)
    }
    pub fn resolve(&self, theme: &Theme) -> Color {
        match *self {
            Paint::Rgb(c) => c,
            Paint::Theme(s, b) => {
                let c = theme.color(s);
                if b > 0.0 {
                    c.lerp(Color::WHITE, b)
                } else if b < 0.0 {
                    c.lerp(Color::BLACK, -b)
                } else {
                    c
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    pub name: String,
    pub colors: Vec<Color>, // indexed by ThemeSlot order
    pub major_font: String,
    pub minor_font: String,
}

impl Theme {
    pub fn color(&self, s: ThemeSlot) -> Color {
        let i = ThemeSlot::ALL.iter().position(|x| *x == s).unwrap_or(0);
        self.colors.get(i).copied().unwrap_or(Color::BLACK)
    }
    pub fn set(&mut self, s: ThemeSlot, c: Color) {
        let i = ThemeSlot::ALL.iter().position(|x| *x == s).unwrap_or(0);
        while self.colors.len() <= i {
            self.colors.push(Color::BLACK);
        }
        self.colors[i] = c;
    }
    fn make(name: &str, hex: [&str; 11], major: &str, minor: &str) -> Theme {
        Theme { name: name.into(), colors: hex.iter().map(|h| Color::parse(h).unwrap()).collect(), major_font: major.into(), minor_font: minor.into() }
    }
    /// The built-in designs: restrained palettes, readable type.
    pub fn builtin() -> Vec<Theme> {
        vec![
            Theme::make(
                "Plain",
                ["#ffffff", "#1a1a1a", "#efefef", "#2b3a4a", "#2f5c8a", "#c0632b", "#4b7f3a", "#7a5a9e", "#2b8a8a", "#a33b3b", "#2f5c8a"],
                "Carlito",
                "Carlito",
            ),
            Theme::make(
                "Paper",
                ["#faf8f3", "#2a2723", "#ece7dc", "#4a3f33", "#8c5a2b", "#5b7553", "#a0522d", "#56708a", "#8a7a3b", "#7a3b4a", "#8c5a2b"],
                "Caladea",
                "Carlito",
            ),
            Theme::make(
                "Slate",
                ["#22272e", "#e6e6e6", "#2d333b", "#adbac7", "#6cb6ff", "#f69d50", "#8ddb8c", "#dcbdfb", "#96d0ff", "#f47067", "#6cb6ff"],
                "Inter",
                "Inter",
            ),
            Theme::make(
                "Ledger",
                ["#ffffff", "#202020", "#f1f1ee", "#1f3d2b", "#2e6b45", "#b08d2e", "#3d5a80", "#8a4f3a", "#5d7d6a", "#6a6a6a", "#2e6b45"],
                "Caladea",
                "Caladea",
            ),
            Theme::make(
                "Harbor",
                ["#ffffff", "#17212b", "#e9eef2", "#17324d", "#1f5f8b", "#d1813a", "#2e7d6b", "#5b5ea6", "#c44e52", "#6b8e23", "#1f5f8b"],
                "Inter",
                "Carlito",
            ),
            Theme::make(
                "Graphite",
                ["#f4f4f4", "#111111", "#e0e0e0", "#333333", "#444444", "#888888", "#b5462e", "#2c6e91", "#666666", "#a0a0a0", "#2c6e91"],
                "Inter",
                "Inter",
            ),
        ]
    }
}

impl Default for Theme {
    fn default() -> Self {
        Theme::builtin().remove(0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Fill {
    None,
    Solid(Paint),
    /// Linear gradient: stops (position 0..1, colour), angle in degrees (0 = left→right).
    Gradient(Vec<(f32, Paint)>, f32),
    Image(#[serde(with = "b64")] Vec<u8>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dash {
    #[default]
    Solid,
    Dash,
    Dot,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Arrow {
    #[default]
    None,
    Triangle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub paint: Paint,
    pub width: f32,
    #[serde(default)]
    pub dash: Dash,
    #[serde(default)]
    pub head: Arrow,
    #[serde(default)]
    pub tail: Arrow,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextRun {
    pub text: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub strike: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// pt
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Paint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

impl TextRun {
    pub fn plain(text: &str) -> TextRun {
        TextRun { text: text.into(), ..Default::default() }
    }
    pub fn same_format(&self, o: &TextRun) -> bool {
        TextRun { text: String::new(), ..self.clone() } == TextRun { text: String::new(), ..o.clone() }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Bullet {
    Char(String),
    Number,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextPara {
    pub runs: Vec<TextRun>,
    pub align: HAlign,
    pub level: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bullet: Option<Bullet>,
    /// Line spacing multiple.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<f32>,
    /// pt
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<f32>,
}

impl TextPara {
    pub fn new(text: &str) -> TextPara {
        TextPara { runs: if text.is_empty() { vec![] } else { vec![TextRun::plain(text)] }, ..Default::default() }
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
    pub fn normalize(&mut self) {
        self.runs.retain(|r| !r.text.is_empty());
        let mut i = 1;
        while i < self.runs.len() {
            if self.runs[i].same_format(&self.runs[i - 1]) {
                let t = std::mem::take(&mut self.runs[i].text);
                self.runs[i - 1].text.push_str(&t);
                self.runs.remove(i);
            } else {
                i += 1;
            }
        }
    }
    fn split_at_run(&mut self, off: usize) -> usize {
        let mut acc = 0;
        for i in 0..self.runs.len() {
            let n = self.runs[i].text.chars().count();
            if off == acc {
                return i;
            }
            if off < acc + n {
                let b = self.runs[i].text.char_indices().nth(off - acc).map(|(b, _)| b).unwrap();
                let tail = self.runs[i].text.split_off(b);
                let mut r = self.runs[i].clone();
                r.text = tail;
                self.runs.insert(i + 1, r);
                return i + 1;
            }
            acc += n;
        }
        self.runs.len()
    }
    /// Formatting a character typed at `off` gets.
    pub fn fmt_at(&self, off: usize) -> TextRun {
        let mut acc = 0;
        let mut last = None;
        for r in &self.runs {
            let n = r.text.chars().count();
            if off <= acc + n && (off > acc || acc == 0) {
                return TextRun { text: String::new(), ..r.clone() };
            }
            acc += n;
            last = Some(r);
        }
        last.map(|r| TextRun { text: String::new(), link: None, ..r.clone() }).unwrap_or_default()
    }
    pub fn insert(&mut self, off: usize, text: &str, fmt: &TextRun) {
        let i = self.split_at_run(off);
        self.runs.insert(i, TextRun { text: text.into(), ..fmt.clone() });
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
    pub fn split(&mut self, off: usize) -> TextPara {
        let i = self.split_at_run(off);
        let tail = self.runs.split_off(i);
        let mut p = TextPara { runs: tail, ..self.clone_format() };
        p.normalize();
        self.normalize();
        p
    }
    pub fn clone_format(&self) -> TextPara {
        TextPara { runs: vec![], ..self.clone() }
    }
    pub fn format_range(&mut self, from: usize, to: usize, f: &dyn Fn(&mut TextRun)) {
        if to <= from {
            return;
        }
        let a = self.split_at_run(from);
        let b = self.split_at_run(to);
        for r in &mut self.runs[a..b] {
            f(r);
        }
        self.normalize();
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextBody {
    pub paras: Vec<TextPara>,
    #[serde(default)]
    pub anchor: VAlign,
    /// Left, top, right, bottom padding in px.
    #[serde(default = "default_inset")]
    pub inset: [f32; 4],
    /// Shrink text to fit the box.
    #[serde(default)]
    pub shrink: bool,
    /// Font scale applied by autofit (1.0 = none).
    #[serde(default = "one")]
    pub scale: f32,
    #[serde(default = "yes")]
    pub wrap: bool,
}

fn default_inset() -> [f32; 4] {
    [9.6, 4.8, 9.6, 4.8]
}
fn one() -> f32 {
    1.0
}
fn yes() -> bool {
    true
}

impl Default for TextBody {
    fn default() -> Self {
        TextBody { paras: vec![TextPara::default()], anchor: VAlign::Top, inset: default_inset(), shrink: false, scale: 1.0, wrap: true }
    }
}

impl TextBody {
    pub fn plain(text: &str) -> TextBody {
        TextBody { paras: text.split('\n').map(TextPara::new).collect(), ..Default::default() }
    }
    pub fn text(&self) -> String {
        self.paras.iter().map(|p| p.text()).collect::<Vec<_>>().join("\n")
    }
    pub fn is_empty(&self) -> bool {
        self.paras.iter().all(|p| p.is_empty())
    }
}

/// Preset shape geometries (named after their DrawingML presets).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum Geom {
    #[default]
    Rect,
    RoundRect,
    Ellipse,
    Triangle,
    RtTriangle,
    Diamond,
    Parallelogram,
    Trapezoid,
    Pentagon,
    Hexagon,
    Octagon,
    Star5,
    RightArrow,
    LeftArrow,
    UpArrow,
    DownArrow,
    Chevron,
    HomePlate,
    Line,
    Plus,
    Heart,
    Cloud,
    WedgeRectCallout,
}

impl Geom {
    pub const ALL: [Geom; 23] = [
        Geom::Rect,
        Geom::RoundRect,
        Geom::Ellipse,
        Geom::Triangle,
        Geom::RtTriangle,
        Geom::Diamond,
        Geom::Parallelogram,
        Geom::Trapezoid,
        Geom::Pentagon,
        Geom::Hexagon,
        Geom::Octagon,
        Geom::Star5,
        Geom::RightArrow,
        Geom::LeftArrow,
        Geom::UpArrow,
        Geom::DownArrow,
        Geom::Chevron,
        Geom::HomePlate,
        Geom::Line,
        Geom::Plus,
        Geom::Heart,
        Geom::Cloud,
        Geom::WedgeRectCallout,
    ];
    pub fn prst(self) -> &'static str {
        match self {
            Geom::Rect => "rect",
            Geom::RoundRect => "roundRect",
            Geom::Ellipse => "ellipse",
            Geom::Triangle => "triangle",
            Geom::RtTriangle => "rtTriangle",
            Geom::Diamond => "diamond",
            Geom::Parallelogram => "parallelogram",
            Geom::Trapezoid => "trapezoid",
            Geom::Pentagon => "pentagon",
            Geom::Hexagon => "hexagon",
            Geom::Octagon => "octagon",
            Geom::Star5 => "star5",
            Geom::RightArrow => "rightArrow",
            Geom::LeftArrow => "leftArrow",
            Geom::UpArrow => "upArrow",
            Geom::DownArrow => "downArrow",
            Geom::Chevron => "chevron",
            Geom::HomePlate => "homePlate",
            Geom::Line => "line",
            Geom::Plus => "plus",
            Geom::Heart => "heart",
            Geom::Cloud => "cloud",
            Geom::WedgeRectCallout => "wedgeRectCallout",
        }
    }
    pub fn from_prst(s: &str) -> Option<Geom> {
        Geom::ALL.iter().copied().find(|g| g.prst() == s).or(match s {
            "straightConnector1" | "bentConnector2" | "bentConnector3" | "curvedConnector3" => Some(Geom::Line),
            "flowChartProcess" | "snip1Rect" | "snip2SameRect" | "round1Rect" | "frame" => Some(Geom::Rect),
            "flowChartAlternateProcess" | "round2SameRect" => Some(Geom::RoundRect),
            "flowChartConnector" | "donut" | "pie" | "chord" | "arc" => Some(Geom::Ellipse),
            "flowChartDecision" => Some(Geom::Diamond),
            "wedgeRoundRectCallout" | "wedgeEllipseCallout" => Some(Geom::WedgeRectCallout),
            "star4" | "star6" | "star7" | "star8" | "star10" | "star12" => Some(Geom::Star5),
            "notchedRightArrow" | "stripedRightArrow" => Some(Geom::RightArrow),
            "mathPlus" => Some(Geom::Plus),
            _ => None,
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            Geom::Rect => "Rectangle",
            Geom::RoundRect => "Rounded rectangle",
            Geom::Ellipse => "Oval",
            Geom::Triangle => "Triangle",
            Geom::RtTriangle => "Right triangle",
            Geom::Diamond => "Diamond",
            Geom::Parallelogram => "Parallelogram",
            Geom::Trapezoid => "Trapezoid",
            Geom::Pentagon => "Pentagon",
            Geom::Hexagon => "Hexagon",
            Geom::Octagon => "Octagon",
            Geom::Star5 => "Star",
            Geom::RightArrow => "Right arrow",
            Geom::LeftArrow => "Left arrow",
            Geom::UpArrow => "Up arrow",
            Geom::DownArrow => "Down arrow",
            Geom::Chevron => "Chevron",
            Geom::HomePlate => "Pentagon arrow",
            Geom::Line => "Line",
            Geom::Plus => "Plus",
            Geom::Heart => "Heart",
            Geom::Cloud => "Cloud",
            Geom::WedgeRectCallout => "Callout",
        }
    }
    /// Outline as closed polygons in a unit box (0..1), curves flattened. `Line` is an open polyline.
    pub fn outline(self, w: f32, h: f32) -> Vec<(f32, f32)> {
        use std::f32::consts::PI;
        let pts = |v: &[(f32, f32)]| v.to_vec();
        let r = (w.min(h) * 0.16667).max(0.0);
        match self {
            Geom::Rect => pts(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
            Geom::RoundRect => {
                let (rx, ry) = (r / w.max(1.0), r / h.max(1.0));
                let mut v = Vec::new();
                for (cx, cy, a0) in [(1.0 - rx, ry, -90.0f32), (1.0 - rx, 1.0 - ry, 0.0), (rx, 1.0 - ry, 90.0), (rx, ry, 180.0)] {
                    for k in 0..=8 {
                        let a = (a0 + k as f32 * 90.0 / 8.0) * PI / 180.0;
                        v.push((cx + rx * a.cos(), cy + ry * a.sin()));
                    }
                }
                v
            }
            Geom::Ellipse | Geom::Cloud => (0..64)
                .map(|k| {
                    let a = k as f32 / 64.0 * 2.0 * PI;
                    let wob = if self == Geom::Cloud { 1.0 + 0.06 * (a * 9.0).cos() } else { 1.0 };
                    (0.5 + 0.5 * wob * a.cos(), 0.5 + 0.5 * wob * a.sin())
                })
                .collect(),
            Geom::Triangle => pts(&[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)]),
            Geom::RtTriangle => pts(&[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
            Geom::Diamond => pts(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]),
            Geom::Parallelogram => pts(&[(0.25, 0.0), (1.0, 0.0), (0.75, 1.0), (0.0, 1.0)]),
            Geom::Trapezoid => pts(&[(0.25, 0.0), (0.75, 0.0), (1.0, 1.0), (0.0, 1.0)]),
            Geom::Pentagon => (0..5)
                .map(|k| {
                    let a = (-90.0 + k as f32 * 72.0) * PI / 180.0;
                    (0.5 + 0.5 * a.cos(), 0.53 + 0.53 * a.sin())
                })
                .collect(),
            Geom::Hexagon => pts(&[(0.25, 0.0), (0.75, 0.0), (1.0, 0.5), (0.75, 1.0), (0.25, 1.0), (0.0, 0.5)]),
            Geom::Octagon => pts(&[(0.29, 0.0), (0.71, 0.0), (1.0, 0.29), (1.0, 0.71), (0.71, 1.0), (0.29, 1.0), (0.0, 0.71), (0.0, 0.29)]),
            Geom::Star5 => (0..10)
                .map(|k| {
                    let a = (-90.0 + k as f32 * 36.0) * PI / 180.0;
                    let rr = if k % 2 == 0 { 0.5 } else { 0.19 };
                    (0.5 + rr * a.cos(), 0.52 + rr * 1.05 * a.sin())
                })
                .collect(),
            Geom::RightArrow => pts(&[(0.0, 0.25), (0.6, 0.25), (0.6, 0.0), (1.0, 0.5), (0.6, 1.0), (0.6, 0.75), (0.0, 0.75)]),
            Geom::LeftArrow => pts(&[(1.0, 0.25), (0.4, 0.25), (0.4, 0.0), (0.0, 0.5), (0.4, 1.0), (0.4, 0.75), (1.0, 0.75)]),
            Geom::UpArrow => pts(&[(0.25, 1.0), (0.25, 0.4), (0.0, 0.4), (0.5, 0.0), (1.0, 0.4), (0.75, 0.4), (0.75, 1.0)]),
            Geom::DownArrow => pts(&[(0.25, 0.0), (0.25, 0.6), (0.0, 0.6), (0.5, 1.0), (1.0, 0.6), (0.75, 0.6), (0.75, 0.0)]),
            Geom::Chevron => pts(&[(0.0, 0.0), (0.75, 0.0), (1.0, 0.5), (0.75, 1.0), (0.0, 1.0), (0.25, 0.5)]),
            Geom::HomePlate => pts(&[(0.0, 0.0), (0.8, 0.0), (1.0, 0.5), (0.8, 1.0), (0.0, 1.0)]),
            Geom::Line => pts(&[(0.0, 0.0), (1.0, 1.0)]),
            Geom::Plus => pts(&[
                (0.33, 0.0),
                (0.67, 0.0),
                (0.67, 0.33),
                (1.0, 0.33),
                (1.0, 0.67),
                (0.67, 0.67),
                (0.67, 1.0),
                (0.33, 1.0),
                (0.33, 0.67),
                (0.0, 0.67),
                (0.0, 0.33),
                (0.33, 0.33),
            ]),
            Geom::Heart => (0..64)
                .map(|k| {
                    let t = k as f32 / 64.0 * 2.0 * PI;
                    let x = 16.0 * t.sin().powi(3);
                    let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
                    (0.5 + x / 34.0, 0.42 - y / 30.0)
                })
                .collect(),
            Geom::WedgeRectCallout => pts(&[(0.0, 0.0), (1.0, 0.0), (1.0, 0.8), (0.4, 0.8), (0.2, 1.0), (0.25, 0.8), (0.0, 0.8)]),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub geom: Geom,
    /// Custom outline (freeform) in unit coordinates, overriding `geom`; several sub-paths allowed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom: Vec<Vec<(f32, f32)>>,
    pub fill: Fill,
    pub stroke: Option<Stroke>,
    pub text: TextBody,
    /// A plain text box (no fill or outline by default, grows with its text).
    #[serde(default)]
    pub textbox: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    #[serde(with = "b64")]
    pub data: Vec<u8>,
    /// Crop fractions: left, top, right, bottom.
    #[serde(default)]
    pub crop: [f32; 4],
    #[serde(default)]
    pub stroke: Option<Stroke>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    pub text: TextBody,
    pub fill: Option<Paint>,
    #[serde(default = "one_u")]
    pub colspan: u32,
    #[serde(default = "one_u")]
    pub rowspan: u32,
    #[serde(default)]
    pub merged: bool,
}

fn one_u() -> u32 {
    1
}

impl Default for Cell {
    fn default() -> Self {
        Cell { text: TextBody { inset: [7.0, 4.0, 7.0, 4.0], ..Default::default() }, fill: None, colspan: 1, rowspan: 1, merged: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlideTable {
    pub cols: Vec<f32>,
    pub rows: Vec<f32>,
    pub cells: Vec<Vec<Cell>>,
    /// Header row styled with the accent colour, banded rows.
    #[serde(default = "yes")]
    pub header: bool,
    #[serde(default = "yes")]
    pub banded: bool,
}

impl SlideTable {
    pub fn new(rows: usize, cols: usize, w: f32, h: f32) -> SlideTable {
        SlideTable {
            cols: vec![w / cols as f32; cols],
            rows: vec![h / rows as f32; rows],
            cells: (0..rows).map(|_| (0..cols).map(|_| Cell::default()).collect()).collect(),
            header: true,
            banded: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChartKind {
    #[default]
    Column,
    Bar,
    Line,
    Pie,
    Area,
}

impl ChartKind {
    pub const ALL: [ChartKind; 5] = [ChartKind::Column, ChartKind::Bar, ChartKind::Line, ChartKind::Pie, ChartKind::Area];
    pub fn label(self) -> &'static str {
        match self {
            ChartKind::Column => "Column",
            ChartKind::Bar => "Bar",
            ChartKind::Line => "Line",
            ChartKind::Pie => "Pie",
            ChartKind::Area => "Area",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChartData {
    pub kind: ChartKind,
    pub title: String,
    pub categories: Vec<String>,
    pub series: Vec<(String, Vec<f64>)>,
    #[serde(default = "yes")]
    pub legend: bool,
}

impl ChartData {
    pub fn sample() -> ChartData {
        ChartData {
            kind: ChartKind::Column,
            title: String::new(),
            categories: vec!["Q1".into(), "Q2".into(), "Q3".into(), "Q4".into()],
            series: vec![("Series 1".into(), vec![4.3, 2.5, 3.5, 4.5]), ("Series 2".into(), vec![2.4, 4.4, 1.8, 2.8])],
            legend: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Placeholder {
    Title,
    CenterTitle,
    Subtitle,
    Body,
    Other,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Content {
    Shape(Shape),
    Picture(Picture),
    Table(SlideTable),
    Chart(ChartData),
    Group(Vec<Element>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Element {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default)]
    pub rot: f32,
    #[serde(default)]
    pub flip_h: bool,
    #[serde(default)]
    pub flip_v: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<Placeholder>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub content: Content,
}

impl Element {
    pub fn text(&self) -> Option<&TextBody> {
        match &self.content {
            Content::Shape(s) => Some(&s.text),
            _ => None,
        }
    }
    pub fn text_mut(&mut self) -> Option<&mut TextBody> {
        match &mut self.content {
            Content::Shape(s) => Some(&mut s.text),
            _ => None,
        }
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        // undo rotation around the centre
        let (cx, cy) = (self.x + self.w / 2.0, self.y + self.h / 2.0);
        let a = -self.rot.to_radians();
        let (dx, dy) = (px - cx, py - cy);
        let (rx, ry) = (dx * a.cos() - dy * a.sin(), dx * a.sin() + dy * a.cos());
        let pad = if self.w < 6.0 || self.h < 6.0 { 4.0 } else { 0.0 };
        rx.abs() <= self.w / 2.0 + pad && ry.abs() <= self.h / 2.0 + pad
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransitionKind {
    #[default]
    None,
    Fade,
    Push,
    Wipe,
    Cover,
    Zoom,
}

impl TransitionKind {
    pub const ALL: [TransitionKind; 6] =
        [TransitionKind::None, TransitionKind::Fade, TransitionKind::Push, TransitionKind::Wipe, TransitionKind::Cover, TransitionKind::Zoom];
    pub fn label(self) -> &'static str {
        match self {
            TransitionKind::None => "None",
            TransitionKind::Fade => "Fade",
            TransitionKind::Push => "Push",
            TransitionKind::Wipe => "Wipe",
            TransitionKind::Cover => "Cover",
            TransitionKind::Zoom => "Zoom",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub kind: TransitionKind,
    /// seconds
    pub duration: f32,
    /// Advance automatically after this many seconds.
    #[serde(default)]
    pub auto_advance: Option<f32>,
}

impl Default for Transition {
    fn default() -> Self {
        Transition { kind: TransitionKind::None, duration: 0.5, auto_advance: None }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnimEffect {
    #[default]
    Appear,
    Fade,
    FlyIn,
    Zoom,
    Wipe,
}

impl AnimEffect {
    pub const ALL: [AnimEffect; 5] = [AnimEffect::Appear, AnimEffect::Fade, AnimEffect::FlyIn, AnimEffect::Zoom, AnimEffect::Wipe];
    pub fn label(self) -> &'static str {
        match self {
            AnimEffect::Appear => "Appear",
            AnimEffect::Fade => "Fade in",
            AnimEffect::FlyIn => "Fly in from bottom",
            AnimEffect::Zoom => "Zoom in",
            AnimEffect::Wipe => "Wipe from left",
        }
    }
}

/// An entrance animation, played on click (or with the previous one).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Animation {
    pub element: u64,
    pub effect: AnimEffect,
    pub with_previous: bool,
    pub duration: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    #[default]
    TitleAndContent,
    Title,
    SectionHeader,
    TwoContent,
    TitleOnly,
    Blank,
}

impl Layout {
    pub const ALL: [Layout; 6] = [Layout::Title, Layout::TitleAndContent, Layout::SectionHeader, Layout::TwoContent, Layout::TitleOnly, Layout::Blank];
    pub fn label(self) -> &'static str {
        match self {
            Layout::Title => "Title slide",
            Layout::TitleAndContent => "Title and content",
            Layout::SectionHeader => "Section header",
            Layout::TwoContent => "Two content",
            Layout::TitleOnly => "Title only",
            Layout::Blank => "Blank",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slide {
    pub elements: Vec<Element>,
    /// Overrides the presentation background.
    #[serde(default)]
    pub background: Option<Fill>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub transition: Transition,
    #[serde(default)]
    pub animations: Vec<Animation>,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub layout: Layout,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Presentation {
    pub width: f32,
    pub height: f32,
    pub theme: Theme,
    pub background: Fill,
    pub slides: Vec<Slide>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub next_id: u64,
    /// Show slide numbers in the footer.
    #[serde(default)]
    pub slide_numbers: bool,
    #[serde(default)]
    pub footer: String,
}

impl Default for Presentation {
    fn default() -> Self {
        let mut p = Presentation {
            width: DEFAULT_W,
            height: DEFAULT_H,
            theme: Theme::default(),
            background: Fill::Solid(Paint::theme(ThemeSlot::Background)),
            slides: vec![],
            title: String::new(),
            author: String::new(),
            next_id: 1,
            slide_numbers: false,
            footer: String::new(),
        };
        let s = p.new_slide(Layout::Title);
        p.slides.push(s);
        p
    }
}

/// Default text sizes (pt) by placeholder.
pub fn placeholder_size(p: Option<Placeholder>) -> f32 {
    match p {
        Some(Placeholder::CenterTitle) => 54.0,
        Some(Placeholder::Title) => 36.0,
        Some(Placeholder::Subtitle) => 22.0,
        Some(Placeholder::Body) => 22.0,
        _ => 18.0,
    }
}

impl Presentation {
    pub fn id(&mut self) -> u64 {
        self.next_id = self.next_id.max(1);
        let id = self.next_id;
        self.next_id += 1;
        id
    }
    /// Makes sure element ids are unique and `next_id` is past all of them (after loading).
    pub fn fix_ids(&mut self) {
        fn max_id(els: &[Element]) -> u64 {
            els.iter().map(|e| e.id.max(if let Content::Group(g) = &e.content { max_id(g) } else { 0 })).max().unwrap_or(0)
        }
        fn renumber(els: &mut [Element], seen: &mut std::collections::HashSet<u64>, next: &mut u64) {
            for e in els {
                if e.id == 0 || !seen.insert(e.id) {
                    e.id = *next;
                    *next += 1;
                    seen.insert(e.id);
                }
                if let Content::Group(g) = &mut e.content {
                    renumber(g, seen, next);
                }
            }
        }
        let max = self.slides.iter().map(|s| max_id(&s.elements)).max().unwrap_or(0);
        let mut next = self.next_id.max(max + 1);
        let mut seen = std::collections::HashSet::new();
        for s in &mut self.slides {
            renumber(&mut s.elements, &mut seen, &mut next);
        }
        self.next_id = next;
    }
    fn text_el(&mut self, ph: Placeholder, x: f32, y: f32, w: f32, h: f32, prompt: &str) -> Element {
        let size = placeholder_size(Some(ph));
        let (font, anchor, align) = match ph {
            Placeholder::CenterTitle => (self.theme.major_font.clone(), VAlign::Bottom, HAlign::Center),
            Placeholder::Title => (self.theme.major_font.clone(), VAlign::Middle, HAlign::Left),
            Placeholder::Subtitle => (self.theme.minor_font.clone(), VAlign::Top, HAlign::Center),
            _ => (self.theme.minor_font.clone(), VAlign::Top, HAlign::Left),
        };
        let mut p = TextPara { align, ..Default::default() };
        if ph == Placeholder::Body {
            p.bullet = Some(Bullet::Char("•".into()));
        }
        let _ = (font, size);
        Element {
            id: self.id(),
            x,
            y,
            w,
            h,
            rot: 0.0,
            flip_h: false,
            flip_v: false,
            placeholder: Some(ph),
            name: prompt.into(),
            content: Content::Shape(Shape {
                geom: Geom::Rect,
                custom: vec![],
                fill: Fill::None,
                stroke: None,
                text: TextBody { paras: vec![p], anchor, shrink: true, ..Default::default() },
                textbox: true,
            }),
        }
    }
    /// A new slide with the placeholders of `layout`, sized to this presentation.
    pub fn new_slide(&mut self, layout: Layout) -> Slide {
        let (w, h) = (self.width, self.height);
        let sx = w / DEFAULT_W;
        let sy = h / DEFAULT_H;
        let mut els = Vec::new();
        match layout {
            Layout::Title => {
                els.push(self.text_el(Placeholder::CenterTitle, 160.0 * sx, 118.0 * sy, 960.0 * sx, 250.0 * sy, "Click to add title"));
                els.push(self.text_el(Placeholder::Subtitle, 160.0 * sx, 378.0 * sy, 960.0 * sx, 174.0 * sy, "Click to add subtitle"));
            }
            Layout::TitleAndContent => {
                els.push(self.text_el(Placeholder::Title, 88.0 * sx, 38.0 * sy, 1104.0 * sx, 140.0 * sy, "Click to add title"));
                els.push(self.text_el(Placeholder::Body, 88.0 * sx, 190.0 * sy, 1104.0 * sx, 457.0 * sy, "Click to add text"));
            }
            Layout::SectionHeader => {
                let mut t = self.text_el(Placeholder::Title, 87.0 * sx, 180.0 * sy, 1104.0 * sx, 300.0 * sy, "Click to add section title");
                if let Some(tb) = t.text_mut() {
                    tb.anchor = VAlign::Bottom;
                }
                els.push(t);
                let mut b = self.text_el(Placeholder::Body, 87.0 * sx, 483.0 * sy, 1104.0 * sx, 158.0 * sy, "Click to add text");
                if let Some(tb) = b.text_mut() {
                    tb.paras[0].bullet = None;
                }
                els.push(b);
            }
            Layout::TwoContent => {
                els.push(self.text_el(Placeholder::Title, 88.0 * sx, 38.0 * sy, 1104.0 * sx, 140.0 * sy, "Click to add title"));
                els.push(self.text_el(Placeholder::Body, 88.0 * sx, 190.0 * sy, 544.0 * sx, 457.0 * sy, "Click to add text"));
                els.push(self.text_el(Placeholder::Body, 648.0 * sx, 190.0 * sy, 544.0 * sx, 457.0 * sy, "Click to add text"));
            }
            Layout::TitleOnly => {
                els.push(self.text_el(Placeholder::Title, 88.0 * sx, 38.0 * sy, 1104.0 * sx, 140.0 * sy, "Click to add title"));
            }
            Layout::Blank => {}
        }
        Slide { elements: els, background: None, notes: String::new(), transition: Transition::default(), animations: vec![], hidden: false, layout }
    }
    /// The text formatting a run inherits when it has no explicit font, size or colour.
    pub fn default_run(&self, ph: Option<Placeholder>) -> (String, f32, Color) {
        let font = match ph {
            Some(Placeholder::Title | Placeholder::CenterTitle) => self.theme.major_font.clone(),
            _ => self.theme.minor_font.clone(),
        };
        let color = match ph {
            Some(Placeholder::Subtitle) => self.theme.color(ThemeSlot::Text).lerp(self.theme.color(ThemeSlot::Background), 0.3),
            _ => self.theme.color(ThemeSlot::Text),
        };
        (font, placeholder_size(ph), color)
    }
    pub fn slide_background<'a>(&'a self, s: &'a Slide) -> &'a Fill {
        s.background.as_ref().unwrap_or(&self.background)
    }
    /// Text of the slide title placeholder, for outlines and thumbnails.
    pub fn slide_title(&self, s: &Slide) -> String {
        s.elements
            .iter()
            .find(|e| matches!(e.placeholder, Some(Placeholder::Title | Placeholder::CenterTitle)))
            .and_then(|e| e.text())
            .map(|t| t.text().lines().next().unwrap_or("").to_string())
            .unwrap_or_default()
    }
    /// Plain-text outline of the deck.
    pub fn outline(&self) -> String {
        let mut out = String::new();
        for (i, s) in self.slides.iter().enumerate() {
            out.push_str(&format!("Slide {}: {}\n", i + 1, self.slide_title(s)));
            for e in &s.elements {
                if matches!(e.placeholder, Some(Placeholder::Title | Placeholder::CenterTitle)) {
                    continue;
                }
                if let Some(t) = e.text() {
                    for p in &t.paras {
                        if !p.is_empty() {
                            out.push_str(&format!("{}{}{}\n", "  ".repeat(p.level as usize + 1), if p.bullet.is_some() { "- " } else { "" }, p.text()));
                        }
                    }
                }
            }
            if !s.notes.trim().is_empty() {
                out.push_str(&format!("  Notes: {}\n", s.notes.trim().replace('\n', " ")));
            }
            out.push('\n');
        }
        out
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basics() {
        let mut p = Presentation::default();
        let s = p.new_slide(Layout::TitleAndContent);
        p.slides.push(s);
        assert_eq!(p.slides.len(), 2);
        let mut tp = TextPara::new("Hello world");
        tp.format_range(0, 5, &|r| r.bold = true);
        assert_eq!(tp.runs.len(), 2);
        let tail = tp.split(5);
        assert_eq!(tail.text(), " world");
        let json = serde_json::to_string(&p).unwrap();
        let back: Presentation = serde_json::from_str(&json).unwrap();
        assert_eq!(back, p);
        for g in Geom::ALL {
            assert!(g.outline(100.0, 50.0).len() >= 2);
        }
    }
}
