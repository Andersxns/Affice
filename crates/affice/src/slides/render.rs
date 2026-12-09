//! Draws slides: used by the editing canvas, the thumbnails and the slide show.

use crate::charts;
use crate::images::ImageCache;
use crate::theme::{c32, family, stroke};
use affice_slides::model::{self as m, Content, Element, Fill, Paint, Placeholder, Presentation, Slide, TextBody, TextPara, TextRun, ThemeSlot};
use eframe::egui::{self, epaint::TextShape, pos2, vec2, Color32, FontId, Galley, Mesh, Painter, Pos2, Rect, Shape, Vec2};
use std::sync::Arc;

pub const PT: f32 = 96.0 / 72.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    /// The editing canvas: placeholders show their prompt; `skip` is the element whose text is being edited.
    Edit {
        skip: Option<super::Target>,
    },
    Thumb,
    Show,
}

/// How an element is drawn during an entrance animation.
#[derive(Clone, Copy)]
pub struct Fx {
    pub opacity: f32,
    pub dx: f32,
    pub dy: f32,
    pub scale: f32,
    /// Left-to-right reveal, 0..1.
    pub wipe: Option<f32>,
}

impl Default for Fx {
    fn default() -> Self {
        Fx { opacity: 1.0, dx: 0.0, dy: 0.0, scale: 1.0, wipe: None }
    }
}

pub struct Rc<'a> {
    pub pres: &'a Presentation,
    pub images: &'a mut ImageCache,
    pub ctx: &'a egui::Context,
    pub mode: Mode,
}

pub fn paint(p: &Paint, theme: &m::Theme) -> Color32 {
    c32(p.resolve(theme))
}

fn rotate(p: Pos2, c: Pos2, a: f32) -> Pos2 {
    if a == 0.0 {
        return p;
    }
    let (s, co) = a.sin_cos();
    let d = p - c;
    c + vec2(d.x * co - d.y * s, d.x * s + d.y * co)
}

/// Draws a whole slide into `rect`. `fx` decides, per element id, whether and how it is drawn.
pub fn paint_slide(painter: &Painter, rc: &mut Rc, slide: &Slide, number: usize, rect: Rect, fx: &dyn Fn(u64) -> Option<Fx>) {
    let pres = rc.pres;
    let k = rect.width() / pres.width;
    let p = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    paint_fill(&p, rc, pres.slide_background(slide), rect);
    for e in &slide.elements {
        if let Some(f) = fx(e.id) {
            paint_element_fx(&p, rc, e, rect.min, k, f);
        }
    }
    if pres.slide_numbers || !pres.footer.is_empty() {
        let col = c32(pres.theme.color(ThemeSlot::Text).lerp(pres.theme.color(ThemeSlot::Background), 0.45));
        let font = FontId::proportional((12.0 * PT * k).max(1.0));
        let y = rect.bottom() - 28.0 * k;
        if pres.slide_numbers {
            p.text(pos2(rect.right() - 48.0 * k, y), egui::Align2::RIGHT_CENTER, format!("{number}"), font.clone(), col);
        }
        if !pres.footer.is_empty() {
            p.text(pos2(rect.center().x, y), egui::Align2::CENTER_CENTER, &pres.footer, font, col);
        }
    }
}

pub fn paint_fill(p: &Painter, rc: &mut Rc, fill: &Fill, rect: Rect) {
    let theme = &rc.pres.theme;
    match fill {
        Fill::None => {
            p.rect_filled(rect, 0.0, Color32::WHITE);
        }
        Fill::Solid(c) => {
            p.rect_filled(rect, 0.0, paint(c, theme));
        }
        Fill::Gradient(stops, angle) => {
            let pts = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
            let uv = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
            let mut mesh = Mesh::default();
            for (pt, (u, v)) in pts.iter().zip(uv) {
                mesh.colored_vertex(*pt, gradient_at(stops, *angle, u, v, theme));
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            p.add(Shape::mesh(mesh));
        }
        Fill::Image(data) => match rc.images.get(rc.ctx, data) {
            Some(t) => {
                p.image(t.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                p.rect_filled(rect, 0.0, Color32::WHITE);
            }
        },
    }
}

fn gradient_at(stops: &[(f32, Paint)], angle: f32, u: f32, v: f32, theme: &m::Theme) -> Color32 {
    if stops.is_empty() {
        return Color32::WHITE;
    }
    let a = angle.to_radians();
    let (s, c) = a.sin_cos();
    let span = 0.5 * (c.abs() + s.abs()).max(0.001);
    let t = (((u - 0.5) * c + (v - 0.5) * s) / span * 0.5 + 0.5).clamp(0.0, 1.0);
    let mut prev = &stops[0];
    for st in stops {
        if st.0 >= t {
            if st.0 <= prev.0 {
                return paint(&st.1, theme);
            }
            let f = (t - prev.0) / (st.0 - prev.0);
            return c32(prev.1.resolve(theme).lerp(st.1.resolve(theme), f));
        }
        prev = st;
    }
    paint(&stops[stops.len() - 1].1, theme)
}

/// Ear-clipping triangulation of a simple polygon.
fn triangulate(pts: &[Pos2]) -> Vec<u32> {
    let n = pts.len();
    if n < 3 {
        return vec![];
    }
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    let ccw = area > 0.0;
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity((n - 2) * 3);
    let cross = |a: Pos2, b: Pos2, c: Pos2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            let cr = cross(a, b, c);
            if (cr > 0.0) != ccw || cr.abs() < 1e-6 {
                continue;
            }
            let inside = idx.iter().any(|&j| {
                if j == ia || j == ib || j == ic {
                    return false;
                }
                let p = pts[j];
                let d1 = cross(a, b, p);
                let d2 = cross(b, c, p);
                let d3 = cross(c, a, p);
                if ccw {
                    d1 >= 0.0 && d2 >= 0.0 && d3 >= 0.0
                } else {
                    d1 <= 0.0 && d2 <= 0.0 && d3 <= 0.0
                }
            });
            if inside {
                continue;
            }
            out.extend([ia as u32, ib as u32, ic as u32]);
            idx.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            // degenerate: fall back to a fan
            for i in 1..idx.len() - 1 {
                out.extend([idx[0] as u32, idx[i] as u32, idx[i + 1] as u32]);
            }
            return out;
        }
    }
    if idx.len() == 3 {
        out.extend([idx[0] as u32, idx[1] as u32, idx[2] as u32]);
    }
    out
}

fn paint_element_fx(p: &Painter, rc: &mut Rc, e: &Element, origin: Pos2, k: f32, fx: Fx) {
    if fx.opacity <= 0.001 {
        return;
    }
    let mut p = p.clone();
    if fx.opacity < 1.0 {
        p.multiply_opacity(fx.opacity);
    }
    let centre = origin + vec2((e.x + e.w / 2.0) * k, (e.y + e.h / 2.0) * k);
    let k2 = k * fx.scale;
    let origin2 = centre - vec2((e.x + e.w / 2.0) * k2, (e.y + e.h / 2.0) * k2) + vec2(fx.dx, fx.dy);
    if let Some(w) = fx.wipe {
        let r = Rect::from_min_size(origin2 + vec2(e.x * k2, e.y * k2), vec2(e.w * k2, e.h * k2)).expand(4.0);
        let clip = Rect::from_min_max(r.min, pos2(r.left() + r.width() * w, r.bottom()));
        p = p.with_clip_rect(clip.intersect(p.clip_rect()));
    }
    paint_element(&p, rc, e, origin2, k2);
}

pub fn paint_element(p: &Painter, rc: &mut Rc, e: &Element, origin: Pos2, k: f32) {
    let theme = &rc.pres.theme;
    let rect = Rect::from_min_size(origin + vec2(e.x * k, e.y * k), vec2(e.w * k, e.h * k));
    let rot = e.rot.to_radians();
    let c = rect.center();
    let map = |u: f32, v: f32| {
        let u = if e.flip_h { 1.0 - u } else { u };
        let v = if e.flip_v { 1.0 - v } else { v };
        rotate(pos2(rect.left() + u * rect.width(), rect.top() + v * rect.height()), c, rot)
    };
    match &e.content {
        Content::Shape(sh) => {
            let paths: Vec<Vec<(f32, f32)>> = if sh.custom.is_empty() { vec![sh.geom.outline(e.w, e.h)] } else { sh.custom.clone() };
            let open = sh.geom == m::Geom::Line && sh.custom.is_empty();
            for path in &paths {
                let pts: Vec<Pos2> = path.iter().map(|(u, v)| map(*u, *v)).collect();
                if !open && pts.len() >= 3 {
                    fill_poly(p, rc, &sh.fill, &pts, path);
                }
                if let Some(st) = &sh.stroke {
                    let col = paint(&st.paint, theme);
                    let w = (st.width * k).max(0.6);
                    let mut line = pts.clone();
                    if !open && !line.is_empty() {
                        line.push(line[0]);
                    }
                    match st.dash {
                        m::Dash::Solid => {
                            p.add(Shape::line(line.clone(), stroke(w, col)));
                        }
                        m::Dash::Dash => {
                            p.extend(Shape::dashed_line(&line, stroke(w, col), 4.0 * w.max(1.0), 3.0 * w.max(1.0)));
                        }
                        m::Dash::Dot => {
                            p.extend(Shape::dashed_line(&line, stroke(w, col), w.max(1.0), 2.0 * w.max(1.0)));
                        }
                    }
                    if open && pts.len() >= 2 {
                        let n = pts.len();
                        if st.head == m::Arrow::Triangle {
                            arrow(p, pts[1], pts[0], w, col);
                        }
                        if st.tail == m::Arrow::Triangle {
                            arrow(p, pts[n - 2], pts[n - 1], w, col);
                        }
                    }
                }
            }
            let skip = matches!(rc.mode, Mode::Edit { skip: Some(super::Target::El(id)) } if id == e.id);
            if !skip {
                let inner = text_rect(&sh.text, rect, k);
                if sh.text.is_empty() {
                    if let (Mode::Edit { .. }, Some(ph)) = (rc.mode, e.placeholder) {
                        let prompt = if e.name.is_empty() { "Click to add text" } else { e.name.as_str() };
                        let mut body = sh.text.clone();
                        let mut para = body.paras.first().cloned().unwrap_or_default();
                        para.bullet = None;
                        let col = rc.pres.theme.color(ThemeSlot::Text).lerp(rc.pres.theme.color(ThemeSlot::Background), 0.55);
                        para.runs = vec![TextRun { text: prompt.into(), color: Some(Paint::Rgb(col)), ..Default::default() }];
                        body.paras = vec![para];
                        draw_body(p, rc.pres, &body, Some(ph), inner, k, rot, c, None);
                    }
                } else {
                    draw_body(p, rc.pres, &sh.text, e.placeholder, inner, k, rot, c, None);
                }
            }
            if let (Mode::Edit { .. }, true) = (rc.mode, e.placeholder.is_some() && sh.text.is_empty()) {
                let pts: Vec<Pos2> = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)].iter().map(|(u, v)| map(*u, *v)).collect();
                p.extend(Shape::dashed_line(&pts, stroke(1.0, Color32::from_gray(170)), 4.0, 3.0));
            }
        }
        Content::Picture(pic) => {
            let [l, t, r, b] = pic.crop;
            let uv = |u: f32, v: f32| pos2(l + u * (1.0 - l - r), t + v * (1.0 - t - b));
            let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
            match rc.images.get(rc.ctx, &pic.data) {
                Some(tex) => {
                    let mut mesh = Mesh::with_texture(tex.id());
                    for (u, v) in corners {
                        mesh.vertices.push(egui::epaint::Vertex { pos: map(u, v), uv: uv(u, v), color: Color32::WHITE });
                    }
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(0, 2, 3);
                    p.add(Shape::mesh(mesh));
                }
                None => {
                    let pts: Vec<Pos2> = corners.iter().map(|(u, v)| map(*u, *v)).collect();
                    p.add(Shape::convex_polygon(pts, Color32::from_gray(225), stroke(1.0, Color32::from_gray(180))));
                }
            }
            if let Some(st) = &pic.stroke {
                let mut pts: Vec<Pos2> = corners.iter().map(|(u, v)| map(*u, *v)).collect();
                pts.push(pts[0]);
                p.add(Shape::line(pts, stroke((st.width * k).max(0.6), paint(&st.paint, theme))));
            }
        }
        Content::Table(t) => paint_table(p, rc, e.id, t, rect, k),
        Content::Chart(ch) => {
            let colors: Vec<Color32> = [ThemeSlot::Accent1, ThemeSlot::Accent2, ThemeSlot::Accent3, ThemeSlot::Accent4, ThemeSlot::Accent5, ThemeSlot::Accent6]
                .iter()
                .map(|s| c32(theme.color(*s)))
                .collect();
            let text = c32(theme.color(ThemeSlot::Text));
            let grid = c32(theme.color(ThemeSlot::Text).lerp(theme.color(ThemeSlot::Background), 0.85));
            let kind = match ch.kind {
                m::ChartKind::Column => charts::Kind::Column,
                m::ChartKind::Bar => charts::Kind::Bar,
                m::ChartKind::Line => charts::Kind::Line,
                m::ChartKind::Pie => charts::Kind::Pie,
                m::ChartKind::Area => charts::Kind::Area,
            };
            let chart = charts::Chart {
                kind,
                title: &ch.title,
                categories: &ch.categories,
                series: &ch.series,
                legend: ch.legend,
                colors: &colors,
                text,
                grid,
                background: None,
            };
            charts::paint(p, rect, &chart, k * 1.5);
        }
        Content::Group(g) => {
            for c in g {
                paint_element(p, rc, c, origin, k);
            }
        }
    }
}

fn arrow(p: &Painter, from: Pos2, to: Pos2, w: f32, col: Color32) {
    let d = (to - from).normalized();
    if !d.x.is_finite() {
        return;
    }
    let n = vec2(-d.y, d.x);
    let size = 3.0 * w + 4.0;
    let base = to - d * size;
    p.add(Shape::convex_polygon(vec![to, base + n * size * 0.5, base - n * size * 0.5], col, egui::Stroke::NONE));
}

fn fill_poly(p: &Painter, rc: &mut Rc, fill: &Fill, pts: &[Pos2], unit: &[(f32, f32)]) {
    let theme = &rc.pres.theme;
    let tris = triangulate(pts);
    if tris.is_empty() {
        return;
    }
    let mut mesh = match fill {
        Fill::None => return,
        Fill::Solid(c) => {
            let col = paint(c, theme);
            let mut mesh = Mesh::default();
            for pt in pts {
                mesh.colored_vertex(*pt, col);
            }
            mesh
        }
        Fill::Gradient(stops, angle) => {
            let mut mesh = Mesh::default();
            for (pt, (u, v)) in pts.iter().zip(unit) {
                mesh.colored_vertex(*pt, gradient_at(stops, *angle, *u, *v, theme));
            }
            mesh
        }
        Fill::Image(data) => {
            let Some(tex) = rc.images.get(rc.ctx, data) else { return };
            let mut mesh = Mesh::with_texture(tex.id());
            for (pt, (u, v)) in pts.iter().zip(unit) {
                mesh.vertices.push(egui::epaint::Vertex { pos: *pt, uv: pos2(*u, *v), color: Color32::WHITE });
            }
            mesh
        }
    };
    mesh.indices = tris;
    p.add(Shape::mesh(mesh));
}

/// The area text is laid out in, inside the box's insets.
pub fn text_rect(body: &TextBody, rect: Rect, k: f32) -> Rect {
    let [l, t, r, b] = body.inset;
    Rect::from_min_max(rect.min + vec2(l * k, t * k), rect.max - vec2(r * k, b * k))
}

fn table_defaults(header: bool, theme: &m::Theme) -> (Option<Color32>, bool) {
    if header {
        let bg = theme.color(ThemeSlot::Background);
        (Some(c32(if !bg.is_dark() { affice_core::Color::WHITE } else { theme.color(ThemeSlot::Text) })), true)
    } else {
        (None, false)
    }
}

pub fn cell_rects(t: &m::SlideTable, rect: Rect) -> Vec<Vec<Rect>> {
    let sw: f32 = t.cols.iter().sum::<f32>().max(1.0);
    let sh: f32 = t.rows.iter().sum::<f32>().max(1.0);
    let (fx, fy) = (rect.width() / sw, rect.height() / sh);
    let mut xs = vec![rect.left()];
    for w in &t.cols {
        xs.push(xs.last().unwrap() + w * fx);
    }
    let mut ys = vec![rect.top()];
    for h in &t.rows {
        ys.push(ys.last().unwrap() + h * fy);
    }
    (0..t.rows.len())
        .map(|r| {
            (0..t.cols.len())
                .map(|c| {
                    let cell = t.cells.get(r).and_then(|row| row.get(c));
                    let (cs, rs) = cell.map(|c| (c.colspan.max(1) as usize, c.rowspan.max(1) as usize)).unwrap_or((1, 1));
                    Rect::from_min_max(pos2(xs[c], ys[r]), pos2(xs[(c + cs).min(t.cols.len())], ys[(r + rs).min(t.rows.len())]))
                })
                .collect()
        })
        .collect()
}

fn paint_table(p: &Painter, rc: &mut Rc, id: u64, t: &m::SlideTable, rect: Rect, k: f32) {
    let theme = &rc.pres.theme;
    let accent = theme.color(ThemeSlot::Accent1);
    let bg = theme.color(ThemeSlot::Background);
    let rects = cell_rects(t, rect);
    let line = c32(theme.color(ThemeSlot::Text).lerp(bg, 0.75));
    for (r, row) in t.cells.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if cell.merged {
                continue;
            }
            let Some(cr) = rects.get(r).and_then(|x| x.get(c)) else { continue };
            let is_header = t.header && r == 0;
            let fill = match &cell.fill {
                Some(f) => Some(paint(f, theme)),
                None if is_header => Some(c32(accent)),
                None if t.banded && r % 2 == (if t.header { 1 } else { 0 }) => Some(c32(accent.lerp(bg, 0.88))),
                None => None,
            };
            if let Some(f) = fill {
                p.rect_filled(*cr, 0.0, f);
            }
            p.rect_stroke(*cr, 0.0, stroke(1.0, line), egui::StrokeKind::Middle);
            let editing = rc.mode == Mode::Edit { skip: Some(super::Target::Cell(id, r, c)) };
            if !editing && !cell.text.is_empty() {
                let (col, bold) = table_defaults(is_header, theme);
                let inner = text_rect(&cell.text, *cr, k);
                draw_body(p, rc.pres, &cell.text, None, inner, k, 0.0, cr.center(), Some((14.0, col, bold)));
            }
        }
    }
}

/// Default font, size (pt) and colour for runs in a body.
pub fn run_defaults(pres: &Presentation, ph: Option<Placeholder>, table: Option<(f32, Option<Color32>, bool)>) -> (String, f32, Color32, bool) {
    let (font, size, color) = pres.default_run(ph);
    match table {
        Some((s, c, b)) => (font, s, c.unwrap_or(c32(color)), b),
        None => (font, size, c32(color), false),
    }
}

pub fn text_format(r: &TextRun, defaults: &(String, f32, Color32, bool), theme: &m::Theme, px: f32, line: Option<f32>) -> egui::TextFormat {
    let size = (r.size.unwrap_or(defaults.1) * px).max(1.0);
    let mut color = r.color.map(|c| paint(&c, theme)).unwrap_or(defaults.2);
    if r.link.is_some() && r.color.is_none() {
        color = c32(theme.color(ThemeSlot::Link));
    }
    let (fam, synth) = family(r.font.as_deref().unwrap_or(&defaults.0), r.bold || defaults.3, r.italic);
    let underline = r.underline || r.link.is_some();
    egui::TextFormat {
        font_id: FontId::new(size, fam),
        color,
        italics: synth,
        underline: if underline { stroke((size / 16.0).max(1.0), color) } else { egui::Stroke::NONE },
        strikethrough: if r.strike { stroke((size / 16.0).max(1.0), color) } else { egui::Stroke::NONE },
        line_height: Some(size * 1.2 * line.unwrap_or(1.0)),
        ..Default::default()
    }
}

pub struct ParaBox {
    pub galley: Arc<Galley>,
    pub pos: Vec2,
    pub bullet: Option<(Arc<Galley>, Vec2)>,
}

fn bullet_text(paras: &[TextPara], i: usize) -> Option<String> {
    let p = &paras[i];
    match &p.bullet {
        None => None,
        Some(m::Bullet::Char(c)) => Some(c.clone()),
        Some(m::Bullet::Number) => {
            let mut n = 1;
            let mut j = i;
            while j > 0 {
                j -= 1;
                let q = &paras[j];
                if q.level < p.level {
                    break;
                }
                if q.level == p.level {
                    if matches!(q.bullet, Some(m::Bullet::Number)) {
                        n += 1;
                    } else {
                        break;
                    }
                }
            }
            Some(format!("{n}."))
        }
    }
}

pub fn indent_of(p: &TextPara) -> (f32, f32) {
    // (text left, bullet left) in slide px
    let level = p.level as f32 * 40.0;
    if p.bullet.is_some() {
        (level + 30.0, level)
    } else {
        (level, level)
    }
}

/// Lays a body out paragraph by paragraph at text scale `s`; returns boxes relative to the text area and the height.
pub fn layout_body(
    painter: &Painter,
    pres: &Presentation,
    body: &TextBody,
    ph: Option<Placeholder>,
    width: f32,
    k: f32,
    s: f32,
    table: Option<(f32, Option<Color32>, bool)>,
) -> (Vec<ParaBox>, f32) {
    let defaults = run_defaults(pres, ph, table);
    let px = PT * k * s;
    let mut y = 0.0;
    let mut out = Vec::with_capacity(body.paras.len());
    for (i, para) in body.paras.iter().enumerate() {
        let (tl, bl) = indent_of(para);
        let (tl, bl) = (tl * k, bl * k);
        let w = if body.wrap { (width - tl).max(4.0) } else { f32::INFINITY };
        let mut job = egui::text::LayoutJob::default();
        let first = para.runs.first().cloned().unwrap_or_default();
        if para.is_empty() {
            job.append(" ", 0.0, text_format(&first, &defaults, &pres.theme, px, para.line));
        } else {
            for r in para.runs.iter().filter(|r| !r.text.is_empty()) {
                job.append(&r.text, 0.0, text_format(r, &defaults, &pres.theme, px, para.line));
            }
        }
        job.wrap.max_width = w;
        match para.align {
            m::HAlign::Left => {}
            m::HAlign::Center => job.halign = egui::Align::Center,
            m::HAlign::Right => job.halign = egui::Align::RIGHT,
            m::HAlign::Justify => job.justify = true,
        }
        let size = first.size.unwrap_or(defaults.1) * px;
        let before = para.before.map(|b| b * PT * k * s).unwrap_or(if i > 0 && para.bullet.is_some() { size * 0.45 } else { 0.0 });
        if i > 0 {
            y += before;
        }
        let g = painter.layout_job(job);
        let gw = if w.is_finite() { w } else { g.size().x };
        let x = match para.align {
            m::HAlign::Center => tl + gw / 2.0,
            m::HAlign::Right => tl + gw,
            _ => tl,
        };
        let bullet = if para.is_empty() {
            None
        } else {
            bullet_text(&body.paras, i).map(|t| {
                let mut bj = egui::text::LayoutJob::default();
                let mut f = text_format(&first, &defaults, &pres.theme, px, para.line);
                f.underline = egui::Stroke::NONE;
                f.strikethrough = egui::Stroke::NONE;
                bj.append(&t, 0.0, f);
                let bg = painter.layout_job(bj);
                let lead = match para.align {
                    m::HAlign::Center => (g.rows.first().map(|r| r.rect().left()).unwrap_or(0.0) + gw / 2.0 - 30.0 * k).max(bl),
                    _ => bl,
                };
                (bg, vec2(lead, y))
            })
        };
        let h = g.size().y;
        out.push(ParaBox { galley: g, pos: vec2(x, y), bullet });
        y += h;
        y += para.after.map(|a| a * PT * k * s).unwrap_or(0.0);
    }
    (out, y)
}

/// The text scale a body is drawn at: its own scale, reduced further when it is set to shrink and overflows.
pub fn fit_scale(
    painter: &Painter,
    pres: &Presentation,
    body: &TextBody,
    ph: Option<Placeholder>,
    area: Rect,
    k: f32,
    table: Option<(f32, Option<Color32>, bool)>,
) -> f32 {
    let mut s = body.scale.clamp(0.1, 1.0);
    if !body.shrink {
        return s;
    }
    for _ in 0..10 {
        let (_, h) = layout_body(painter, pres, body, ph, area.width(), k, s, table);
        if h <= area.height() + 0.5 || s < 0.4 {
            break;
        }
        s *= 0.9;
    }
    s
}

/// Draws a text body in `area` (unrotated), then rotates it by `rot` around `centre`.
#[allow(clippy::too_many_arguments)]
pub fn draw_body(
    p: &Painter,
    pres: &Presentation,
    body: &TextBody,
    ph: Option<Placeholder>,
    area: Rect,
    k: f32,
    rot: f32,
    centre: Pos2,
    table: Option<(f32, Option<Color32>, bool)>,
) {
    let s = fit_scale(p, pres, body, ph, area, k, table);
    let (boxes, h) = layout_body(p, pres, body, ph, area.width(), k, s, table);
    let top = match body.anchor {
        m::VAlign::Top => area.top(),
        m::VAlign::Middle => area.center().y - h / 2.0,
        m::VAlign::Bottom => area.bottom() - h,
    };
    for b in boxes {
        let pos = pos2(area.left(), top) + b.pos;
        p.add(TextShape::new(rotate(pos, centre, rot), b.galley.clone(), Color32::BLACK).with_angle(rot));
        if let Some((bg, bp)) = b.bullet {
            let bpos = pos2(area.left(), top) + bp;
            p.add(TextShape::new(rotate(bpos, centre, rot), bg, Color32::BLACK).with_angle(rot));
        }
    }
}

/// Builds a single layout job for editing a body as one string (paragraphs joined by '\n').
pub fn edit_job(
    pres: &Presentation,
    body: &TextBody,
    ph: Option<Placeholder>,
    width: f32,
    k: f32,
    s: f32,
    table: Option<(f32, Option<Color32>, bool)>,
) -> egui::text::LayoutJob {
    let defaults = run_defaults(pres, ph, table);
    let px = PT * k * s;
    let mut job = egui::text::LayoutJob::default();
    let n = body.paras.len();
    for (i, para) in body.paras.iter().enumerate() {
        let (tl, _) = indent_of(para);
        let first = para.runs.first().cloned().unwrap_or_default();
        let mut start = true;
        for r in para.runs.iter().filter(|r| !r.text.is_empty()) {
            let f = text_format(r, &defaults, &pres.theme, px, para.line);
            job.sections.push(egui::text::LayoutSection {
                leading_space: if start { tl * k } else { 0.0 },
                byte_range: job.text.len()..job.text.len() + r.text.len(),
                format: f,
            });
            job.text.push_str(&r.text);
            start = false;
        }
        if i + 1 < n || start {
            let f = text_format(&first, &defaults, &pres.theme, px, para.line);
            let nl = if i + 1 < n { "\n" } else { "" };
            if start && nl.is_empty() {
                // empty last paragraph: an empty section keeps the line height and indent
                job.sections.push(egui::text::LayoutSection { leading_space: tl * k, byte_range: job.text.len()..job.text.len(), format: f });
            } else {
                job.sections.push(egui::text::LayoutSection {
                    leading_space: if start { tl * k } else { 0.0 },
                    byte_range: job.text.len()..job.text.len() + nl.len(),
                    format: f,
                });
                job.text.push_str(nl);
            }
        }
    }
    job.wrap.max_width = if body.wrap { width } else { f32::INFINITY };
    job
}

/// Aligns each row of a left-aligned edit galley the way its paragraph is aligned. The glyphs themselves
/// move (not the rows), so caret placement and hit-testing in a text field stay right.
pub fn align_rows(g: Arc<Galley>, body: &TextBody, width: f32) -> Arc<Galley> {
    if !width.is_finite() || body.paras.iter().all(|p| matches!(p.align, m::HAlign::Left | m::HAlign::Justify)) {
        return g;
    }
    let mut g = (*g).clone();
    let mut para = 0;
    for pr in &mut g.rows {
        let align = body.paras.get(para).map(|p| p.align).unwrap_or_default();
        if pr.row.ends_with_newline {
            para += 1;
        }
        let used = pr.row.glyphs.iter().rev().find(|gl| gl.chr != ' ' && gl.chr != '\n').map(|gl| gl.pos.x + gl.advance_width).unwrap_or(0.0);
        let dx = match align {
            m::HAlign::Center => (width - used) / 2.0,
            m::HAlign::Right => width - used,
            _ => 0.0,
        }
        .max(0.0);
        if dx <= 0.0 {
            continue;
        }
        let mut row = (*pr.row).clone();
        for gl in &mut row.glyphs {
            gl.pos.x += dx;
        }
        for v in &mut row.visuals.mesh.vertices {
            v.pos.x += dx;
        }
        row.visuals.mesh_bounds = row.visuals.mesh_bounds.translate(vec2(dx, 0.0));
        row.size.x += dx;
        pr.row = Arc::new(row);
    }
    g.rect = g.rect.union(Rect::from_min_size(g.rect.min, vec2(width, g.rect.height())));
    g.mesh_bounds = g.rows.iter().fold(g.mesh_bounds, |r, pr| r.union(pr.row.visuals.mesh_bounds.translate(pr.pos.to_vec2())));
    Arc::new(g)
}

/// Bullet labels for an edit galley: (paragraph index, label) for paragraphs that show one.
pub fn edit_bullets(body: &TextBody) -> Vec<(usize, String)> {
    (0..body.paras.len()).filter(|i| !body.paras[*i].is_empty()).filter_map(|i| bullet_text(&body.paras, i).map(|t| (i, t))).collect()
}
