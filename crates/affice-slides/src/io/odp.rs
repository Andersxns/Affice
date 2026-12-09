//! OpenDocument presentations (.odp).

use crate::model::Element as El;
use crate::model::*;
use affice_core::package::{Package, PackageWriter};
use affice_core::units::parse_length_px;
use affice_core::xml::{self, escape, Element as X};
use affice_core::{Color, Error, Result};
use std::collections::HashMap;

#[derive(Clone, Default)]
struct GStyle {
    fill: Option<Fill>,
    stroke: Option<Option<Stroke>>,
    text: TextRun,
    anchor: Option<VAlign>,
    align: Option<HAlign>,
    shrink: bool,
    pad: Option<[f32; 4]>,
}

struct Styles {
    graphic: HashMap<String, GStyle>,
    para: HashMap<String, (Option<HAlign>, TextRun)>,
    text: HashMap<String, TextRun>,
    page_bg: HashMap<String, Fill>,
    transitions: HashMap<String, TransitionKind>,
}

fn len(v: Option<&str>) -> Option<f32> {
    v.and_then(parse_length_px)
}

fn text_props(t: &X, r: &mut TextRun) {
    if let Some(w) = t.attr("fo:font-weight") {
        r.bold = w == "bold" || w.parse::<u32>().is_ok_and(|n| n >= 600);
    }
    if let Some(s) = t.attr("fo:font-style") {
        r.italic = s == "italic";
    }
    if let Some(u) = t.attr("style:text-underline-style") {
        r.underline = u != "none";
    }
    if let Some(u) = t.attr("style:text-line-through-style") {
        r.strike = u != "none";
    }
    if let Some(c) = t.attr("fo:color").and_then(Color::parse) {
        r.color = Some(Paint::Rgb(c));
    }
    if let Some(sz) = t.attr("fo:font-size").filter(|v| v.ends_with("pt")) {
        r.size = sz.trim_end_matches("pt").parse().ok();
    }
    if let Some(f) = t.attr("style:font-name").or(t.attr("fo:font-family")) {
        r.font = Some(super::pptx::map_font(f.trim_matches('\'')));
    }
}

fn graphic_props(g: &X, st: &mut GStyle, gradients: &HashMap<String, Fill>, images: &HashMap<String, Vec<u8>>) {
    match g.attr("draw:fill") {
        Some("none") => st.fill = Some(Fill::None),
        Some("solid") => st.fill = g.attr("draw:fill-color").and_then(Color::parse).map(|c| Fill::Solid(Paint::Rgb(c))),
        Some("gradient") => st.fill = g.attr("draw:fill-gradient-name").and_then(|n| gradients.get(n)).cloned(),
        Some("bitmap") => st.fill = g.attr("draw:fill-image-name").and_then(|n| images.get(n)).map(|d| Fill::Image(d.clone())),
        _ => {
            if st.fill.is_none() {
                if let Some(c) = g.attr("draw:fill-color").and_then(Color::parse) {
                    st.fill = Some(Fill::Solid(Paint::Rgb(c)));
                }
            }
        }
    }
    match g.attr("draw:stroke") {
        Some("none") => st.stroke = Some(None),
        Some(kind) => {
            let paint = Paint::Rgb(g.attr("svg:stroke-color").and_then(Color::parse).unwrap_or(Color::rgb(0x34, 0x65, 0xa4)));
            let width = len(g.attr("svg:stroke-width")).unwrap_or(1.0).max(0.75);
            st.stroke = Some(Some(Stroke {
                paint,
                width,
                dash: if kind == "dash" { Dash::Dash } else { Dash::Solid },
                head: if g.attr("draw:marker-start").is_some() { Arrow::Triangle } else { Arrow::None },
                tail: if g.attr("draw:marker-end").is_some() { Arrow::Triangle } else { Arrow::None },
            }));
        }
        None => {}
    }
    st.anchor = match g.attr("draw:textarea-vertical-align") {
        Some("middle") => Some(VAlign::Middle),
        Some("bottom") => Some(VAlign::Bottom),
        Some("top") => Some(VAlign::Top),
        _ => st.anchor,
    };
    if g.attr("draw:fit-to-size") == Some("shrink-to-fit") || g.attr("style:shrink-to-fit") == Some("true") {
        st.shrink = true;
    }
    if let (Some(l), Some(t), Some(r), Some(b)) =
        (len(g.attr("fo:padding-left")), len(g.attr("fo:padding-top")), len(g.attr("fo:padding-right")), len(g.attr("fo:padding-bottom")))
    {
        st.pad = Some([l, t, r, b]);
    }
}

fn read_styles(roots: &[&X], pkg: Option<&Package>) -> Styles {
    let mut st = Styles { graphic: HashMap::new(), para: HashMap::new(), text: HashMap::new(), page_bg: HashMap::new(), transitions: HashMap::new() };
    let mut gradients = HashMap::new();
    let mut images = HashMap::new();
    for root in roots {
        if let Some(s) = root.child("styles") {
            for g in s.children_named("gradient") {
                if let (Some(n), Some(a), Some(b)) =
                    (g.attr("draw:name"), g.attr("draw:start-color").and_then(Color::parse), g.attr("draw:end-color").and_then(Color::parse))
                {
                    let angle = g
                        .attr("draw:angle")
                        .and_then(|v| v.trim_end_matches("deg").parse::<f32>().ok())
                        .map(|a| if a > 360.0 { a / 10.0 } else { a })
                        .unwrap_or(0.0);
                    gradients.insert(n.to_string(), Fill::Gradient(vec![(0.0, Paint::Rgb(a)), (1.0, Paint::Rgb(b))], (90.0 - angle).rem_euclid(360.0)));
                }
            }
            for f in s.children_named("fill-image") {
                if let (Some(n), Some(href), Some(p)) = (f.attr("draw:name"), f.attr("xlink:href"), pkg) {
                    if let Some(d) = p.get(href) {
                        images.insert(n.to_string(), d.to_vec());
                    }
                }
            }
        }
    }
    for _ in 0..2 {
        for root in roots {
            for container in root.elements().filter(|e| matches!(e.local(), "styles" | "automatic-styles")) {
                for e in container.children_named("style") {
                    let Some(name) = e.attr("style:name") else { continue };
                    match e.attr("style:family") {
                        Some("graphic") | Some("presentation") => {
                            let mut g = e.attr("style:parent-style-name").and_then(|p| st.graphic.get(p).cloned()).unwrap_or_default();
                            if let Some(gp) = e.child("graphic-properties") {
                                graphic_props(gp, &mut g, &gradients, &images);
                            }
                            if let Some(tp) = e.child("text-properties") {
                                text_props(tp, &mut g.text);
                            }
                            if let Some(pp) = e.child("paragraph-properties") {
                                g.align = align(pp.attr("fo:text-align")).or(g.align);
                            }
                            st.graphic.insert(name.into(), g);
                        }
                        Some("paragraph") => {
                            let mut r = TextRun::default();
                            if let Some(tp) = e.child("text-properties") {
                                text_props(tp, &mut r);
                            }
                            let a = e.child("paragraph-properties").and_then(|pp| align(pp.attr("fo:text-align")));
                            st.para.insert(name.into(), (a, r));
                        }
                        Some("text") => {
                            let mut r = TextRun::default();
                            if let Some(tp) = e.child("text-properties") {
                                text_props(tp, &mut r);
                            }
                            st.text.insert(name.into(), r);
                        }
                        Some("drawing-page") => {
                            if let Some(dp) = e.child("drawing-page-properties") {
                                let mut g = GStyle::default();
                                graphic_props(dp, &mut g, &gradients, &images);
                                if let Some(f) = g.fill.filter(|f| *f != Fill::None) {
                                    st.page_bg.insert(name.into(), f);
                                }
                                let t = match dp.attr("smil:type").or(dp.attr("presentation:transition-type")) {
                                    Some("fade") => TransitionKind::Fade,
                                    Some("pushWipe" | "push") => TransitionKind::Push,
                                    Some("barWipe" | "irisWipe" | "clockWipe") => TransitionKind::Wipe,
                                    Some("slideWipe") => TransitionKind::Cover,
                                    Some("zoom" | "fourBoxWipe") => TransitionKind::Zoom,
                                    Some(_) => TransitionKind::Fade,
                                    None => TransitionKind::None,
                                };
                                st.transitions.insert(name.into(), t);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    st
}

fn align(v: Option<&str>) -> Option<HAlign> {
    Some(match v? {
        "center" => HAlign::Center,
        "end" | "right" => HAlign::Right,
        "justify" => HAlign::Justify,
        _ => HAlign::Left,
    })
}

fn merge_run(base: &mut TextRun, o: &TextRun) {
    if o.bold {
        base.bold = true;
    }
    if o.italic {
        base.italic = true;
    }
    if o.underline {
        base.underline = true;
    }
    if o.strike {
        base.strike = true;
    }
    if o.color.is_some() {
        base.color = o.color;
    }
    if o.size.is_some() {
        base.size = o.size;
    }
    if o.font.is_some() {
        base.font = o.font.clone();
    }
}

struct Reader<'a> {
    st: Styles,
    pkg: Option<&'a Package>,
    next: u64,
}

impl Reader<'_> {
    fn inline(&self, e: &X, run: &TextRun, para: &mut TextPara) {
        for n in &e.children {
            match n {
                xml::Node::Text(t) => {
                    let len = para.len();
                    para.insert(len, &t.replace('\n', " "), run);
                }
                xml::Node::Element(c) => match c.local() {
                    "span" => {
                        let mut r = run.clone();
                        if let Some(s) = c.attr("text:style-name").and_then(|s| self.st.text.get(s)) {
                            merge_run(&mut r, s);
                        }
                        self.inline(c, &r, para);
                    }
                    "a" => {
                        let mut r = run.clone();
                        r.link = c.attr("xlink:href").map(String::from);
                        self.inline(c, &r, para);
                    }
                    "s" => {
                        let k = c.attr("text:c").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1);
                        let len = para.len();
                        para.insert(len, &" ".repeat(k), run);
                    }
                    "tab" => {
                        let len = para.len();
                        para.insert(len, "\t", run);
                    }
                    "page-number" => {
                        let len = para.len();
                        para.insert(len, "‹#›", run);
                    }
                    _ => self.inline(c, run, para),
                },
            }
        }
    }
    fn text(&self, e: &X, base: &TextRun, align: Option<HAlign>) -> TextBody {
        let mut body = TextBody { paras: vec![], ..Default::default() };
        self.text_into(e, base, align, 0, None, &mut body.paras);
        if body.paras.is_empty() {
            body.paras.push(TextPara::default());
        }
        body
    }
    fn text_into(&self, e: &X, base: &TextRun, align: Option<HAlign>, level: u8, bullet: Option<Bullet>, out: &mut Vec<TextPara>) {
        for c in e.elements() {
            match c.local() {
                "p" | "h" => {
                    let mut run = base.clone();
                    let mut para = TextPara { level, bullet: bullet.clone(), align: align.unwrap_or_default(), ..Default::default() };
                    if let Some((a, r)) = c.attr("text:style-name").and_then(|s| self.st.para.get(s)) {
                        merge_run(&mut run, r);
                        if let Some(a) = a {
                            para.align = *a;
                        }
                    }
                    self.inline(c, &run, &mut para);
                    out.push(para);
                }
                "list" => {
                    let numbered = c.attr("text:style-name").is_some_and(|s| s.to_ascii_lowercase().contains("num"));
                    for item in c.elements() {
                        let next_level = if out.is_empty() && level == 0 && bullet.is_none() { 0 } else { level + if bullet.is_some() { 1 } else { 0 } };
                        let b = Some(if numbered { Bullet::Number } else { Bullet::Char("•".into()) });
                        self.text_into(item, base, align, next_level, b, out);
                    }
                }
                "list-item" | "list-header" => self.text_into(c, base, align, level, bullet.clone(), out),
                _ => {}
            }
        }
    }
    fn base(&mut self, e: &X) -> El {
        self.next += 1;
        let mut x = len(e.attr("svg:x")).unwrap_or(0.0);
        let mut y = len(e.attr("svg:y")).unwrap_or(0.0);
        let w = len(e.attr("svg:width")).unwrap_or(0.0);
        let h = len(e.attr("svg:height")).unwrap_or(0.0);
        let mut rot = 0.0;
        if let Some(t) = e.attr("draw:transform") {
            // "rotate (0.5236) translate (3cm 4cm)"
            if let Some(r) =
                t.split("rotate").nth(1).and_then(|s| s.trim().trim_start_matches('(').split(')').next()).and_then(|v| v.trim().parse::<f32>().ok())
            {
                rot = -r.to_degrees();
            }
            if let Some(tr) = t.split("translate").nth(1).and_then(|s| s.trim().trim_start_matches('(').split(')').next()) {
                let parts: Vec<f32> = tr.split_whitespace().filter_map(parse_length_px).collect();
                if parts.len() == 2 {
                    // the translation moves the rotated top-left corner; recover the unrotated box
                    let a = (-rot).to_radians();
                    let (cx, cy) = (w / 2.0, h / 2.0);
                    let rcx = cx * a.cos() - cy * a.sin();
                    let rcy = cx * a.sin() + cy * a.cos();
                    x = parts[0] + rcx - cx;
                    y = parts[1] + rcy - cy;
                }
            }
        }
        El {
            id: self.next,
            x,
            y,
            w,
            h,
            rot: rot.rem_euclid(360.0),
            flip_h: false,
            flip_v: false,
            placeholder: None,
            name: e.attr("draw:name").unwrap_or("").into(),
            content: Content::Group(vec![]),
        }
    }
    fn gstyle(&self, e: &X) -> GStyle {
        let mut g = e.attr("presentation:style-name").and_then(|s| self.st.graphic.get(s)).cloned().unwrap_or_default();
        if let Some(d) = e.attr("draw:style-name").and_then(|s| self.st.graphic.get(s)) {
            let d = d.clone();
            if d.fill.is_some() {
                g.fill = d.fill;
            }
            if d.stroke.is_some() {
                g.stroke = d.stroke;
            }
            merge_run(&mut g.text, &d.text);
            g.anchor = d.anchor.or(g.anchor);
            g.align = d.align.or(g.align);
            g.shrink |= d.shrink;
            g.pad = d.pad.or(g.pad);
        }
        g
    }
    fn element(&mut self, e: &X) -> Option<El> {
        let mut el = self.base(e);
        let g = self.gstyle(e);
        match e.local() {
            "frame" => {
                let class = e.attr("presentation:class");
                el.placeholder = match class {
                    Some("title") => Some(Placeholder::Title),
                    Some("subtitle") => Some(Placeholder::Subtitle),
                    Some("outline") => Some(Placeholder::Body),
                    Some("notes" | "page" | "header" | "footer" | "date-time" | "page-number") => return None,
                    _ => None,
                };
                if let Some(tb) = e.child("text-box") {
                    let mut text = self.text(tb, &g.text, g.align);
                    if el.placeholder == Some(Placeholder::Body) {
                        for p in &mut text.paras {
                            if p.bullet.is_none() {
                                p.bullet = Some(Bullet::Char("•".into()));
                            }
                        }
                    }
                    text.anchor = g.anchor.unwrap_or(if el.placeholder == Some(Placeholder::Title) { VAlign::Middle } else { VAlign::Top });
                    text.shrink = g.shrink;
                    if let Some(p) = g.pad {
                        text.inset = p;
                    }
                    el.content = Content::Shape(Shape {
                        geom: Geom::Rect,
                        custom: vec![],
                        fill: g.fill.clone().unwrap_or(Fill::None),
                        stroke: g.stroke.clone().flatten(),
                        text,
                        textbox: true,
                    });
                    return Some(el);
                }
                if let Some(img) = e.child("image") {
                    let data = match img.attr("xlink:href") {
                        Some(h) => self.pkg?.get(h.trim_start_matches("./"))?.to_vec(),
                        None => {
                            use base64::Engine;
                            base64::engine::general_purpose::STANDARD.decode(img.child("binary-data")?.text().split_whitespace().collect::<String>()).ok()?
                        }
                    };
                    if affice_core::package::sniff_image(&data) == "application/octet-stream" {
                        return None;
                    }
                    el.content = Content::Picture(Picture { data, crop: [0.0; 4], stroke: None });
                    return Some(el);
                }
                if let Some(t) = e.child("table") {
                    let mut rows = Vec::new();
                    let mut cells = Vec::new();
                    let cols = t
                        .children_named("table-column")
                        .map(|c| c.attr("table:number-columns-repeated").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1))
                        .sum::<usize>()
                        .max(1);
                    let mut trs: Vec<&X> = t.children_named("table-row").collect();
                    if let Some(h) = t.child("table-header-rows") {
                        trs = h.children_named("table-row").chain(trs).collect();
                    }
                    for tr in &trs {
                        rows.push(el.h / trs.len().max(1) as f32);
                        let mut row = Vec::new();
                        for c in tr.elements() {
                            match c.local() {
                                "table-cell" => row.push(Cell {
                                    text: TextBody { inset: [7.0, 4.0, 7.0, 4.0], ..self.text(c, &TextRun { size: Some(14.0), ..Default::default() }, None) },
                                    colspan: c.attr("table:number-columns-spanned").and_then(|v| v.parse().ok()).unwrap_or(1),
                                    rowspan: c.attr("table:number-rows-spanned").and_then(|v| v.parse().ok()).unwrap_or(1),
                                    ..Default::default()
                                }),
                                "covered-table-cell" => row.push(Cell { merged: true, ..Default::default() }),
                                _ => {}
                            }
                        }
                        while row.len() < cols {
                            row.push(Cell::default());
                        }
                        cells.push(row);
                    }
                    el.content = Content::Table(SlideTable {
                        cols: vec![el.w / cols as f32; cols],
                        rows,
                        cells,
                        header: t.attr("table:use-first-row-styles") == Some("true"),
                        banded: t.attr("table:use-banding-rows-styles") == Some("true"),
                    });
                    return Some(el);
                }
                None
            }
            "custom-shape" | "rect" | "ellipse" | "circle" | "polygon" | "line" | "connector" | "path" | "polyline" => {
                let mut geom = match e.local() {
                    "ellipse" | "circle" => Geom::Ellipse,
                    "line" | "connector" => Geom::Line,
                    _ => Geom::Rect,
                };
                let mut custom = vec![];
                if let Some(eg) = e.child("enhanced-geometry") {
                    let ty = eg.attr("draw:type").unwrap_or("rectangle");
                    geom = match ty {
                        "rectangle" | "non-primitive" => Geom::Rect,
                        "round-rectangle" => Geom::RoundRect,
                        "ellipse" | "circle" => Geom::Ellipse,
                        "isosceles-triangle" => Geom::Triangle,
                        "right-triangle" => Geom::RtTriangle,
                        "diamond" => Geom::Diamond,
                        "parallelogram" => Geom::Parallelogram,
                        "trapezoid" => Geom::Trapezoid,
                        "pentagon" => Geom::Pentagon,
                        "hexagon" => Geom::Hexagon,
                        "octagon" => Geom::Octagon,
                        "star5" => Geom::Star5,
                        "right-arrow" => Geom::RightArrow,
                        "left-arrow" => Geom::LeftArrow,
                        "up-arrow" => Geom::UpArrow,
                        "down-arrow" => Geom::DownArrow,
                        "chevron" => Geom::Chevron,
                        "pentagon-right" => Geom::HomePlate,
                        "cross" => Geom::Plus,
                        "heart" => Geom::Heart,
                        "cloud" => Geom::Cloud,
                        "rectangular-callout" | "round-rectangular-callout" => Geom::WedgeRectCallout,
                        t => Geom::from_prst(t.trim_start_matches("ooxml-")).unwrap_or(Geom::Rect),
                    };
                }
                if e.local() == "polygon" || e.local() == "polyline" {
                    if let (Some(pts), Some(vb)) = (e.attr("draw:points"), e.attr("svg:viewBox")) {
                        let v: Vec<f32> = vb.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                        if v.len() == 4 && v[2] > 0.0 && v[3] > 0.0 {
                            let path: Vec<(f32, f32)> = pts
                                .split_whitespace()
                                .filter_map(|p| {
                                    let (a, b) = p.split_once(',')?;
                                    Some(((a.parse::<f32>().ok()? - v[0]) / v[2], (b.parse::<f32>().ok()? - v[1]) / v[3]))
                                })
                                .collect();
                            if path.len() > 1 {
                                custom.push(path);
                            }
                        }
                    }
                }
                if geom == Geom::Line && e.local() == "line" {
                    let x1 = len(e.attr("svg:x1")).unwrap_or(0.0);
                    let y1 = len(e.attr("svg:y1")).unwrap_or(0.0);
                    let x2 = len(e.attr("svg:x2")).unwrap_or(0.0);
                    let y2 = len(e.attr("svg:y2")).unwrap_or(0.0);
                    el.x = x1.min(x2);
                    el.y = y1.min(y2);
                    el.w = (x2 - x1).abs();
                    el.h = (y2 - y1).abs();
                    el.flip_h = x2 < x1;
                    el.flip_v = y2 < y1;
                }
                let mut text = self.text(e, &g.text, g.align.or(Some(HAlign::Center)));
                text.anchor = g.anchor.unwrap_or(VAlign::Middle);
                if let Some(p) = g.pad {
                    text.inset = p;
                }
                let default_fill = if geom == Geom::Line { Fill::None } else { Fill::Solid(Paint::Rgb(Color::rgb(0x72, 0x9f, 0xcf))) };
                let default_stroke =
                    Some(Stroke { paint: Paint::Rgb(Color::rgb(0x34, 0x65, 0xa4)), width: 1.0, dash: Dash::Solid, head: Arrow::None, tail: Arrow::None });
                el.content = Content::Shape(Shape {
                    geom,
                    custom,
                    fill: g.fill.clone().unwrap_or(default_fill),
                    stroke: g.stroke.clone().unwrap_or(default_stroke),
                    text,
                    textbox: false,
                });
                Some(el)
            }
            "g" => {
                let mut kids = Vec::new();
                for c in e.elements() {
                    if let Some(k) = self.element(c) {
                        kids.push(k);
                    }
                }
                if kids.is_empty() {
                    return None;
                }
                let x0 = kids.iter().map(|k| k.x).fold(f32::MAX, f32::min);
                let y0 = kids.iter().map(|k| k.y).fold(f32::MAX, f32::min);
                let x1 = kids.iter().map(|k| k.x + k.w).fold(f32::MIN, f32::max);
                let y1 = kids.iter().map(|k| k.y + k.h).fold(f32::MIN, f32::max);
                (el.x, el.y, el.w, el.h) = (x0, y0, x1 - x0, y1 - y0);
                el.content = Content::Group(kids);
                Some(el)
            }
            _ => None,
        }
    }
}

pub fn read(bytes: &[u8]) -> Result<Presentation> {
    let flat;
    let pkg;
    let (content, styles, pkg_ref): (X, Option<X>, Option<&Package>) = if bytes.starts_with(b"<?xml") || bytes.starts_with(b"<office") {
        flat = xml::parse(&String::from_utf8_lossy(bytes))?;
        (flat, None, None)
    } else {
        pkg = Package::open(bytes)?;
        (pkg.xml("content.xml")?, pkg.xml("styles.xml").ok(), Some(&pkg))
    };
    let mut roots: Vec<&X> = Vec::new();
    if let Some(s) = &styles {
        roots.push(s);
    }
    roots.push(&content);
    let st = read_styles(&roots, pkg_ref);
    let mut pres = Presentation { slides: vec![], ..Default::default() };
    let style_root = styles.as_ref().unwrap_or(&content);
    if let Some(pl) = style_root.find("page-layout-properties") {
        if let (Some(w), Some(h)) = (len(pl.attr("fo:page-width")), len(pl.attr("fo:page-height"))) {
            pres.width = w;
            pres.height = h;
        }
    }
    // master page backgrounds
    let mut master_bg: HashMap<String, Fill> = HashMap::new();
    let mut master_decor: HashMap<String, X> = HashMap::new();
    if let Some(ms) = style_root.find("master-styles") {
        for m in ms.children_named("master-page") {
            if let Some(name) = m.attr("style:name") {
                if let Some(bg) = m.attr("draw:style-name").and_then(|s| st.page_bg.get(s)) {
                    master_bg.insert(name.into(), bg.clone());
                }
                master_decor.insert(name.into(), m.clone());
            }
        }
    }
    let body = content.find("presentation").ok_or_else(|| Error::Format("not a presentation".into()))?;
    let mut r = Reader { st, pkg: pkg_ref, next: 0 };
    for (i, page) in body.children_named("page").enumerate() {
        let master = page.attr("draw:master-page-name").unwrap_or("");
        let mut els = Vec::new();
        if let Some(m) = master_decor.get(master) {
            for c in m.elements() {
                if c.attr("presentation:class").is_none() {
                    if let Some(e) = r.element(c) {
                        els.push(e);
                    }
                }
            }
        }
        for c in page.elements() {
            if let Some(e) = r.element(c) {
                els.push(e);
            }
        }
        let style = page.attr("draw:style-name");
        let bg = style.and_then(|s| r.st.page_bg.get(s)).cloned().or_else(|| master_bg.get(master).cloned());
        if i == 0 {
            if let Some(b) = master_bg.get(master) {
                pres.background = b.clone();
            }
        }
        let notes = page
            .child("notes")
            .map(|n| {
                let mut out = Vec::new();
                for f in n.children_named("frame") {
                    if f.attr("presentation:class") == Some("notes") {
                        if let Some(tb) = f.child("text-box") {
                            out.extend(tb.children_named("p").map(|p| p.text()));
                        }
                    }
                }
                out.join("\n")
            })
            .unwrap_or_default();
        let transition = Transition { kind: style.and_then(|s| r.st.transitions.get(s)).copied().unwrap_or_default(), ..Default::default() };
        // the first title-like frame on a page with a subtitle is a centred title
        if els.iter().any(|e| e.placeholder == Some(Placeholder::Subtitle)) {
            for e in &mut els {
                if e.placeholder == Some(Placeholder::Title) {
                    e.placeholder = Some(Placeholder::CenterTitle);
                }
            }
        }
        pres.slides.push(Slide {
            elements: els,
            background: bg.filter(|b| *b != pres.background),
            notes,
            transition,
            animations: vec![],
            hidden: false,
            layout: Layout::TitleAndContent,
        });
    }
    if let Some(m) = pkg_ref.and_then(|p| p.xml("meta.xml").ok()).as_ref().and_then(|m| m.find("meta")) {
        pres.title = m.child("title").map(|t| t.text()).unwrap_or_default();
        pres.author = m.child("initial-creator").or(m.child("creator")).map(|t| t.text()).unwrap_or_default();
    }
    if pres.slides.is_empty() {
        let s = pres.new_slide(Layout::Title);
        pres.slides.push(s);
    }
    pres.next_id = r.next + 1;
    Ok(pres)
}

// ------------------------------------------------------------------ writing

const NS: &str = "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\" xmlns:presentation=\"urn:oasis:names:tc:opendocument:xmlns:presentation:1.0\" xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\" xmlns:smil=\"urn:oasis:names:tc:opendocument:xmlns:smil-compatible:1.0\" xmlns:anim=\"urn:oasis:names:tc:opendocument:xmlns:animation:1.0\" office:version=\"1.3\"";

fn pt(v: f32) -> String {
    format!("{:.2}pt", v * 0.75)
}

struct W<'a> {
    pres: &'a Presentation,
    auto: String,
    styles: String,
    n: usize,
    images: Vec<(String, Vec<u8>)>,
    cache: HashMap<String, String>,
}

impl W<'_> {
    fn style(&mut self, family: &str, body: &str) -> String {
        let key = format!("{family}|{body}");
        if let Some(n) = self.cache.get(&key) {
            return n.clone();
        }
        self.n += 1;
        let name = format!("{}{}", &family[..2], self.n);
        self.auto.push_str(&format!("<style:style style:name=\"{name}\" style:family=\"{family}\">{body}</style:style>"));
        self.cache.insert(key, name.clone());
        name
    }
    fn fill_attrs(&mut self, f: &Fill) -> String {
        let theme = &self.pres.theme;
        match f {
            Fill::None => " draw:fill=\"none\"".into(),
            Fill::Solid(p) => format!(" draw:fill=\"solid\" draw:fill-color=\"{}\"{}", p.resolve(theme).css(), opacity(p.resolve(theme))),
            Fill::Gradient(stops, angle) => {
                self.n += 1;
                let name = format!("Gradient{}", self.n);
                let a = stops.first().map(|s| s.1.resolve(theme)).unwrap_or(Color::WHITE);
                let b = stops.last().map(|s| s.1.resolve(theme)).unwrap_or(Color::BLACK);
                self.styles.push_str(&format!("<draw:gradient draw:name=\"{name}\" draw:style=\"linear\" draw:start-color=\"{}\" draw:end-color=\"{}\" draw:start-intensity=\"100%\" draw:end-intensity=\"100%\" draw:angle=\"{}deg\" draw:border=\"0%\"/>", a.css(), b.css(), (90.0 - angle).rem_euclid(360.0) as i32));
                format!(" draw:fill=\"gradient\" draw:fill-gradient-name=\"{name}\"")
            }
            Fill::Image(data) => {
                self.n += 1;
                let name = format!("Bitmap{}", self.n);
                let path = format!("Pictures/{name}.{}", affice_core::package::image_ext(affice_core::package::sniff_image(data)));
                self.images.push((path.clone(), data.clone()));
                self.styles.push_str(&format!(
                    "<draw:fill-image draw:name=\"{name}\" xlink:href=\"{path}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/>"
                ));
                format!(" draw:fill=\"bitmap\" draw:fill-image-name=\"{name}\" style:repeat=\"stretch\"")
            }
        }
    }
    fn stroke_attrs(&self, s: &Option<Stroke>) -> String {
        match s {
            None => " draw:stroke=\"none\"".into(),
            Some(s) => {
                let mut a = format!(
                    " draw:stroke=\"{}\" svg:stroke-color=\"{}\" svg:stroke-width=\"{}\"",
                    if s.dash == Dash::Solid { "solid" } else { "dash" },
                    s.paint.resolve(&self.pres.theme).css(),
                    pt(s.width)
                );
                if s.tail == Arrow::Triangle {
                    a.push_str(" draw:marker-end=\"Arrow\" draw:marker-end-width=\"0.3cm\"");
                }
                if s.head == Arrow::Triangle {
                    a.push_str(" draw:marker-start=\"Arrow\" draw:marker-start-width=\"0.3cm\"");
                }
                a
            }
        }
    }
    fn text(&mut self, t: &TextBody, ph: Option<Placeholder>) -> String {
        let (dfont, dsize, dcolor) = self.pres.default_run(ph);
        let mut out = String::new();
        let mut open_lists = 0usize;
        for p in &t.paras {
            let want = if p.bullet.is_some() { p.level as usize + 1 } else { 0 };
            while open_lists > want {
                out.push_str("</text:list-item></text:list>");
                open_lists -= 1;
            }
            if open_lists == want && want > 0 {
                out.push_str("</text:list-item><text:list-item>");
            }
            while open_lists < want {
                let style = if matches!(p.bullet, Some(Bullet::Number)) { " text:style-name=\"LNum\"" } else { " text:style-name=\"LBul\"" };
                out.push_str(&format!("<text:list{}><text:list-item>", if open_lists == 0 { style } else { "" }));
                open_lists += 1;
            }
            let algn = match p.align {
                HAlign::Left => "start",
                HAlign::Center => "center",
                HAlign::Right => "end",
                HAlign::Justify => "justify",
            };
            let mut pp = format!(" fo:text-align=\"{algn}\"");
            if let Some(b) = p.before {
                pp.push_str(&format!(" fo:margin-top=\"{b}pt\""));
            }
            if let Some(a) = p.after {
                pp.push_str(&format!(" fo:margin-bottom=\"{a}pt\""));
            }
            if let Some(l) = p.line {
                pp.push_str(&format!(" fo:line-height=\"{}%\"", (l * 100.0) as i32));
            }
            let ps = self.style("paragraph", &format!("<style:paragraph-properties{pp}/>"));
            out.push_str(&format!("<text:p text:style-name=\"{ps}\">"));
            for r in &p.runs {
                let size = r.size.unwrap_or(if ph == Some(Placeholder::Body) { (dsize - 2.0 * p.level as f32).max(10.0) } else { dsize });
                let mut tp = format!(
                    " fo:font-size=\"{size}pt\" fo:color=\"{}\" style:font-name=\"{1}\" fo:font-family=\"{1}\"",
                    r.color.map(|c| c.resolve(&self.pres.theme)).unwrap_or(dcolor).css(),
                    escape(r.font.as_deref().unwrap_or(&dfont))
                );
                if r.bold {
                    tp.push_str(" fo:font-weight=\"bold\"");
                }
                if r.italic {
                    tp.push_str(" fo:font-style=\"italic\"");
                }
                if r.underline {
                    tp.push_str(" style:text-underline-style=\"solid\" style:text-underline-width=\"auto\" style:text-underline-color=\"font-color\"");
                }
                if r.strike {
                    tp.push_str(" style:text-line-through-style=\"solid\"");
                }
                let ts = self.style("text", &format!("<style:text-properties{tp}/>"));
                let body = escape(&r.text).replace("‹#›", "<text:page-number>1</text:page-number>");
                match &r.link {
                    Some(l) => out.push_str(&format!(
                        "<text:span text:style-name=\"{ts}\"><text:a xlink:href=\"{}\" xlink:type=\"simple\">{body}</text:a></text:span>",
                        escape(l)
                    )),
                    None => out.push_str(&format!("<text:span text:style-name=\"{ts}\">{body}</text:span>")),
                }
            }
            out.push_str("</text:p>");
        }
        while open_lists > 0 {
            out.push_str("</text:list-item></text:list>");
            open_lists -= 1;
        }
        out
    }
    fn frame_attrs(&self, el: &El) -> String {
        if el.rot != 0.0 {
            let a = (-el.rot).to_radians();
            let (cx, cy) = (el.w / 2.0, el.h / 2.0);
            let rcx = cx * a.cos() - cy * a.sin();
            let rcy = cx * a.sin() + cy * a.cos();
            let tx = el.x + cx - rcx;
            let ty = el.y + cy - rcy;
            format!(
                " svg:width=\"{}\" svg:height=\"{}\" draw:transform=\"rotate ({}) translate ({} {})\"",
                pt(el.w),
                pt(el.h),
                (-el.rot).to_radians(),
                pt(tx),
                pt(ty)
            )
        } else {
            format!(" svg:x=\"{}\" svg:y=\"{}\" svg:width=\"{}\" svg:height=\"{}\"", pt(el.x), pt(el.y), pt(el.w), pt(el.h))
        }
    }
    fn element(&mut self, el: &El) -> String {
        let fa = self.frame_attrs(el);
        let name = escape(&el.name);
        match &el.content {
            Content::Shape(s) => {
                let anchor = match s.text.anchor {
                    VAlign::Top => "top",
                    VAlign::Middle => "middle",
                    VAlign::Bottom => "bottom",
                };
                let pad = format!(
                    " fo:padding-left=\"{}\" fo:padding-top=\"{}\" fo:padding-right=\"{}\" fo:padding-bottom=\"{}\"",
                    pt(s.text.inset[0]),
                    pt(s.text.inset[1]),
                    pt(s.text.inset[2]),
                    pt(s.text.inset[3])
                );
                let fill = self.fill_attrs(&s.fill);
                let stroke = self.stroke_attrs(&s.stroke);
                let shrink = if s.text.shrink { " draw:fit-to-size=\"false\" style:shrink-to-fit=\"true\"" } else { "" };
                let gs = self.style(
                    "graphic",
                    &format!(
                        "<style:graphic-properties{fill}{stroke} draw:textarea-vertical-align=\"{anchor}\" draw:auto-grow-height=\"false\"{pad}{shrink}/>"
                    ),
                );
                let text = self.text(&s.text, el.placeholder);
                if s.textbox && s.custom.is_empty() {
                    let class = match el.placeholder {
                        Some(Placeholder::Title | Placeholder::CenterTitle) => " presentation:class=\"title\"",
                        Some(Placeholder::Subtitle) => " presentation:class=\"subtitle\"",
                        Some(Placeholder::Body) => " presentation:class=\"outline\"",
                        _ => "",
                    };
                    return format!("<draw:frame draw:name=\"{name}\" draw:style-name=\"{gs}\"{class}{fa}><draw:text-box>{text}</draw:text-box></draw:frame>");
                }
                if s.geom == Geom::Line && s.custom.is_empty() {
                    let (x1, x2) = if el.flip_h { (el.x + el.w, el.x) } else { (el.x, el.x + el.w) };
                    let (y1, y2) = if el.flip_v { (el.y + el.h, el.y) } else { (el.y, el.y + el.h) };
                    return format!(
                        "<draw:line draw:name=\"{name}\" draw:style-name=\"{gs}\" svg:x1=\"{}\" svg:y1=\"{}\" svg:x2=\"{}\" svg:y2=\"{}\">{text}</draw:line>",
                        pt(x1),
                        pt(y1),
                        pt(x2),
                        pt(y2)
                    );
                }
                let paths = if s.custom.is_empty() { vec![s.geom.outline(el.w, el.h)] } else { s.custom.clone() };
                let mut d = String::new();
                for p in &paths {
                    for (i, (x, y)) in p.iter().enumerate() {
                        d.push_str(&format!("{} {} {} ", if i == 0 { "M" } else { "L" }, (x * 21600.0) as i32, (y * 21600.0) as i32));
                    }
                    d.push_str("Z ");
                }
                let ty = match (s.custom.is_empty(), s.geom) {
                    (true, Geom::Rect) => "rectangle",
                    (true, Geom::Ellipse) => "ellipse",
                    (true, Geom::RoundRect) => "round-rectangle",
                    _ => "non-primitive",
                };
                let mirror = format!(
                    "{}{}",
                    if el.flip_h { " draw:mirror-horizontal=\"true\"" } else { "" },
                    if el.flip_v { " draw:mirror-vertical=\"true\"" } else { "" }
                );
                format!("<draw:custom-shape draw:name=\"{name}\" draw:style-name=\"{gs}\"{fa}>{text}<draw:enhanced-geometry svg:viewBox=\"0 0 21600 21600\" draw:type=\"{ty}\" draw:enhanced-path=\"{}\"{mirror}/></draw:custom-shape>", d.trim())
            }
            Content::Picture(p) => {
                let path = format!("Pictures/img{}.{}", self.images.len() + 1, affice_core::package::image_ext(affice_core::package::sniff_image(&p.data)));
                self.images.push((path.clone(), p.data.clone()));
                let crop = if p.crop != [0.0; 4] {
                    let (nw, nh) = image_size(&p.data).unwrap_or((el.w as u32, el.h as u32));
                    format!(
                        " fo:clip=\"rect({}px, {}px, {}px, {}px)\"",
                        (p.crop[1] * nh as f32) as i32,
                        (p.crop[2] * nw as f32) as i32,
                        (p.crop[3] * nh as f32) as i32,
                        (p.crop[0] * nw as f32) as i32
                    )
                } else {
                    String::new()
                };
                let stroke = self.stroke_attrs(&p.stroke);
                let gs = self.style("graphic", &format!("<style:graphic-properties draw:fill=\"none\"{stroke}{crop}/>"));
                format!("<draw:frame draw:name=\"{name}\" draw:style-name=\"{gs}\"{fa}><draw:image xlink:href=\"{path}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/></draw:frame>")
            }
            Content::Table(t) => {
                let mut s = format!(
                    "<draw:frame draw:name=\"{name}\"{fa}><table:table table:use-first-row-styles=\"{}\" table:use-banding-rows-styles=\"{}\">",
                    t.header, t.banded
                );
                for w in &t.cols {
                    let cs = self.style("table-column", &format!("<style:table-column-properties style:column-width=\"{}\"/>", pt(*w)));
                    s.push_str(&format!("<table:table-column table:style-name=\"{cs}\"/>"));
                }
                for (ri, row) in t.cells.iter().enumerate() {
                    let rs = self.style("table-row", &format!("<style:table-row-properties style:row-height=\"{}\"/>", pt(*t.rows.get(ri).unwrap_or(&40.0))));
                    s.push_str(&format!("<table:table-row table:style-name=\"{rs}\">"));
                    for c in row {
                        if c.merged {
                            s.push_str("<table:covered-table-cell/>");
                            continue;
                        }
                        let fill = c.fill.or(if t.header && ri == 0 {
                            Some(Paint::theme(ThemeSlot::Accent1))
                        } else if t.banded && ri % 2 == 1 {
                            Some(Paint::Theme(ThemeSlot::Accent1, 0.8))
                        } else if t.banded {
                            Some(Paint::Theme(ThemeSlot::Accent1, 0.9))
                        } else {
                            None
                        });
                        let fill = fill.map(|p| format!(" draw:fill=\"solid\" draw:fill-color=\"{}\"", p.resolve(&self.pres.theme).css())).unwrap_or_default();
                        let cs = self.style(
                            "table-cell",
                            &format!("<style:graphic-properties{fill}/><style:table-cell-properties fo:border=\"0.5pt solid #ffffff\" fo:padding=\"4pt\"/>"),
                        );
                        let mut body = c.text.clone();
                        for p in &mut body.paras {
                            for r in &mut p.runs {
                                r.size.get_or_insert(14.0);
                                if t.header && ri == 0 {
                                    r.bold = true;
                                    r.color.get_or_insert(Paint::theme(ThemeSlot::Background));
                                }
                            }
                        }
                        let mut attrs = String::new();
                        if c.colspan > 1 {
                            attrs.push_str(&format!(" table:number-columns-spanned=\"{}\"", c.colspan));
                        }
                        if c.rowspan > 1 {
                            attrs.push_str(&format!(" table:number-rows-spanned=\"{}\"", c.rowspan));
                        }
                        let tx = self.text(&body, None);
                        s.push_str(&format!("<table:table-cell table:style-name=\"{cs}\"{attrs}>{tx}</table:table-cell>"));
                    }
                    s.push_str("</table:table-row>");
                }
                s.push_str("</table:table></draw:frame>");
                s
            }
            Content::Chart(c) => {
                // Charts are written as a simple drawn summary (ODF chart objects are not generated).
                let mut tb = TextBody::default();
                tb.paras = vec![TextPara {
                    runs: vec![TextRun { bold: true, ..TextRun::plain(if c.title.is_empty() { "Chart" } else { &c.title }) }],
                    ..Default::default()
                }];
                for (name, vals) in &c.series {
                    tb.paras.push(TextPara::new(&format!("{name}: {}", vals.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(", "))));
                }
                let gs = self.style("graphic", "<style:graphic-properties draw:fill=\"none\" draw:stroke=\"solid\" svg:stroke-color=\"#999999\"/>");
                let text = self.text(&tb, None);
                format!("<draw:frame draw:name=\"{name}\" draw:style-name=\"{gs}\"{fa}><draw:text-box>{text}</draw:text-box></draw:frame>")
            }
            Content::Group(kids) => {
                let inner: String = kids.iter().map(|k| self.element(k)).collect();
                format!("<draw:g>{inner}</draw:g>")
            }
        }
    }
}

fn opacity(c: Color) -> String {
    if c.a < 255 {
        format!(" draw:opacity=\"{}%\"", (c.a as f32 / 255.0 * 100.0) as i32)
    } else {
        String::new()
    }
}

fn image_size(d: &[u8]) -> Option<(u32, u32)> {
    if d.starts_with(b"\x89PNG") && d.len() > 24 {
        return Some((u32::from_be_bytes(d[16..20].try_into().ok()?), u32::from_be_bytes(d[20..24].try_into().ok()?)));
    }
    None
}

pub fn write(pres: &Presentation) -> Result<Vec<u8>> {
    let mut w = W { pres, auto: String::new(), styles: String::new(), n: 0, images: vec![], cache: HashMap::new() };
    let mut pages = String::new();
    for (i, s) in pres.slides.iter().enumerate() {
        let bg = pres.slide_background(s).clone();
        let fill = w.fill_attrs(&bg);
        let trans = match s.transition.kind {
            TransitionKind::None => String::new(),
            TransitionKind::Fade => " smil:type=\"fade\" smil:subtype=\"crossfade\"".into(),
            TransitionKind::Push => " smil:type=\"pushWipe\" smil:subtype=\"fromBottom\"".into(),
            TransitionKind::Wipe => " smil:type=\"barWipe\" smil:subtype=\"leftToRight\"".into(),
            TransitionKind::Cover => " smil:type=\"slideWipe\" smil:subtype=\"fromRight\"".into(),
            TransitionKind::Zoom => " smil:type=\"zoom\" smil:subtype=\"rotateIn\"".into(),
        };
        let dur = if s.transition.kind != TransitionKind::None {
            format!(
                " presentation:transition-speed=\"{}\"",
                if s.transition.duration <= 0.5 {
                    "fast"
                } else if s.transition.duration >= 1.0 {
                    "slow"
                } else {
                    "medium"
                }
            )
        } else {
            String::new()
        };
        let auto =
            s.transition.auto_advance.map(|a| format!(" presentation:transition-type=\"automatic\" presentation:duration=\"PT{a}S\"")).unwrap_or_default();
        let hidden = if s.hidden { " presentation:visibility=\"hidden\"" } else { "" };
        let ps = w.style("drawing-page", &format!("<style:drawing-page-properties{fill}{trans}{dur}{auto}{hidden} presentation:background-visible=\"true\" presentation:background-objects-visible=\"true\"/>"));
        let els: String = s.elements.iter().map(|e| w.element(e)).collect();
        let notes = if s.notes.is_empty() {
            String::new()
        } else {
            format!("<presentation:notes><draw:frame presentation:class=\"notes\" svg:x=\"2cm\" svg:y=\"14cm\" svg:width=\"17cm\" svg:height=\"10cm\"><draw:text-box>{}</draw:text-box></draw:frame></presentation:notes>", s.notes.lines().map(|l| format!("<text:p>{}</text:p>", escape(l))).collect::<String>())
        };
        pages
            .push_str(&format!("<draw:page draw:name=\"Slide {}\" draw:style-name=\"{ps}\" draw:master-page-name=\"Default\">{els}{notes}</draw:page>", i + 1));
    }
    let content = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-content {NS}><office:automatic-styles>{}<text:list-style style:name=\"LBul\">{}</text:list-style><text:list-style style:name=\"LNum\">{}</text:list-style></office:automatic-styles><office:body><office:presentation>{pages}</office:presentation></office:body></office:document-content>",
        w.auto,
        (1..=9).map(|l| format!("<text:list-level-style-bullet text:level=\"{l}\" text:bullet-char=\"•\"><style:list-level-properties text:space-before=\"{}cm\" text:min-label-width=\"0.6cm\"/></text:list-level-style-bullet>", (l - 1) as f32 * 0.9)).collect::<String>(),
        (1..=9).map(|l| format!("<text:list-level-style-number text:level=\"{l}\" style:num-format=\"1\" style:num-suffix=\".\"><style:list-level-properties text:space-before=\"{}cm\" text:min-label-width=\"0.6cm\"/></text:list-level-style-number>", (l - 1) as f32 * 0.9)).collect::<String>());
    let styles = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-styles {NS}><office:styles>{}<draw:marker draw:name=\"Arrow\" svg:viewBox=\"0 0 20 30\" svg:d=\"M10 0l-10 30h20z\"/></office:styles><office:automatic-styles><style:page-layout style:name=\"PM1\"><style:page-layout-properties fo:margin-top=\"0cm\" fo:margin-bottom=\"0cm\" fo:margin-left=\"0cm\" fo:margin-right=\"0cm\" fo:page-width=\"{}\" fo:page-height=\"{}\" style:print-orientation=\"landscape\"/></style:page-layout></office:automatic-styles><office:master-styles><style:master-page style:name=\"Default\" style:page-layout-name=\"PM1\"/></office:master-styles></office:document-styles>", w.styles, pt(pres.width), pt(pres.height));
    let meta = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-meta {NS}><office:meta><meta:generator>Affice</meta:generator><dc:title>{}</dc:title><meta:initial-creator>{}</meta:initial-creator></office:meta></office:document-meta>", escape(&pres.title), escape(&pres.author));
    let mut manifest = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?><manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\"><manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"application/vnd.oasis.opendocument.presentation\"/><manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"styles.xml\" manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"meta.xml\" manifest:media-type=\"text/xml\"/>");
    for (name, data) in &w.images {
        manifest.push_str(&format!("<manifest:file-entry manifest:full-path=\"{name}\" manifest:media-type=\"{}\"/>", affice_core::package::sniff_image(data)));
    }
    manifest.push_str("</manifest:manifest>");
    let mut pkg = PackageWriter::new();
    pkg.add_stored("mimetype", b"application/vnd.oasis.opendocument.presentation")?;
    pkg.add("META-INF/manifest.xml", manifest.as_bytes())?;
    pkg.add("content.xml", content.as_bytes())?;
    pkg.add("styles.xml", styles.as_bytes())?;
    pkg.add("meta.xml", meta.as_bytes())?;
    for (name, data) in &w.images {
        pkg.add_stored(name, data)?;
    }
    pkg.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let mut p = Presentation::default();
        p.title = "Odp".into();
        if let Some(t) = p.slides[0].elements[0].text_mut() {
            t.paras[0] = TextPara::new("Hello");
        }
        let mut s = p.new_slide(Layout::TitleAndContent);
        if let Some(t) = s.elements[1].text_mut() {
            t.paras = vec![
                TextPara { bullet: Some(Bullet::Char("•".into())), ..TextPara::new("One") },
                TextPara { level: 1, bullet: Some(Bullet::Char("•".into())), ..TextPara::new("Two") },
            ];
        }
        s.notes = "notes here".into();
        let id = p.id();
        s.elements.push(El {
            id,
            x: 100.0,
            y: 120.0,
            w: 200.0,
            h: 100.0,
            rot: 0.0,
            flip_h: false,
            flip_v: false,
            placeholder: None,
            name: String::new(),
            content: Content::Shape(Shape {
                geom: Geom::Ellipse,
                custom: vec![],
                fill: Fill::Solid(Paint::Rgb(Color::rgb(200, 10, 10))),
                stroke: None,
                text: TextBody::plain("x"),
                textbox: false,
            }),
        });
        p.slides.push(s);
        let back = read(&write(&p).unwrap()).unwrap();
        assert_eq!(back.title, "Odp");
        assert_eq!(back.slides.len(), 2);
        assert_eq!(back.slides[0].elements[0].text().unwrap().text(), "Hello");
        let s = &back.slides[1];
        assert_eq!(s.notes, "notes here");
        let body = s.elements[1].text().unwrap();
        assert_eq!(body.paras.len(), 2);
        assert_eq!(body.paras[1].level, 1);
        let e = &s.elements[2];
        assert!((e.x - 100.0).abs() < 0.5 && (e.w - 200.0).abs() < 0.5);
        assert!(matches!(&e.content, Content::Shape(sh) if sh.geom == Geom::Ellipse && sh.fill == Fill::Solid(Paint::Rgb(Color::rgb(200, 10, 10)))));
    }
}
