//! Ribbon icons, drawn with the painter on a 16-unit grid so they stay sharp at 16 and 32 pixels.
//! Each icon uses the text colour for outlines and the app accent for its highlight.

use crate::theme::Palette;
use eframe::egui::{self, pos2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke};

// The full set is kept so new ribbon buttons can pick from it.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Paste,
    Cut,
    Copy,
    Undo,
    Redo,
    Save,
    AlignLeft,
    AlignCenter,
    AlignRight,
    Justify,
    Bullets,
    Numbering,
    Checklist,
    IndentMore,
    IndentLess,
    LineSpacing,
    Table,
    Picture,
    ChartColumn,
    ChartBar,
    ChartLine,
    ChartArea,
    ChartPie,
    ChartScatter,
    Shapes,
    TextBox,
    NewSlide,
    Link,
    PageBreak,
    HLine,
    Date,
    Find,
    Replace,
    SelectAll,
    Sort,
    SortDesc,
    Filter,
    Freeze,
    Gridlines,
    Zoom,
    Present,
    PresentCurrent,
    Notes,
    Wrap,
    Merge,
    Borders,
    Clear,
    InsertCells,
    DeleteCells,
    FormatCells,
    CondFormat,
    Note,
    Layout,
    Theme,
    Arrange,
    Group,
    Margins,
    Orientation,
    PageSize,
    PageSetup,
    Outline,
    Moon,
    FullScreen,
    Duplicate,
    Hide,
    Delete,
    Rotate,
    Flip,
    Recalc,
    Dedupe,
    Sheet,
    Folder,
    Page,
    Export,
    Close,
    Gear,
    Info,
    Back,
    Help,
    Keyboard,
    Home,
    Fit,
    Transition,
    Fade,
    Push,
    Wipe,
    Cover,
    ZoomIn,
    NoEffect,
    Star,
    StatusBar,
    Fill,
    Print,
    Pdf,
    FormatPainter,
    Toc,
    Spelling,
    FormatTable,
    CellStyles,
    ShowFormulas,
    TextToColumns,
    SlideSorter,
    Presenter,
    Footnote,
    Validation,
    Glyph(&'static str),
}

struct Pen<'a> {
    p: &'a Painter,
    o: Pos2,
    s: f32,
    fg: Color32,
    ac: Color32,
    bg: Color32,
    w: f32,
}

impl Pen<'_> {
    fn pt(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.o.x + x * self.s, self.o.y + y * self.s)
    }
    fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_max(self.pt(x, y), self.pt(x + w, y + h))
    }
    fn st(&self, c: Color32) -> Stroke {
        Stroke::new(self.w, c)
    }
    fn line(&self, pts: &[(f32, f32)], c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        self.p.add(Shape::line(v, self.st(c)));
    }
    fn thick(&self, pts: &[(f32, f32)], c: Color32, w: f32) {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        self.p.add(Shape::line(v, Stroke::new(w * self.s, c)));
    }
    fn hl(&self, x0: f32, x1: f32, y: f32, c: Color32) {
        self.line(&[(x0, y), (x1, y)], c);
    }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32, fill: Option<Color32>, stroke: Option<Color32>) {
        let r = self.r(x, y, w, h);
        if let Some(f) = fill {
            self.p.rect_filled(r, 0.0, f);
        }
        if let Some(c) = stroke {
            self.p.rect_stroke(r.shrink(self.w / 2.0), 0.0, self.st(c), egui::StrokeKind::Inside);
        }
    }
    fn fill(&self, x: f32, y: f32, w: f32, h: f32, c: Color32) {
        self.rect(x, y, w, h, Some(c), None);
    }
    fn boxed(&self, x: f32, y: f32, w: f32, h: f32) {
        self.rect(x, y, w, h, Some(self.bg), Some(self.fg));
    }
    fn circle(&self, x: f32, y: f32, r: f32, fill: Option<Color32>, stroke: Option<Color32>) {
        let c = self.pt(x, y);
        if let Some(f) = fill {
            self.p.circle_filled(c, r * self.s, f);
        }
        if let Some(st) = stroke {
            self.p.circle_stroke(c, r * self.s - self.w / 2.0, self.st(st));
        }
    }
    fn poly(&self, pts: &[(f32, f32)], fill: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        self.p.add(Shape::convex_polygon(v, fill, Stroke::NONE));
    }
    fn text(&self, x: f32, y: f32, t: &str, size: f32, c: Color32, bold: bool) {
        let font = if bold { crate::theme::ui_bold(size * self.s) } else { FontId::proportional(size * self.s) };
        self.p.text(self.pt(x, y), Align2::CENTER_CENTER, t, font, c);
    }
    /// A sheet of paper with a folded corner.
    fn page(&self, x: f32, y: f32, w: f32, h: f32) {
        let f = 3.0;
        self.poly(&[(x, y), (x + w - f, y), (x + w, y + f), (x + w, y + h), (x, y + h)], self.bg);
        self.line(
            &[(x + 0.5, y + 0.5), (x + w - f, y + 0.5), (x + w - 0.5, y + f), (x + w - 0.5, y + h - 0.5), (x + 0.5, y + h - 0.5), (x + 0.5, y + 0.5)],
            self.fg,
        );
        self.line(&[(x + w - f, y + 0.5), (x + w - f, y + f), (x + w - 0.5, y + f)], self.fg);
    }
    fn text_lines(&self, x0: f32, x1: f32, ys: &[f32], c: Color32) {
        for &y in ys {
            self.hl(x0, x1, y, c);
        }
    }
    fn arrow_head(&self, x: f32, y: f32, dir: (f32, f32), c: Color32) {
        let (dx, dy) = dir;
        let (px, py) = (-dy, dx);
        self.poly(&[(x + dx * 2.5, y + dy * 2.5), (x + px * 2.0, y + py * 2.0), (x - px * 2.0, y - py * 2.0)], c);
    }
    fn grid(&self, x: f32, y: f32, w: f32, h: f32, cols: usize, rows: usize) {
        self.boxed(x, y, w, h);
        for i in 1..cols {
            let gx = x + w * i as f32 / cols as f32;
            self.line(&[(gx, y), (gx, y + h)], self.fg);
        }
        for j in 1..rows {
            let gy = y + h * j as f32 / rows as f32;
            self.hl(x, x + w, gy, self.fg);
        }
    }
    fn slide(&self, x: f32, y: f32, w: f32, h: f32) {
        self.boxed(x, y, w, h);
        self.fill(x + 2.0, y + 2.0, w - 4.0, 1.5, self.ac);
        self.text_lines(x + 2.0, x + w - 3.0, &[y + 5.5, y + 7.5], self.fg.gamma_multiply(0.6));
    }
    fn magnifier(&self, x: f32, y: f32) {
        self.circle(x, y, 3.8, Some(self.bg), Some(self.fg));
        self.thick(&[(x + 2.8, y + 2.8), (x + 6.5, y + 6.5)], self.fg, 1.8);
    }
}

/// Paints `icon` into `rect` (square). `alpha` dims disabled icons.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, p: &Palette, enabled: bool) {
    let s = rect.width() / 16.0;
    let dim = |c: Color32| if enabled { c } else { c.gamma_multiply(0.4) };
    let pen = Pen { p: painter, o: rect.min, s, fg: dim(p.text), ac: dim(p.accent), bg: dim(p.panel), w: if s > 1.5 { 1.5 } else { 1.0 } };
    let (fg, ac, bg) = (pen.fg, pen.ac, pen.bg);
    let soft = fg.gamma_multiply(0.55);
    let red = dim(Color32::from_rgb(0xc4, 0x31, 0x2b));
    let green = dim(Color32::from_rgb(0x3a, 0x8a, 0x4c));
    let gold = dim(Color32::from_rgb(0xe0, 0xa0, 0x20));
    match icon {
        Icon::Paste => {
            pen.rect(2.0, 2.5, 10.0, 12.5, Some(dim(Color32::from_rgb(0xc9, 0x9a, 0x5c))), Some(fg));
            pen.rect(4.5, 1.0, 5.0, 3.0, Some(fg), None);
            pen.page(7.0, 6.0, 8.0, 9.5);
            pen.text_lines(8.5, 13.0, &[10.0, 12.0], ac);
        }
        Icon::Cut => {
            pen.line(&[(5.5, 9.5), (11.5, 1.5)], fg);
            pen.line(&[(10.5, 9.5), (4.5, 1.5)], fg);
            pen.circle(4.5, 12.0, 2.5, None, Some(ac));
            pen.circle(11.5, 12.0, 2.5, None, Some(ac));
        }
        Icon::Copy => {
            pen.page(2.0, 1.5, 8.0, 10.0);
            pen.page(6.0, 5.0, 8.0, 10.0);
            pen.text_lines(7.5, 12.0, &[9.0, 11.0, 13.0], ac);
        }
        Icon::Undo | Icon::Redo => {
            let m = |x: f32| if icon == Icon::Redo { 16.0 - x } else { x };
            pen.thick(&[(m(13.0), 13.0), (m(13.0), 8.0), (m(11.0), 6.0), (m(4.5), 6.0)], ac, 1.6);
            pen.arrow_head(m(3.5), 6.0, (if icon == Icon::Redo { 1.0 } else { -1.0 }, 0.0), ac);
        }
        Icon::Save => {
            pen.rect(2.0, 2.0, 12.0, 12.0, Some(ac), None);
            pen.fill(4.5, 2.0, 6.0, 4.0, bg);
            pen.fill(8.5, 2.5, 1.5, 3.0, ac);
            pen.fill(4.0, 8.5, 8.0, 5.5, bg);
        }
        Icon::AlignLeft | Icon::AlignCenter | Icon::AlignRight | Icon::Justify => {
            let lens = [12.0, 8.0, 12.0, 8.0];
            for (i, l) in lens.iter().enumerate() {
                let l = if icon == Icon::Justify { 12.0 } else { *l };
                let x0 = match icon {
                    Icon::AlignCenter => 8.0 - l / 2.0,
                    Icon::AlignRight => 14.0 - l,
                    _ => 2.0,
                };
                pen.hl(x0, x0 + l, 3.5 + i as f32 * 3.0, fg);
            }
        }
        Icon::Bullets => {
            for i in 0..3 {
                let y = 3.5 + i as f32 * 4.5;
                pen.circle(3.0, y, 1.3, Some(ac), None);
                pen.hl(6.0, 14.5, y, fg);
            }
        }
        Icon::Numbering => {
            for (i, n) in ["1", "2", "3"].iter().enumerate() {
                let y = 3.5 + i as f32 * 4.5;
                pen.text(3.0, y, n, 5.0, ac, true);
                pen.hl(6.0, 14.5, y, fg);
            }
        }
        Icon::Checklist => {
            for i in 0..3 {
                let y = 3.5 + i as f32 * 4.5;
                pen.rect(1.5, y - 1.5, 3.0, 3.0, None, Some(fg));
                pen.hl(6.5, 14.5, y, fg);
            }
            pen.line(&[(1.8, 3.5), (3.0, 4.8), (5.2, 1.6)], ac);
        }
        Icon::IndentMore | Icon::IndentLess => {
            pen.text_lines(2.0, 14.0, &[2.5, 13.5], fg);
            pen.text_lines(8.0, 14.0, &[6.0, 10.0], fg);
            if icon == Icon::IndentMore {
                pen.poly(&[(2.0, 5.0), (5.5, 8.0), (2.0, 11.0)], ac);
            } else {
                pen.poly(&[(5.5, 5.0), (2.0, 8.0), (5.5, 11.0)], ac);
            }
        }
        Icon::LineSpacing => {
            pen.text_lines(7.0, 14.5, &[3.0, 6.5, 10.0, 13.5], fg);
            pen.line(&[(3.0, 3.5), (3.0, 12.5)], ac);
            pen.arrow_head(3.0, 2.5, (0.0, -1.0), ac);
            pen.arrow_head(3.0, 13.5, (0.0, 1.0), ac);
        }
        Icon::Table => {
            pen.grid(1.5, 2.5, 13.0, 11.0, 3, 3);
            pen.fill(1.5, 2.5, 13.0, 3.7, ac);
            pen.rect(1.5, 2.5, 13.0, 11.0, None, Some(fg));
        }
        Icon::Picture => {
            pen.boxed(1.5, 2.5, 13.0, 11.0);
            pen.poly(&[(2.5, 12.5), (6.5, 7.0), (9.5, 10.5)], ac);
            pen.poly(&[(6.5, 12.5), (10.5, 8.0), (13.5, 12.5)], green);
            pen.circle(11.0, 5.5, 1.5, Some(gold), None);
        }
        Icon::ChartColumn | Icon::ChartBar => {
            if icon == Icon::ChartColumn {
                pen.fill(3.0, 8.0, 2.5, 6.0, ac);
                pen.fill(7.0, 3.0, 2.5, 11.0, soft);
                pen.fill(11.0, 6.0, 2.5, 8.0, ac);
                pen.hl(1.5, 15.0, 14.5, fg);
            } else {
                pen.fill(2.0, 2.5, 7.0, 2.5, ac);
                pen.fill(2.0, 6.5, 12.0, 2.5, soft);
                pen.fill(2.0, 10.5, 9.0, 2.5, ac);
                pen.line(&[(1.5, 1.0), (1.5, 15.0)], fg);
            }
        }
        Icon::ChartLine => {
            pen.line(&[(1.5, 1.5), (1.5, 14.5), (15.0, 14.5)], fg);
            pen.thick(&[(3.0, 11.0), (6.5, 6.0), (9.5, 9.0), (14.0, 3.0)], ac, 1.5);
        }
        Icon::ChartArea => {
            pen.poly(&[(2.0, 14.0), (2.0, 10.0), (6.0, 6.0), (10.0, 9.0), (14.0, 4.0), (14.0, 14.0)], ac);
            pen.line(&[(1.5, 1.5), (1.5, 14.5), (15.0, 14.5)], fg);
        }
        Icon::ChartPie => {
            pen.circle(8.0, 8.0, 6.5, Some(soft), None);
            let c = (8.0, 8.0);
            let mut pts = vec![c];
            for i in 0..=12 {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 / 12.0 * std::f32::consts::FRAC_PI_2 * 1.4;
                pts.push((8.0 + 6.5 * a.cos(), 8.0 + 6.5 * a.sin()));
            }
            pen.poly(&pts, ac);
        }
        Icon::ChartScatter => {
            pen.line(&[(1.5, 1.5), (1.5, 14.5), (15.0, 14.5)], fg);
            for (x, y) in [(4.0, 11.0), (6.5, 8.0), (8.0, 10.0), (10.5, 5.5), (13.0, 4.0), (11.5, 8.5)] {
                pen.circle(x, y, 1.2, Some(ac), None);
            }
        }
        Icon::Shapes => {
            pen.rect(1.5, 6.0, 8.5, 8.5, Some(bg), Some(fg));
            pen.circle(10.5, 5.5, 4.5, Some(ac), None);
        }
        Icon::TextBox => {
            pen.boxed(1.5, 2.0, 13.0, 12.0);
            pen.text(8.0, 8.0, "A", 9.0, ac, true);
        }
        Icon::NewSlide => {
            pen.slide(1.0, 2.0, 12.5, 9.0);
            pen.thick(&[(12.0, 10.0), (12.0, 15.5)], ac, 1.8);
            pen.thick(&[(9.25, 12.75), (14.75, 12.75)], ac, 1.8);
        }
        Icon::Link => {
            let r1 = pen.r(1.0, 5.5, 8.0, 5.0);
            let r2 = pen.r(7.0, 5.5, 8.0, 5.0);
            painter.rect_stroke(r1, 2.5 * s, Stroke::new(pen.w * 1.3, fg), egui::StrokeKind::Inside);
            painter.rect_stroke(r2, 2.5 * s, Stroke::new(pen.w * 1.3, ac), egui::StrokeKind::Inside);
        }
        Icon::PageBreak => {
            pen.boxed(3.0, 0.5, 10.0, 5.5);
            pen.boxed(3.0, 10.0, 10.0, 5.5);
            painter.add(Shape::dashed_line(&[pen.pt(1.0, 8.0), pen.pt(15.0, 8.0)], pen.st(ac), 1.5 * s, 1.0 * s));
        }
        Icon::HLine => {
            pen.text_lines(2.0, 14.0, &[3.0, 13.0], soft);
            pen.thick(&[(1.5, 8.0), (14.5, 8.0)], ac, 1.8);
        }
        Icon::Date => {
            pen.boxed(1.5, 2.5, 13.0, 12.0);
            pen.fill(1.5, 2.5, 13.0, 3.0, ac);
            for j in 0..2 {
                for i in 0..4 {
                    pen.fill(3.0 + i as f32 * 3.0, 7.5 + j as f32 * 3.5, 1.5, 1.5, fg);
                }
            }
        }
        Icon::Find => pen.magnifier(6.5, 6.5),
        Icon::Replace => {
            pen.text(4.5, 4.5, "a", 7.0, fg, false);
            pen.text(11.0, 11.0, "b", 7.0, ac, false);
            pen.line(&[(9.0, 3.0), (12.5, 3.0), (12.5, 6.0)], ac);
            pen.arrow_head(12.5, 6.5, (0.0, 1.0), ac);
        }
        Icon::SelectAll => {
            painter.add(Shape::dashed_line(
                &[pen.pt(1.5, 1.5), pen.pt(14.5, 1.5), pen.pt(14.5, 14.5), pen.pt(1.5, 14.5), pen.pt(1.5, 1.5)],
                pen.st(fg),
                2.0 * s,
                1.5 * s,
            ));
            pen.fill(4.0, 4.0, 8.0, 8.0, pen.ac.gamma_multiply(0.5));
        }
        Icon::Sort | Icon::SortDesc => {
            let (a, b) = if icon == Icon::Sort { ("A", "Z") } else { ("Z", "A") };
            pen.text(4.5, 4.0, a, 6.5, fg, true);
            pen.text(4.5, 12.0, b, 6.5, fg, true);
            pen.line(&[(11.5, 1.5), (11.5, 12.5)], ac);
            pen.arrow_head(11.5, 13.0, (0.0, 1.0), ac);
        }
        Icon::Filter => pen.poly(&[(1.5, 2.5), (14.5, 2.5), (9.5, 8.5), (9.5, 14.0), (6.5, 12.5), (6.5, 8.5)], ac),
        Icon::Freeze => {
            pen.grid(1.5, 1.5, 13.0, 13.0, 3, 3);
            pen.thick(&[(1.5, 5.8), (14.5, 5.8)], ac, 1.8);
            pen.thick(&[(5.8, 1.5), (5.8, 14.5)], ac, 1.8);
        }
        Icon::Gridlines => pen.grid(1.5, 1.5, 13.0, 13.0, 4, 4),
        Icon::Zoom => {
            pen.magnifier(6.5, 6.5);
            pen.line(&[(4.5, 6.5), (8.5, 6.5)], ac);
            pen.line(&[(6.5, 4.5), (6.5, 8.5)], ac);
        }
        Icon::Fit => {
            pen.boxed(2.0, 3.5, 12.0, 9.0);
            for (x, y, dx, dy) in [(1.0, 1.0, 1.0, 1.0), (15.0, 1.0, -1.0, 1.0), (1.0, 15.0, 1.0, -1.0), (15.0, 15.0, -1.0, -1.0)] {
                pen.line(&[(x, y + dy * 3.0), (x, y), (x + dx * 3.0, y)], ac);
            }
        }
        Icon::Present | Icon::PresentCurrent => {
            pen.boxed(1.0, 2.0, 14.0, 10.0);
            pen.line(&[(8.0, 12.0), (8.0, 14.5)], fg);
            pen.hl(5.0, 11.0, 14.5, fg);
            pen.poly(&[(6.5, 4.5), (11.0, 7.0), (6.5, 9.5)], ac);
            if icon == Icon::PresentCurrent {
                pen.fill(2.5, 3.5, 2.5, 2.0, fg);
            }
        }
        Icon::Notes => {
            pen.page(2.5, 1.0, 11.0, 14.0);
            pen.text_lines(4.5, 11.5, &[6.0, 8.5, 11.0], ac);
        }
        Icon::Wrap => {
            pen.text_lines(1.5, 14.0, &[3.0], fg);
            pen.line(&[(1.5, 7.5), (12.0, 7.5)], fg);
            pen.line(&[(12.0, 7.5), (13.5, 9.0), (13.5, 10.0), (12.0, 11.5), (7.0, 11.5)], ac);
            pen.arrow_head(6.5, 11.5, (-1.0, 0.0), ac);
            pen.hl(1.5, 4.5, 11.5, fg);
        }
        Icon::Merge => {
            pen.boxed(1.0, 3.5, 14.0, 9.0);
            pen.line(&[(2.5, 8.0), (6.0, 8.0)], ac);
            pen.arrow_head(6.5, 8.0, (1.0, 0.0), ac);
            pen.line(&[(13.5, 8.0), (10.0, 8.0)], ac);
            pen.arrow_head(9.5, 8.0, (-1.0, 0.0), ac);
        }
        Icon::Borders => {
            for i in 0..5 {
                for j in 0..5 {
                    pen.fill(1.5 + i as f32 * 3.0, 1.5 + j as f32 * 3.0, 1.0, 1.0, soft);
                }
            }
            pen.thick(&[(1.0, 14.0), (15.0, 14.0)], fg, 1.6);
        }
        Icon::Clear => {
            pen.poly(&[(6.0, 3.0), (14.0, 3.0), (10.0, 11.0), (2.0, 11.0)], dim(Color32::from_rgb(0xd0, 0x6a, 0x9a)));
            pen.poly(&[(2.0, 11.0), (6.0, 11.0), (5.0, 13.0), (1.0, 13.0)], fg);
            pen.hl(7.0, 15.0, 14.5, fg);
        }
        Icon::InsertCells | Icon::DeleteCells | Icon::FormatCells => {
            pen.grid(1.0, 1.0, 11.0, 11.0, 2, 2);
            match icon {
                Icon::InsertCells => {
                    pen.circle(12.0, 12.0, 3.8, Some(green), None);
                    pen.thick(&[(12.0, 10.0), (12.0, 14.0)], Color32::WHITE, 1.3);
                    pen.thick(&[(10.0, 12.0), (14.0, 12.0)], Color32::WHITE, 1.3);
                }
                Icon::DeleteCells => {
                    pen.circle(12.0, 12.0, 3.8, Some(red), None);
                    pen.thick(&[(10.5, 10.5), (13.5, 13.5)], Color32::WHITE, 1.3);
                    pen.thick(&[(13.5, 10.5), (10.5, 13.5)], Color32::WHITE, 1.3);
                }
                _ => {
                    pen.fill(9.0, 9.0, 7.0, 7.0, bg);
                    pen.rect(9.5, 9.5, 6.0, 6.0, None, Some(ac));
                    pen.text_lines(11.0, 14.0, &[11.5, 13.5], ac);
                }
            }
        }
        Icon::CondFormat => {
            pen.grid(1.5, 1.5, 13.0, 13.0, 2, 3);
            let h = 13.0 / 3.0;
            pen.fill(2.0, 2.0, 6.0, h - 0.5, red.gamma_multiply(0.8));
            pen.fill(8.5, 2.0 + h, 5.5, h - 0.5, green.gamma_multiply(0.8));
            pen.fill(2.0, 2.0 + 2.0 * h, 6.0, h - 1.0, gold.gamma_multiply(0.9));
        }
        Icon::Note => {
            pen.poly(&[(1.5, 2.0), (14.5, 2.0), (14.5, 11.0), (1.5, 11.0)], gold);
            pen.poly(&[(4.0, 11.0), (8.0, 11.0), (4.0, 14.5)], gold);
            pen.text_lines(3.5, 12.5, &[5.0, 8.0], fg);
        }
        Icon::Layout => {
            pen.boxed(1.0, 2.5, 14.0, 11.0);
            pen.fill(2.5, 4.0, 11.0, 2.0, ac);
            pen.rect(2.5, 7.0, 5.0, 5.0, None, Some(soft));
            pen.rect(8.5, 7.0, 5.0, 5.0, None, Some(soft));
        }
        Icon::Theme => {
            pen.text(6.0, 6.5, "Aa", 8.0, fg, false);
            for (i, c) in [ac, green, gold, red].iter().enumerate() {
                pen.fill(1.5 + i as f32 * 3.4, 12.0, 3.0, 2.5, *c);
            }
        }
        Icon::Arrange => {
            pen.rect(1.5, 1.5, 8.0, 8.0, Some(soft), None);
            pen.rect(6.5, 6.5, 8.0, 8.0, Some(ac), Some(fg));
        }
        Icon::Group => {
            painter.add(Shape::dashed_line(
                &[pen.pt(1.0, 1.0), pen.pt(15.0, 1.0), pen.pt(15.0, 15.0), pen.pt(1.0, 15.0), pen.pt(1.0, 1.0)],
                pen.st(fg),
                1.5 * s,
                1.5 * s,
            ));
            pen.rect(3.0, 3.0, 5.5, 5.5, Some(ac), None);
            pen.circle(10.5, 10.5, 3.0, Some(soft), None);
        }
        Icon::Margins => {
            pen.page(2.0, 1.0, 12.0, 14.0);
            painter.add(Shape::dashed_line(
                &[pen.pt(4.5, 3.5), pen.pt(11.5, 3.5), pen.pt(11.5, 12.5), pen.pt(4.5, 12.5), pen.pt(4.5, 3.5)],
                pen.st(ac),
                1.0 * s,
                1.0 * s,
            ));
        }
        Icon::Orientation => {
            pen.boxed(1.0, 1.0, 8.0, 11.0);
            pen.rect(5.0, 7.0, 10.0, 7.5, Some(bg), Some(ac));
        }
        Icon::PageSize => {
            pen.page(4.0, 1.0, 11.0, 14.0);
            pen.line(&[(2.0, 2.0), (2.0, 14.0)], ac);
            pen.arrow_head(2.0, 1.5, (0.0, -1.0), ac);
            pen.arrow_head(2.0, 14.5, (0.0, 1.0), ac);
        }
        Icon::PageSetup => {
            pen.page(2.0, 1.0, 12.0, 14.0);
            pen.text_lines(4.0, 11.5, &[5.0, 7.5, 10.0], soft);
            pen.fill(4.0, 11.5, 5.0, 2.0, ac);
        }
        Icon::Outline => {
            pen.boxed(1.0, 1.5, 14.0, 13.0);
            pen.fill(1.0, 1.5, 5.0, 13.0, pen.ac.gamma_multiply(0.35));
            pen.text_lines(2.0, 5.0, &[4.0, 6.5, 9.0], ac);
            pen.text_lines(7.5, 13.5, &[4.0, 6.5, 9.0, 11.5], soft);
        }
        Icon::Moon => {
            pen.circle(8.0, 8.0, 6.0, Some(ac), None);
            pen.circle(10.5, 6.0, 5.0, Some(bg), None);
        }
        Icon::FullScreen => {
            for (x, y, dx, dy) in [(1.5, 1.5, 1.0, 1.0), (14.5, 1.5, -1.0, 1.0), (1.5, 14.5, 1.0, -1.0), (14.5, 14.5, -1.0, -1.0)] {
                pen.thick(&[(x, y + dy * 4.0), (x, y), (x + dx * 4.0, y)], fg, 1.4);
            }
            pen.rect(5.0, 5.0, 6.0, 6.0, Some(ac), None);
        }
        Icon::Duplicate => {
            pen.slide(1.0, 1.0, 10.0, 7.5);
            pen.slide(5.0, 7.0, 10.0, 7.5);
        }
        Icon::Hide => {
            pen.slide(1.0, 3.0, 14.0, 10.0);
            pen.thick(&[(1.5, 14.5), (14.5, 1.5)], red, 1.5);
        }
        Icon::Delete | Icon::Close => {
            let c = if icon == Icon::Delete { red } else { fg };
            pen.thick(&[(3.0, 3.0), (13.0, 13.0)], c, 1.6);
            pen.thick(&[(13.0, 3.0), (3.0, 13.0)], c, 1.6);
        }
        Icon::Rotate | Icon::Recalc => {
            let mut pts = vec![];
            for i in 0..=20 {
                let a = 0.4 + i as f32 / 20.0 * 5.0;
                pts.push((8.0 + 5.5 * a.cos(), 8.0 + 5.5 * a.sin()));
            }
            pen.thick(&pts, ac, 1.5);
            let (x, y) = pts[pts.len() - 1];
            pen.arrow_head(x, y, (0.6, -0.8), ac);
            if icon == Icon::Recalc {
                pen.text(8.0, 8.0, "=", 7.0, fg, true);
            }
        }
        Icon::Flip => {
            pen.poly(&[(7.0, 2.0), (7.0, 14.0), (1.5, 14.0)], ac);
            pen.poly(&[(9.0, 2.0), (14.5, 14.0), (9.0, 14.0)], soft);
        }
        Icon::Dedupe => {
            pen.grid(1.0, 1.0, 10.0, 12.0, 1, 4);
            pen.circle(12.0, 12.0, 3.5, Some(red), None);
            pen.thick(&[(10.5, 12.0), (13.5, 12.0)], Color32::WHITE, 1.3);
        }
        Icon::Sheet => {
            pen.grid(1.0, 1.0, 14.0, 11.0, 3, 3);
            pen.fill(2.0, 12.0, 6.0, 3.0, ac);
        }
        Icon::Folder => {
            pen.poly(&[(1.0, 3.0), (6.0, 3.0), (7.5, 4.5), (15.0, 4.5), (15.0, 13.5), (1.0, 13.5)], gold);
            pen.rect(1.0, 6.0, 14.0, 7.5, Some(dim(Color32::from_rgb(0xf0, 0xc0, 0x50))), None);
        }
        Icon::Page => pen.page(2.5, 1.0, 11.0, 14.0),
        Icon::Export => {
            pen.page(1.5, 1.0, 10.0, 14.0);
            pen.thick(&[(6.0, 9.0), (13.0, 9.0)], ac, 1.6);
            pen.arrow_head(13.5, 9.0, (1.0, 0.0), ac);
        }
        Icon::Gear => {
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                pen.thick(&[(8.0 + 4.0 * a.cos(), 8.0 + 4.0 * a.sin()), (8.0 + 6.8 * a.cos(), 8.0 + 6.8 * a.sin())], fg, 2.2);
            }
            pen.circle(8.0, 8.0, 4.8, Some(fg), None);
            pen.circle(8.0, 8.0, 2.0, Some(bg), None);
        }
        Icon::Info | Icon::Help => {
            pen.circle(8.0, 8.0, 6.5, None, Some(ac));
            pen.text(8.0, 8.2, if icon == Icon::Info { "i" } else { "?" }, 9.0, ac, true);
        }
        Icon::Back => {
            pen.circle(8.0, 8.0, 7.0, None, Some(fg));
            pen.thick(&[(4.5, 8.0), (11.5, 8.0)], fg, 1.4);
            pen.thick(&[(7.5, 5.0), (4.5, 8.0), (7.5, 11.0)], fg, 1.4);
        }
        Icon::Keyboard => {
            pen.boxed(0.5, 4.0, 15.0, 8.5);
            for j in 0..2 {
                for i in 0..5 {
                    pen.fill(2.0 + i as f32 * 2.6, 5.5 + j as f32 * 2.4, 1.5, 1.3, fg);
                }
            }
            pen.fill(4.5, 10.3, 7.0, 1.2, ac);
        }
        Icon::Home => {
            pen.poly(&[(8.0, 1.5), (15.0, 8.0), (1.0, 8.0)], ac);
            pen.rect(3.0, 8.0, 10.0, 6.5, Some(bg), Some(fg));
            pen.fill(6.5, 10.0, 3.0, 4.5, ac);
        }
        Icon::Transition => {
            pen.rect(1.0, 2.0, 9.0, 7.0, Some(soft), None);
            pen.rect(6.0, 7.0, 9.0, 7.0, Some(ac), Some(fg));
        }
        Icon::Fade => {
            pen.boxed(1.0, 2.5, 14.0, 11.0);
            for i in 0..6 {
                pen.fill(2.0 + i as f32 * 2.1, 3.5, 2.1, 9.0, ac.gamma_multiply(i as f32 / 6.0));
            }
        }
        Icon::Push => {
            pen.rect(0.5, 3.0, 7.0, 10.0, Some(soft), None);
            pen.rect(8.5, 3.0, 7.0, 10.0, Some(ac), None);
            pen.arrow_head(8.0, 8.0, (-1.0, 0.0), fg);
        }
        Icon::Wipe => {
            pen.boxed(1.0, 2.5, 14.0, 11.0);
            pen.fill(1.5, 3.0, 7.0, 10.0, ac);
            pen.line(&[(8.5, 1.0), (8.5, 15.0)], fg);
        }
        Icon::Cover => {
            pen.boxed(1.0, 2.5, 14.0, 11.0);
            pen.rect(5.0, 2.5, 10.0, 11.0, Some(ac), Some(fg));
        }
        Icon::ZoomIn => {
            pen.boxed(1.0, 2.0, 14.0, 12.0);
            pen.rect(5.0, 5.5, 6.0, 5.0, Some(ac), None);
            for (x, y, dx, dy) in [(3.0, 4.0, 1.0, 1.0), (13.0, 4.0, -1.0, 1.0), (3.0, 12.0, 1.0, -1.0), (13.0, 12.0, -1.0, -1.0)] {
                pen.line(&[(x, y), (x + dx * 1.5, y + dy * 1.0)], fg);
            }
        }
        Icon::NoEffect => {
            pen.boxed(1.0, 2.5, 14.0, 11.0);
            pen.line(&[(1.5, 13.0), (14.5, 3.0)], soft);
        }
        Icon::Star => {
            let mut pts = vec![];
            for i in 0..10 {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { 7.0 } else { 3.0 };
                pts.push((8.0 + r * a.cos(), 8.5 + r * a.sin()));
            }
            // a concave star: fan from the centre
            for i in 0..10 {
                let a = pts[i];
                let b = pts[(i + 1) % 10];
                pen.poly(&[(8.0, 8.5), a, b], gold);
            }
        }
        Icon::StatusBar => {
            pen.boxed(1.0, 2.0, 14.0, 12.0);
            pen.fill(1.5, 11.0, 13.0, 2.5, ac);
        }
        Icon::Fill => {
            pen.poly(&[(3.0, 6.0), (8.0, 1.5), (13.0, 6.5), (8.0, 11.5)], bg);
            pen.line(&[(3.0, 6.0), (8.0, 1.5), (13.0, 6.5), (8.0, 11.5), (3.0, 6.0)], fg);
            pen.poly(&[(13.0, 7.0), (14.5, 10.0), (11.5, 10.0)], ac);
        }
        Icon::Print => {
            pen.rect(4.0, 1.5, 8.0, 4.0, Some(pen.bg), Some(fg));
            pen.rect(1.5, 5.5, 13.0, 6.0, Some(pen.bg), Some(fg));
            pen.fill(11.5, 7.0, 1.5, 1.2, ac);
            pen.rect(4.0, 9.5, 8.0, 5.0, Some(pen.bg), Some(fg));
            pen.text_lines(5.5, 10.5, &[11.5, 13.0], fg);
        }
        Icon::Pdf => {
            pen.page(2.0, 1.0, 11.0, 14.0);
            pen.fill(0.5, 7.5, 11.0, 5.0, ac);
            pen.text(6.0, 10.0, "PDF", 4.2, Color32::WHITE, true);
        }
        Icon::FormatPainter => {
            pen.rect(2.0, 1.5, 11.0, 4.5, Some(ac), Some(fg));
            pen.line(&[(13.0, 3.75), (14.5, 3.75), (14.5, 8.0), (8.0, 8.0), (8.0, 10.0)], fg);
            pen.rect(6.8, 10.0, 2.4, 5.0, Some(fg), None);
        }
        Icon::Toc => {
            pen.page(2.0, 1.0, 12.0, 14.0);
            for (i, y) in [4.5f32, 7.5, 10.5].iter().enumerate() {
                let x0 = if i == 1 { 5.5 } else { 4.0 };
                pen.hl(x0, 9.0, *y, fg);
                pen.fill(10.5, *y - 0.5, 1.5, 1.0, ac);
            }
        }
        Icon::Spelling => {
            pen.text(6.0, 5.0, "ABC", 6.0, fg, true);
            pen.thick(&[(4.0, 11.0), (7.0, 14.0), (13.5, 7.5)], ac, 1.8);
        }
        Icon::FormatTable => {
            pen.grid(1.5, 2.5, 13.0, 11.0, 3, 4);
            pen.fill(2.0, 3.0, 12.0, 2.25, ac);
            pen.fill(2.0, 8.5, 12.0, 2.25, ac.gamma_multiply(0.35));
        }
        Icon::CellStyles => {
            pen.rect(1.5, 2.5, 13.0, 5.0, Some(ac.gamma_multiply(0.35)), Some(fg));
            pen.rect(1.5, 8.5, 13.0, 5.0, Some(pen.bg), Some(fg));
            pen.text(8.0, 11.0, "A", 6.0, ac, true);
        }
        Icon::ShowFormulas => {
            pen.rect(1.5, 2.5, 13.0, 11.0, Some(pen.bg), Some(fg));
            pen.text(8.0, 8.0, "fx", 8.0, ac, true);
        }
        Icon::TextToColumns => {
            pen.rect(1.5, 2.5, 5.0, 11.0, Some(pen.bg), Some(fg));
            pen.rect(9.5, 2.5, 5.0, 11.0, Some(pen.bg), Some(fg));
            pen.thick(&[(5.5, 8.0), (10.0, 8.0)], ac, 1.6);
            pen.arrow_head(10.5, 8.0, (1.0, 0.0), ac);
        }
        Icon::SlideSorter => {
            for (x, y) in [(1.0, 2.0), (8.5, 2.0), (1.0, 9.0), (8.5, 9.0)] {
                pen.slide(x, y, 6.5, 5.0);
            }
        }
        Icon::Presenter => {
            pen.rect(1.0, 2.0, 14.0, 9.5, Some(pen.bg), Some(fg));
            pen.slide(2.5, 3.5, 7.0, 5.0);
            pen.text_lines(10.5, 13.5, &[4.5, 6.5, 8.5], fg);
            pen.hl(5.0, 11.0, 14.0, fg);
            pen.line(&[(8.0, 11.5), (8.0, 14.0)], fg);
        }
        Icon::Footnote => {
            pen.page(2.0, 1.0, 12.0, 14.0);
            pen.text_lines(4.0, 11.0, &[4.0, 6.0], fg);
            pen.text(11.5, 4.5, "1", 4.5, ac, true);
            pen.hl(4.0, 7.0, 10.5, fg);
            pen.text_lines(4.0, 11.0, &[12.5], ac);
        }
        Icon::Validation => {
            pen.grid(1.5, 2.5, 13.0, 11.0, 2, 3);
            pen.circle(11.0, 11.0, 3.6, Some(ac), None);
            pen.thick(&[(9.4, 11.0), (10.6, 12.2), (12.7, 9.8)], Color32::WHITE, 1.2);
        }
        Icon::Glyph(t) => {
            let size = if t.chars().count() > 2 { 7.0 } else { 10.0 };
            pen.text(8.0, 8.0, t, size, fg, true);
        }
    }
}
