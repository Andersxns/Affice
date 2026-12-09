//! OpenDocument text (.odt, .ott, flat .fodt).

use crate::model::*;
use affice_core::package::{Package, PackageWriter};
use affice_core::units::parse_length_px;
use affice_core::xml::{self, escape, Element};
use affice_core::{Color, Error, Result};
use std::collections::HashMap;

#[derive(Clone, Default)]
struct PStyle {
    style: Option<ParaStyle>,
    align: Option<Align>,
    indent: Option<f32>,
    first_line: Option<f32>,
    before: Option<f32>,
    after: Option<f32>,
    line: Option<f32>,
    shading: Option<Color>,
    page_break: bool,
    text: CharFmt,
    has_text: bool,
    /// Text formatting set directly on an automatic style (applies to the runs).
    own_text: Option<CharFmt>,
}

struct Styles {
    para: HashMap<String, PStyle>,
    text: HashMap<String, CharFmt>,
    /// list style name → per-level bullet?
    lists: HashMap<String, Vec<bool>>,
    cell_fill: HashMap<String, Color>,
}

fn pt(v: Option<&str>) -> Option<f32> {
    v.and_then(parse_length_px).map(|px| (px * 0.75 * 10.0).round() / 10.0)
}

fn text_props(t: &Element, f: &mut CharFmt) {
    if let Some(w) = t.attr("fo:font-weight") {
        f.bold = w == "bold" || w.parse::<u32>().is_ok_and(|n| n >= 600);
    }
    if let Some(s) = t.attr("fo:font-style") {
        f.italic = s == "italic" || s == "oblique";
    }
    if let Some(u) = t.attr("style:text-underline-style") {
        f.underline = u != "none";
    }
    if let Some(u) = t.attr("style:text-line-through-style") {
        f.strike = u != "none";
    }
    if let Some(c) = t.attr("fo:color").and_then(Color::parse) {
        f.color = Some(c).filter(|c| *c != Color::BLACK);
    }
    if let Some(c) = t.attr("fo:background-color").filter(|v| *v != "transparent").and_then(Color::parse) {
        f.highlight = Some(c);
    }
    if let Some(s) = t.attr("fo:font-size").filter(|v| !v.ends_with('%')) {
        f.size = pt(Some(s));
    }
    if let Some(font) = t.attr("style:font-name").or(t.attr("fo:font-family")) {
        f.font = Some(super::html::map_font(font.trim_matches('\'')));
    }
    if let Some(p) = t.attr("style:text-position") {
        f.script = if p.starts_with("super") || p.starts_with(|c: char| c.is_ascii_digit() && c != '0') {
            1
        } else if p.starts_with("sub") || p.starts_with('-') {
            -1
        } else {
            0
        };
    }
}

fn read_styles(roots: &[&Element]) -> Styles {
    let mut st = Styles { para: HashMap::new(), text: HashMap::new(), lists: HashMap::new(), cell_fill: HashMap::new() };
    // two passes so parents resolve regardless of order
    for _ in 0..2 {
        for root in roots {
            for container in root.elements().filter(|e| matches!(e.local(), "styles" | "automatic-styles")) {
                for e in container.elements() {
                    match e.local() {
                        "style" => {
                            let Some(name) = e.attr("style:name") else { continue };
                            match e.attr("style:family") {
                                Some("paragraph") => {
                                    let mut ps = e.attr("style:parent-style-name").and_then(|p| st.para.get(p).cloned()).unwrap_or_default();
                                    let display = e.attr("style:display-name").unwrap_or(name);
                                    if let Some(s) = ParaStyle::from_name(display).or_else(|| ParaStyle::from_name(name)) {
                                        if container.local() == "styles" {
                                            ps.style = Some(s);
                                        }
                                    }
                                    if e.attr("style:default-outline-level").is_some() && ps.style.is_none() {
                                        ps.style = e.attr("style:default-outline-level").and_then(|l| l.parse::<u8>().ok()).map(ParaStyle::heading);
                                    }
                                    if let Some(p) = e.child("paragraph-properties") {
                                        ps.align = match p.attr("fo:text-align") {
                                            Some("center") => Some(Align::Center),
                                            Some("end") | Some("right") => Some(Align::Right),
                                            Some("justify") => Some(Align::Justify),
                                            Some("start") | Some("left") => Some(Align::Left),
                                            _ => ps.align,
                                        };
                                        ps.indent = pt(p.attr("fo:margin-left")).or(ps.indent);
                                        ps.first_line = pt(p.attr("fo:text-indent")).or(ps.first_line);
                                        ps.before = pt(p.attr("fo:margin-top")).or(ps.before);
                                        ps.after = pt(p.attr("fo:margin-bottom")).or(ps.after);
                                        if let Some(l) = p.attr("fo:line-height").and_then(|v| v.strip_suffix('%')).and_then(|v| v.parse::<f32>().ok()) {
                                            ps.line = Some(l / 100.0);
                                        }
                                        if let Some(c) = p.attr("fo:background-color").filter(|v| *v != "transparent").and_then(Color::parse) {
                                            ps.shading = Some(c);
                                        }
                                        if p.attr("fo:break-before") == Some("page") {
                                            ps.page_break = true;
                                        }
                                    }
                                    ps.own_text = None;
                                    if let Some(t) = e.child("text-properties") {
                                        text_props(t, &mut ps.text);
                                        ps.has_text = true;
                                        if container.local() == "automatic-styles" {
                                            let mut own = CharFmt::default();
                                            text_props(t, &mut own);
                                            ps.own_text = Some(own);
                                        }
                                    }
                                    st.para.insert(name.into(), ps);
                                }
                                Some("text") => {
                                    let mut f = e.attr("style:parent-style-name").and_then(|p| st.text.get(p).cloned()).unwrap_or_default();
                                    if let Some(t) = e.child("text-properties") {
                                        text_props(t, &mut f);
                                    }
                                    st.text.insert(name.into(), f);
                                }
                                Some("table-cell") => {
                                    if let Some(c) = e
                                        .child("table-cell-properties")
                                        .and_then(|p| p.attr("fo:background-color"))
                                        .filter(|v| *v != "transparent")
                                        .and_then(Color::parse)
                                    {
                                        st.cell_fill.insert(name.into(), c);
                                    }
                                }
                                _ => {}
                            }
                        }
                        "list-style" => {
                            let Some(name) = e.attr("style:name") else { continue };
                            let mut lv = vec![true; 10];
                            for l in e.elements() {
                                let level = l.attr("text:level").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).clamp(1, 10) - 1;
                                lv[level] = l.local() != "list-level-style-number";
                            }
                            st.lists.insert(name.into(), lv);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    st
}

struct Reader<'a> {
    st: Styles,
    pkg: Option<&'a Package>,
    max_w: f32,
}

impl Reader<'_> {
    fn inline(&self, el: &Element, fmt: &CharFmt, p: &mut Paragraph, out: &mut Vec<Block>, tmpl: &Paragraph) {
        for n in &el.children {
            match n {
                xml::Node::Text(t) => {
                    // ODF collapses whitespace like XML text in HTML
                    let mut s = String::new();
                    let mut ws = false;
                    for c in t.chars() {
                        if c == ' ' || c == '\n' || c == '\t' || c == '\r' {
                            if !ws {
                                s.push(' ');
                            }
                            ws = true;
                        } else {
                            s.push(c);
                            ws = false;
                        }
                    }
                    let n = p.len();
                    p.insert(n, &s, fmt);
                }
                xml::Node::Element(e) => match e.local() {
                    "span" => {
                        let mut f = fmt.clone();
                        if let Some(s) = e.attr("text:style-name").and_then(|s| self.st.text.get(s)) {
                            merge_fmt(&mut f, s);
                        }
                        self.inline(e, &f, p, out, tmpl);
                    }
                    "a" => {
                        let mut f = fmt.clone();
                        f.link = e.attr("xlink:href").map(String::from);
                        self.inline(e, &f, p, out, tmpl);
                    }
                    "s" => {
                        let c = e.attr("text:c").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1);
                        let n = p.len();
                        p.insert(n, &" ".repeat(c), fmt);
                    }
                    "tab" => {
                        let n = p.len();
                        p.insert(n, "\t", fmt);
                    }
                    "line-break" => {
                        let next = Paragraph { page_break_before: false, ..tmpl.clone_format() };
                        out.push(Block::Para(std::mem::replace(p, next)));
                    }
                    "page-number" => {
                        let n = p.len();
                        p.insert(n, "{PAGE}", fmt);
                    }
                    "page-count" => {
                        let n = p.len();
                        p.insert(n, "{PAGES}", fmt);
                    }
                    "frame" => {
                        if let Some(img) = self.image(e) {
                            if !p.is_empty() {
                                let next = Paragraph { page_break_before: false, ..tmpl.clone_format() };
                                out.push(Block::Para(std::mem::replace(p, next)));
                            }
                            out.push(Block::Image(Image { align: tmpl.align.unwrap_or(Align::Left), ..img }));
                        }
                    }
                    "note" => {
                        // footnote: keep the citation mark, drop the body
                        if let Some(c) = e.child("note-citation") {
                            let n = p.len();
                            p.insert(n, &c.text(), &CharFmt { script: 1, ..fmt.clone() });
                        }
                    }
                    "annotation" | "bookmark" | "bookmark-start" | "bookmark-end" | "soft-page-break" | "reference-mark" => {}
                    _ => self.inline(e, fmt, p, out, tmpl),
                },
            }
        }
    }
    fn image(&self, frame: &Element) -> Option<Image> {
        let im = frame.child("image")?;
        let data = if let Some(href) = im.attr("xlink:href") {
            self.pkg?.get(href.trim_start_matches("./"))?.to_vec()
        } else {
            use base64::Engine;
            let b = im.child("binary-data")?.text();
            base64::engine::general_purpose::STANDARD.decode(b.split_whitespace().collect::<String>()).ok()?
        };
        let mut img = Image::from_bytes(data, self.max_w);
        if let (Some(w), Some(h)) = (pt(frame.attr("svg:width")), pt(frame.attr("svg:height"))) {
            img.width = w;
            img.height = h;
        }
        img.alt = frame.child("desc").or(frame.child("title")).map(|d| d.text()).unwrap_or_default();
        Some(img)
    }
    fn para(&self, e: &Element, list: Option<ListInfo>, out: &mut Vec<Block>) {
        let mut p = Paragraph::default();
        let mut fmt = CharFmt::default();
        if e.local() == "h" {
            p.style = ParaStyle::heading(e.attr("text:outline-level").and_then(|l| l.parse().ok()).unwrap_or(1));
        }
        if let Some(ps) = e.attr("text:style-name").and_then(|s| self.st.para.get(s)) {
            if let Some(s) = ps.style {
                if e.local() != "h" || s.heading_level().is_some() || s == ParaStyle::Title {
                    p.style = s;
                }
            }
            p.align = ps.align;
            p.indent = ps.indent.unwrap_or(0.0);
            p.first_line = ps.first_line.unwrap_or(0.0);
            p.shading = ps.shading;
            p.page_break_before = ps.page_break;
            if let Some(own) = &ps.own_text {
                fmt = own.clone();
            }
        }
        if list.is_some() {
            p.list = list;
            p.indent = 0.0;
            p.first_line = 0.0;
        }
        let tmpl = p.clone();
        self.inline(e, &fmt, &mut p, out, &tmpl);
        if let Some(first) = p.runs.first_mut() {
            first.text = first.text.trim_start().to_string();
        }
        p.normalize();
        let held_image = matches!(out.last(), Some(Block::Image(_))) && p.is_empty();
        if !held_image {
            out.push(Block::Para(p));
        }
    }
    fn list(&self, e: &Element, level: u8, style: Option<&str>, out: &mut Vec<Block>) {
        let style = e.attr("text:style-name").or(style);
        let bullet = style.and_then(|s| self.st.lists.get(s)).map(|l| l[(level as usize).min(9)]).unwrap_or(true);
        let kind = if bullet { ListKind::Bullet } else { ListKind::Number };
        for item in e.elements().filter(|c| c.local() == "list-item" || c.local() == "list-header") {
            for c in item.elements() {
                match c.local() {
                    "p" | "h" => self.para(c, Some(ListInfo { kind, level: level.min(8) }), out),
                    "list" => self.list(c, level + 1, style, out),
                    _ => {}
                }
            }
        }
    }
    fn table(&self, e: &Element) -> Table {
        let mut t = Table::new(0, 0);
        let mut rows: Vec<&Element> = Vec::new();
        for c in e.elements() {
            match c.local() {
                "table-row" => rows.push(c),
                "table-header-rows" | "table-rows" => {
                    if c.local() == "table-header-rows" {
                        t.header = true;
                    }
                    rows.extend(c.children_named("table-row"))
                }
                _ => {}
            }
        }
        for r in rows {
            let mut row = Vec::new();
            for c in r.elements() {
                match c.local() {
                    "table-cell" => {
                        let mut blocks = Vec::new();
                        self.body(c, &mut blocks);
                        let paras: Vec<Paragraph> = blocks.into_iter().filter_map(|b| if let Block::Para(p) = b { Some(p) } else { None }).collect();
                        let cs = c.attr("table:number-columns-spanned").and_then(|v| v.parse().ok()).unwrap_or(1u32).max(1);
                        let rs = c.attr("table:number-rows-spanned").and_then(|v| v.parse().ok()).unwrap_or(1u32).max(1);
                        let fill = c.attr("table:style-name").and_then(|s| self.st.cell_fill.get(s)).copied();
                        row.push(TableCell {
                            paras: if paras.is_empty() { vec![Paragraph::default()] } else { paras },
                            fill,
                            colspan: cs,
                            rowspan: rs,
                            merged: false,
                        });
                    }
                    "covered-table-cell" => row.push(TableCell { merged: true, ..Default::default() }),
                    _ => {}
                }
            }
            t.rows.push(row);
        }
        t.normalize();
        t
    }
    fn body(&self, el: &Element, out: &mut Vec<Block>) {
        for c in el.elements() {
            match c.local() {
                "p" | "h" => self.para(c, None, out),
                "list" => self.list(c, 0, None, out),
                "table" => out.push(Block::Table(self.table(c))),
                "section" | "index-body" | "table-of-content" | "illustration-index" | "alphabetical-index" | "deletion" => {
                    if c.local() != "deletion" {
                        self.body(c, out)
                    }
                }
                _ => {}
            }
        }
    }
}

fn merge_fmt(f: &mut CharFmt, s: &CharFmt) {
    let d = CharFmt::default();
    if s.bold != d.bold {
        f.bold = s.bold;
    }
    if s.italic {
        f.italic = true;
    }
    if s.underline {
        f.underline = true;
    }
    if s.strike {
        f.strike = true;
    }
    if s.script != 0 {
        f.script = s.script;
    }
    if s.color.is_some() {
        f.color = s.color;
    }
    if s.highlight.is_some() {
        f.highlight = s.highlight;
    }
    if s.size.is_some() {
        f.size = s.size;
    }
    if s.font.is_some() {
        f.font = s.font.clone();
    }
}

fn hf_from(el: &Element) -> HeaderFooter {
    let r = Reader { st: Styles { para: HashMap::new(), text: HashMap::new(), lists: HashMap::new(), cell_fill: HashMap::new() }, pkg: None, max_w: 400.0 };
    let mut blocks = Vec::new();
    r.body(el, &mut blocks);
    let text: Vec<String> = blocks.iter().filter_map(|b| b.para()).map(|p| p.text()).filter(|t| !t.trim().is_empty()).collect();
    let joined = text.join(" ");
    let parts: Vec<&str> = joined.split('\t').collect();
    match parts.len() {
        1 => HeaderFooter { center: joined.trim().into(), ..Default::default() },
        2 => HeaderFooter { left: parts[0].trim().into(), right: parts[1].trim().into(), ..Default::default() },
        _ => HeaderFooter { left: parts[0].trim().into(), center: parts[1].trim().into(), right: parts[2..].join(" ").trim().into() },
    }
}

pub fn read(bytes: &[u8]) -> Result<Document> {
    let flat;
    let pkg;
    let (content, styles, pkg_ref): (Element, Option<Element>, Option<&Package>) = if bytes.starts_with(b"<?xml") || bytes.starts_with(b"<office") {
        flat = xml::parse(&String::from_utf8_lossy(bytes))?;
        (flat.clone(), None, None)
    } else {
        pkg = Package::open(bytes)?;
        (pkg.xml("content.xml")?, pkg.xml("styles.xml").ok(), Some(&pkg))
    };
    let mut roots: Vec<&Element> = Vec::new();
    if let Some(s) = &styles {
        roots.push(s);
    }
    roots.push(&content);
    let st = read_styles(&roots);
    let mut doc = Document { blocks: vec![], ..Default::default() };
    // page layout and header/footer from the master page
    let style_root = styles.as_ref().unwrap_or(&content);
    if let Some(layout) = style_root.find("page-layout-properties") {
        if let (Some(w), Some(h)) = (layout.attr("fo:page-width").and_then(parse_length_px), layout.attr("fo:page-height").and_then(parse_length_px)) {
            let (w, h) = (w / 96.0, h / 96.0);
            let landscape = layout.attr("style:print-orientation") == Some("landscape") || w > h;
            let (pw, ph) = if landscape { (h, w) } else { (w, h) };
            let id = PAPER_SIZES.iter().find(|p| (p.width - pw).abs() < 0.05 && (p.height - ph).abs() < 0.05).map(|p| p.id).unwrap_or("custom");
            let m = |k: &str| layout.attr(k).and_then(parse_length_px).map(|v| v / 96.0).unwrap_or(1.0);
            doc.settings.page = PageSetup {
                size: id.into(),
                width: pw,
                height: ph,
                landscape,
                margins: Margins { top: m("fo:margin-top"), right: m("fo:margin-right"), bottom: m("fo:margin-bottom"), left: m("fo:margin-left") },
            };
        }
    }
    if let Some(mp) = style_root.find("master-page") {
        if let Some(h) = mp.child("header") {
            doc.settings.header = hf_from(h);
        }
        if let Some(f) = mp.child("footer") {
            doc.settings.footer = hf_from(f);
        }
    }
    let reader = Reader { st, pkg: pkg_ref, max_w: doc.settings.page.content_width_pt() };
    let text = content.find("text").ok_or_else(|| Error::Format("not a text document".into()))?;
    reader.body(text, &mut doc.blocks);
    let meta_el = match pkg_ref {
        Some(p) => p.xml("meta.xml").ok(),
        None => Some(content.clone()),
    };
    if let Some(m) = meta_el.as_ref().and_then(|m| m.find("meta")) {
        doc.settings.title = m.child("title").map(|t| t.text()).unwrap_or_default();
        doc.settings.author = m.child("initial-creator").or(m.child("creator")).map(|t| t.text()).unwrap_or_default();
        doc.settings.subject = m.child("subject").map(|t| t.text()).unwrap_or_default();
    }
    let mut ann = Vec::new();
    text.find_all("annotation", &mut ann);
    for a in ann {
        doc.comments.push(Comment {
            author: a.child("creator").map(|c| c.text()).unwrap_or_default(),
            date: a.child("date").map(|c| c.text()).unwrap_or_default(),
            text: a.children_named("p").map(|p| p.text()).collect::<Vec<_>>().join("\n"),
            quote: String::new(),
            resolved: false,
        });
    }
    doc.ensure_editable();
    Ok(doc)
}

// ------------------------------------------------------------------ writing

const NS: &str = "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\" xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\" office:version=\"1.3\"";

fn style_name(s: ParaStyle) -> &'static str {
    match s {
        ParaStyle::Normal => "Standard",
        ParaStyle::Title => "Title",
        ParaStyle::Subtitle => "Subtitle",
        ParaStyle::H1 => "Heading_20_1",
        ParaStyle::H2 => "Heading_20_2",
        ParaStyle::H3 => "Heading_20_3",
        ParaStyle::H4 => "Heading_20_4",
        ParaStyle::H5 => "Heading_20_5",
        ParaStyle::H6 => "Heading_20_6",
        ParaStyle::Quote => "Quotations",
        ParaStyle::Code => "Preformatted_20_Text",
    }
}

fn text_props_xml(f: &CharFmt) -> String {
    let mut s = String::new();
    if f.bold {
        s.push_str(" fo:font-weight=\"bold\"");
    }
    if f.italic {
        s.push_str(" fo:font-style=\"italic\"");
    }
    if f.underline || f.link.is_some() {
        s.push_str(" style:text-underline-style=\"solid\" style:text-underline-width=\"auto\" style:text-underline-color=\"font-color\"");
    }
    if f.strike {
        s.push_str(" style:text-line-through-style=\"solid\"");
    }
    if f.script != 0 {
        s.push_str(if f.script > 0 { " style:text-position=\"super 58%\"" } else { " style:text-position=\"sub 58%\"" });
    }
    if let Some(c) = f.color {
        s.push_str(&format!(" fo:color=\"{}\"", c.css()));
    }
    if let Some(c) = f.highlight {
        s.push_str(&format!(" fo:background-color=\"{}\"", c.css()));
    }
    if let Some(sz) = f.size {
        s.push_str(&format!(" fo:font-size=\"{sz}pt\""));
    }
    if let Some(font) = &f.font {
        s.push_str(&format!(" style:font-name=\"{0}\" fo:font-family=\"{0}\"", escape(font)));
    }
    s
}

struct W {
    auto: String,
    text_styles: HashMap<String, String>,
    para_styles: HashMap<String, String>,
    images: Vec<(String, Vec<u8>)>,
    fonts: std::collections::BTreeSet<String>,
}

impl W {
    fn text_style(&mut self, f: &CharFmt) -> Option<String> {
        let props = text_props_xml(&CharFmt { link: None, ..f.clone() });
        if props.is_empty() {
            return None;
        }
        if let Some(font) = &f.font {
            self.fonts.insert(font.clone());
        }
        let n = self.text_styles.len();
        Some(
            self.text_styles
                .entry(props.clone())
                .or_insert_with(|| {
                    let name = format!("T{}", n + 1);
                    self.auto.push_str(&format!("<style:style style:name=\"{name}\" style:family=\"text\"><style:text-properties{props}/></style:style>"));
                    name
                })
                .clone(),
        )
    }
    fn para_style(&mut self, p: &Paragraph) -> String {
        let mut props = String::new();
        match p.align {
            Some(Align::Center) => props.push_str(" fo:text-align=\"center\""),
            Some(Align::Right) => props.push_str(" fo:text-align=\"end\""),
            Some(Align::Justify) => props.push_str(" fo:text-align=\"justify\""),
            Some(Align::Left) => props.push_str(" fo:text-align=\"start\""),
            None => {}
        }
        if p.indent != 0.0 {
            props.push_str(&format!(" fo:margin-left=\"{}pt\"", p.indent));
        }
        if p.first_line != 0.0 {
            props.push_str(&format!(" fo:text-indent=\"{}pt\"", p.first_line));
        }
        if let Some(v) = p.space_before {
            props.push_str(&format!(" fo:margin-top=\"{v}pt\""));
        }
        if let Some(v) = p.space_after {
            props.push_str(&format!(" fo:margin-bottom=\"{v}pt\""));
        }
        if let Some(v) = p.line_height {
            props.push_str(&format!(" fo:line-height=\"{}%\"", (v * 100.0).round()));
        }
        if let Some(c) = p.shading {
            props.push_str(&format!(" fo:background-color=\"{}\"", c.css()));
        }
        if p.page_break_before {
            props.push_str(" fo:break-before=\"page\"");
        }
        let parent = style_name(p.style);
        if props.is_empty() {
            return parent.to_string();
        }
        let key = format!("{parent}|{props}");
        let n = self.para_styles.len();
        self.para_styles
            .entry(key)
            .or_insert_with(|| {
                let name = format!("P{}", n + 1);
                self.auto.push_str(&format!("<style:style style:name=\"{name}\" style:family=\"paragraph\" style:parent-style-name=\"{parent}\"><style:paragraph-properties{props}/></style:style>"));
                name
            })
            .clone()
    }
    fn runs(&mut self, runs: &[Run]) -> String {
        let mut out = String::new();
        for r in runs {
            let mut body = String::new();
            let mut spaces = 0;
            let flush = |body: &mut String, spaces: &mut usize| {
                if *spaces == 1 {
                    body.push(' ');
                } else if *spaces > 1 {
                    body.push(' ');
                    body.push_str(&format!("<text:s text:c=\"{}\"/>", *spaces - 1));
                }
                *spaces = 0;
            };
            let mut rest = r.text.as_str();
            while !rest.is_empty() {
                if rest.starts_with("{PAGE}") {
                    flush(&mut body, &mut spaces);
                    body.push_str("<text:page-number text:select-page=\"current\">1</text:page-number>");
                    rest = &rest[6..];
                    continue;
                }
                if rest.starts_with("{PAGES}") {
                    flush(&mut body, &mut spaces);
                    body.push_str("<text:page-count>1</text:page-count>");
                    rest = &rest[7..];
                    continue;
                }
                let c = rest.chars().next().unwrap();
                rest = &rest[c.len_utf8()..];
                match c {
                    ' ' => spaces += 1,
                    '\t' => {
                        flush(&mut body, &mut spaces);
                        body.push_str("<text:tab/>")
                    }
                    '\n' => {
                        flush(&mut body, &mut spaces);
                        body.push_str("<text:line-break/>")
                    }
                    c => {
                        flush(&mut body, &mut spaces);
                        body.push_str(&escape(&c.to_string()))
                    }
                }
            }
            flush(&mut body, &mut spaces);
            if let Some(ts) = self.text_style(&r.fmt) {
                body = format!("<text:span text:style-name=\"{ts}\">{body}</text:span>");
            }
            if let Some(l) = &r.fmt.link {
                body = format!("<text:a xlink:type=\"simple\" xlink:href=\"{}\">{body}</text:a>", escape(l));
            }
            out.push_str(&body);
        }
        out
    }
    fn para(&mut self, p: &Paragraph) -> String {
        let style = self.para_style(p);
        let mut runs = self.runs(&p.runs);
        if let Some(c) = p.checked {
            runs.insert_str(0, if c { "☒ " } else { "☐ " });
        }
        match p.style.heading_level() {
            Some(l) => format!("<text:h text:style-name=\"{style}\" text:outline-level=\"{l}\">{runs}</text:h>"),
            None => format!("<text:p text:style-name=\"{style}\">{runs}</text:p>"),
        }
    }
}

fn named_styles(set: StyleSet) -> String {
    let mut s = String::new();
    s.push_str("<style:default-style style:family=\"paragraph\"><style:paragraph-properties style:tab-stop-distance=\"36pt\"/><style:text-properties style:font-name=\"");
    let n = set.def(ParaStyle::Normal);
    s.push_str(&format!(
        "{0}\" fo:font-family=\"{0}\" fo:font-size=\"{1}pt\" fo:language=\"en\" fo:country=\"US\"/></style:default-style>",
        escape(&n.font),
        n.size
    ));
    for ps in ParaStyle::ALL {
        let d = set.def(ps);
        let name = style_name(ps);
        let display = ps.label();
        let mut pp = format!(" fo:margin-top=\"{}pt\" fo:margin-bottom=\"{}pt\" fo:line-height=\"{}%\"", d.before, d.after, (d.line * 100.0).round());
        if d.align == Align::Center {
            pp.push_str(" fo:text-align=\"center\"");
        }
        if ps == ParaStyle::Quote {
            pp.push_str(" fo:margin-left=\"36pt\" fo:margin-right=\"36pt\"");
        }
        let mut tp = format!(" style:font-name=\"{0}\" fo:font-family=\"{0}\" fo:font-size=\"{1}pt\" fo:color=\"{2}\"", escape(&d.font), d.size, d.color.css());
        if d.bold {
            tp.push_str(" fo:font-weight=\"bold\"");
        }
        if d.italic {
            tp.push_str(" fo:font-style=\"italic\"");
        }
        let outline = ps.heading_level().map(|l| format!(" style:default-outline-level=\"{l}\"")).unwrap_or_default();
        let parent = if ps == ParaStyle::Normal { String::new() } else { " style:parent-style-name=\"Standard\" style:next-style-name=\"Standard\"".into() };
        s.push_str(&format!("<style:style style:name=\"{name}\" style:display-name=\"{display}\" style:family=\"paragraph\"{parent}{outline}><style:paragraph-properties{pp}/><style:text-properties{tp}/></style:style>"));
    }
    s.push_str("<text:list-style style:name=\"LBullet\">");
    for l in 1..=10 {
        s.push_str(&format!("<text:list-level-style-bullet text:level=\"{l}\" text:bullet-char=\"{}\"><style:list-level-properties text:list-level-position-and-space-mode=\"label-alignment\"><style:list-level-label-alignment text:label-followed-by=\"listtab\" fo:text-indent=\"-18pt\" fo:margin-left=\"{}pt\"/></style:list-level-properties></text:list-level-style-bullet>", ["•", "◦", "▪"][(l - 1) % 3], 36 * l));
    }
    s.push_str("</text:list-style><text:list-style style:name=\"LNumber\">");
    for l in 1..=10 {
        s.push_str(&format!("<text:list-level-style-number text:level=\"{l}\" style:num-suffix=\".\" style:num-format=\"{}\"><style:list-level-properties text:list-level-position-and-space-mode=\"label-alignment\"><style:list-level-label-alignment text:label-followed-by=\"listtab\" fo:text-indent=\"-18pt\" fo:margin-left=\"{}pt\"/></style:list-level-properties></text:list-level-style-number>", ["1", "a", "i"][(l - 1) % 3], 36 * l));
    }
    s.push_str("</text:list-style>");
    s
}

fn hf_odt(hf: &HeaderFooter, w: &mut W) -> String {
    let text = if hf.left.is_empty() && hf.right.is_empty() { hf.center.clone() } else { format!("{}\t{}\t{}", hf.left, hf.center, hf.right) };
    let p = Paragraph {
        runs: vec![Run { text, fmt: CharFmt { size: Some(9.0), ..Default::default() } }],
        align: if hf.left.is_empty() && hf.right.is_empty() { Some(Align::Center) } else { None },
        ..Default::default()
    };
    format!("<text:p text:style-name=\"Header\">{}</text:p>", w.runs(&p.runs))
}

pub fn write(doc: &Document) -> Result<Vec<u8>> {
    let mut w = W { auto: String::new(), text_styles: HashMap::new(), para_styles: HashMap::new(), images: vec![], fonts: Default::default() };
    let mut body = String::new();
    let mut list_open: Vec<ListKind> = Vec::new();
    let close_to = |body: &mut String, open: &mut Vec<ListKind>, depth: usize| {
        while open.len() > depth {
            open.pop();
            body.push_str("</text:list-item></text:list>");
        }
    };
    for b in &doc.blocks {
        let list = b.para().and_then(|p| p.list);
        match list {
            Some(l) => {
                let depth = l.level as usize + 1;
                if open_kind_mismatch(&list_open, depth, l.kind) {
                    close_to(&mut body, &mut list_open, depth - 1);
                }
                if list_open.len() > depth {
                    close_to(&mut body, &mut list_open, depth);
                }
                if list_open.len() == depth {
                    body.push_str("</text:list-item><text:list-item>");
                }
                while list_open.len() < depth {
                    let style = if l.kind == ListKind::Number { "LNumber" } else { "LBullet" };
                    if list_open.is_empty() {
                        body.push_str(&format!("<text:list text:style-name=\"{style}\"><text:list-item>"));
                    } else {
                        body.push_str("<text:list><text:list-item>");
                    }
                    list_open.push(l.kind);
                }
                let x = w.para(b.para().unwrap());
                body.push_str(&x);
                continue;
            }
            None => close_to(&mut body, &mut list_open, 0),
        }
        match b {
            Block::Para(p) => {
                let x = w.para(p);
                body.push_str(&x);
            }
            Block::Table(t) => {
                let n = w.para_styles.len() + w.text_styles.len() + w.images.len();
                let tname = format!("Table{n}");
                let cols = t.cols().max(1);
                let cw = doc.settings.page.content_width_pt();
                let widths: Vec<f32> = if t.col_widths.len() == cols { t.col_widths.clone() } else { vec![cw / cols as f32; cols] };
                w.auto.push_str(&format!("<style:style style:name=\"{tname}\" style:family=\"table\"><style:table-properties style:width=\"{}pt\" table:align=\"margins\"/></style:style>", widths.iter().sum::<f32>()));
                body.push_str(&format!("<table:table table:name=\"{tname}\" table:style-name=\"{tname}\">"));
                for (i, wd) in widths.iter().enumerate() {
                    w.auto.push_str(&format!("<style:style style:name=\"{tname}.C{i}\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"{wd}pt\"/></style:style>"));
                    body.push_str(&format!("<table:table-column table:style-name=\"{tname}.C{i}\"/>"));
                }
                for (ri, r) in t.rows.iter().enumerate() {
                    if t.header && ri == 0 {
                        body.push_str("<table:table-header-rows>");
                    }
                    body.push_str("<table:table-row>");
                    for (ci, c) in r.iter().enumerate() {
                        if c.merged {
                            body.push_str("<table:covered-table-cell/>");
                            continue;
                        }
                        let cs = format!("{tname}.R{ri}C{ci}");
                        let border = if t.borders { " fo:border=\"0.5pt solid #999999\"" } else { "" };
                        let fill = c.fill.map(|f| format!(" fo:background-color=\"{}\"", f.css())).unwrap_or_default();
                        w.auto.push_str(&format!("<style:style style:name=\"{cs}\" style:family=\"table-cell\"><style:table-cell-properties fo:padding=\"3pt\"{border}{fill}/></style:style>"));
                        let mut attrs = format!(" table:style-name=\"{cs}\" office:value-type=\"string\"");
                        if c.colspan > 1 {
                            attrs.push_str(&format!(" table:number-columns-spanned=\"{}\"", c.colspan));
                        }
                        if c.rowspan > 1 {
                            attrs.push_str(&format!(" table:number-rows-spanned=\"{}\"", c.rowspan));
                        }
                        body.push_str(&format!("<table:table-cell{attrs}>"));
                        for p in &c.paras {
                            let mut p = p.clone();
                            if t.header && ri == 0 {
                                for r in &mut p.runs {
                                    r.fmt.bold = true;
                                }
                            }
                            p.list = None;
                            let x = w.para(&p);
                            body.push_str(&x);
                        }
                        body.push_str("</table:table-cell>");
                    }
                    body.push_str("</table:table-row>");
                    if t.header && ri == 0 {
                        body.push_str("</table:table-header-rows>");
                    }
                }
                body.push_str("</table:table>");
            }
            Block::Image(img) => {
                let ext = affice_core::package::image_ext(img.mime());
                let name = format!("Pictures/image{}.{ext}", w.images.len() + 1);
                w.images.push((name.clone(), img.data.clone()));
                let align = match img.align {
                    Align::Center => Some(Align::Center),
                    Align::Right => Some(Align::Right),
                    _ => None,
                };
                let ps = w.para_style(&Paragraph { align, ..Default::default() });
                body.push_str(&format!(
                    "<text:p text:style-name=\"{ps}\"><draw:frame draw:name=\"Image{}\" text:anchor-type=\"as-char\" svg:width=\"{}pt\" svg:height=\"{}pt\"><draw:image xlink:href=\"{name}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/><svg:desc>{}</svg:desc></draw:frame></text:p>",
                    w.images.len(),
                    img.width,
                    img.height,
                    escape(&img.alt)
                ));
            }
            Block::PageBreak => {
                let ps = w.para_style(&Paragraph { page_break_before: true, ..Default::default() });
                body.push_str(&format!("<text:p text:style-name=\"{ps}\"/>"));
            }
            Block::Rule => {
                w.auto.push_str("");
                body.push_str("<text:p text:style-name=\"Horizontal_20_Line\"/>");
            }
        }
    }
    close_to(&mut body, &mut list_open, 0);
    let st = &doc.settings;
    let header = if st.header.is_empty() { String::new() } else { format!("<style:header>{}</style:header>", hf_odt(&st.header, &mut w)) };
    let footer = if st.footer.is_empty() { String::new() } else { format!("<style:footer>{}</style:footer>", hf_odt(&st.footer, &mut w)) };
    let fonts: String = w
        .fonts
        .iter()
        .chain(std::iter::once(&st.style_set.def(ParaStyle::Normal).font))
        .map(|f| format!("<style:font-face style:name=\"{0}\" svg:font-family=\"'{0}'\"/>", escape(f)))
        .collect();
    let content = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-content {NS}><office:font-face-decls>{fonts}</office:font-face-decls><office:automatic-styles>{}</office:automatic-styles><office:body><office:text>{body}</office:text></office:body></office:document-content>",
        w.auto
    );
    let (pw, ph) = st.page.dims_pt();
    let m = st.page.margins;
    let bg = st.page_color.map(|c| format!(" fo:background-color=\"{}\"", c.css())).unwrap_or_default();
    let styles = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-styles {NS}><office:font-face-decls>{fonts}</office:font-face-decls><office:styles>{}<style:style style:name=\"Header\" style:family=\"paragraph\" style:parent-style-name=\"Standard\"><style:paragraph-properties><style:tab-stops><style:tab-stop style:position=\"{}pt\" style:type=\"center\"/><style:tab-stop style:position=\"{}pt\" style:type=\"right\"/></style:tab-stops></style:paragraph-properties><style:text-properties fo:color=\"#595959\"/></style:style><style:style style:name=\"Horizontal_20_Line\" style:display-name=\"Horizontal Line\" style:family=\"paragraph\"><style:paragraph-properties fo:margin-bottom=\"6pt\" fo:border-bottom=\"0.75pt solid #a6a6a6\" fo:padding=\"0pt\"/></style:style></office:styles><office:automatic-styles><style:page-layout style:name=\"PL1\"><style:page-layout-properties fo:page-width=\"{}pt\" fo:page-height=\"{}pt\" style:print-orientation=\"{}\" fo:margin-top=\"{}in\" fo:margin-right=\"{}in\" fo:margin-bottom=\"{}in\" fo:margin-left=\"{}in\"{bg}/></style:page-layout></office:automatic-styles><office:master-styles><style:master-page style:name=\"Standard\" style:page-layout-name=\"PL1\">{header}{footer}</style:master-page></office:master-styles></office:document-styles>",
        named_styles(st.style_set),
        st.page.content_width_pt() / 2.0,
        st.page.content_width_pt(),
        pw,
        ph,
        if st.page.landscape { "landscape" } else { "portrait" },
        m.top,
        m.right,
        m.bottom,
        m.left
    );
    let meta = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-meta {NS}><office:meta><meta:generator>Affice</meta:generator><dc:title>{}</dc:title><meta:initial-creator>{}</meta:initial-creator><dc:subject>{}</dc:subject></office:meta></office:document-meta>",
        escape(&st.title),
        escape(&st.author),
        escape(&st.subject)
    );
    let mut manifest = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?><manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\"><manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"application/vnd.oasis.opendocument.text\"/><manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"styles.xml\" manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"meta.xml\" manifest:media-type=\"text/xml\"/>");
    for (name, data) in &w.images {
        manifest.push_str(&format!("<manifest:file-entry manifest:full-path=\"{name}\" manifest:media-type=\"{}\"/>", affice_core::package::sniff_image(data)));
    }
    manifest.push_str("</manifest:manifest>");
    let mut pkg = PackageWriter::new();
    pkg.add_stored("mimetype", b"application/vnd.oasis.opendocument.text")?;
    pkg.add("META-INF/manifest.xml", manifest.as_bytes())?;
    pkg.add("content.xml", content.as_bytes())?;
    pkg.add("styles.xml", styles.as_bytes())?;
    pkg.add("meta.xml", meta.as_bytes())?;
    for (name, data) in &w.images {
        pkg.add_stored(name, data)?;
    }
    pkg.finish()
}

fn open_kind_mismatch(open: &[ListKind], depth: usize, kind: ListKind) -> bool {
    depth == 1 && open.first().is_some_and(|k| *k != kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let mut d = super::super::markdown::read(
            "# Heading\n\nPlain **bold**  *it* [link](https://example.com)\n\n- a\n  - b\n\n1. x\n2. y\n\n| H1 | H2 |\n| --- | --- |\n| 1 | 2 |\n",
        );
        d.settings.title = "Odt doc".into();
        d.settings.footer.center = "Page {PAGE}".into();
        d.blocks[1].para_mut().unwrap().align = Some(Align::Center);
        let back = read(&write(&d).unwrap()).unwrap();
        assert_eq!(back.settings.title, "Odt doc");
        assert_eq!(back.settings.footer.center, "Page {PAGE}");
        assert_eq!(back.blocks[0].para().unwrap().style, ParaStyle::H1);
        let p = back.blocks[1].para().unwrap();
        assert_eq!(p.text(), d.blocks[1].para().unwrap().text());
        assert_eq!(p.align, Some(Align::Center));
        assert!(p.runs.iter().any(|r| r.fmt.bold && r.text == "bold"));
        assert!(p.runs.iter().any(|r| r.fmt.link.as_deref() == Some("https://example.com")));
        assert_eq!(back.blocks[3].para().unwrap().list, Some(ListInfo { kind: ListKind::Bullet, level: 1 }));
        assert_eq!(back.blocks[4].para().unwrap().list.unwrap().kind, ListKind::Number);
        assert!(matches!(&back.blocks[6], Block::Table(t) if t.rows.len() == 2 && t.header));
    }
}
