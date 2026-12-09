//! HTML import (a forgiving tag-soup parser) and standalone HTML export.

use crate::model::*;
use affice_core::Color;
use base64::Engine;

// ------------------------------------------------------------------ parsing

#[derive(Debug, Clone)]
pub enum HNode {
    El(HEl),
    Text(String),
}

#[derive(Debug, Clone, Default)]
pub struct HEl {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<HNode>,
}

impl HEl {
    pub fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str())
    }
    pub fn style(&self, prop: &str) -> Option<String> {
        let s = self.attr("style")?;
        s.split(';').find_map(|d| {
            let (k, v) = d.split_once(':')?;
            if k.trim().eq_ignore_ascii_case(prop) {
                Some(v.trim().trim_end_matches("!important").trim().to_string())
            } else {
                None
            }
        })
    }
    pub fn text(&self) -> String {
        let mut s = String::new();
        for c in &self.children {
            match c {
                HNode::Text(t) => s.push_str(t),
                HNode::El(e) => s.push_str(&e.text()),
            }
        }
        s
    }
}

const VOID: &[&str] = &["br", "img", "hr", "meta", "link", "input", "col", "area", "base", "wbr", "source"];

pub fn parse(src: &str) -> HEl {
    let mut stack: Vec<HEl> = vec![HEl { tag: "#root".into(), ..Default::default() }];
    let b = src.as_bytes();
    let mut i = 0;
    let mut text_start = 0;
    let push_text = |stack: &mut Vec<HEl>, t: &str| {
        if !t.is_empty() {
            stack.last_mut().unwrap().children.push(HNode::Text(entities(t)));
        }
    };
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        push_text(&mut stack, &src[text_start..i]);
        if src[i..].starts_with("<!--") {
            i = src[i..].find("-->").map(|e| i + e + 3).unwrap_or(b.len());
            text_start = i;
            continue;
        }
        if src[i..].starts_with("<!") || src[i..].starts_with("<?") {
            i = src[i..].find('>').map(|e| i + e + 1).unwrap_or(b.len());
            text_start = i;
            continue;
        }
        let end = find_tag_end(src, i).unwrap_or(b.len());
        let inner = &src[i + 1..end.saturating_sub(1).max(i + 1)];
        i = end;
        text_start = i;
        if let Some(name) = inner.strip_prefix('/') {
            let name = name.trim().to_ascii_lowercase();
            if let Some(pos) = stack.iter().rposition(|e| e.tag == name) {
                if pos > 0 {
                    while stack.len() > pos {
                        let e = stack.pop().unwrap();
                        stack.last_mut().unwrap().children.push(HNode::El(e));
                    }
                }
            }
            continue;
        }
        let self_close = inner.ends_with('/');
        let inner = inner.trim_end_matches('/');
        let name_end = inner.find(|c: char| c.is_whitespace()).unwrap_or(inner.len());
        let tag = inner[..name_end].to_ascii_lowercase();
        if tag.is_empty() {
            continue;
        }
        let el = HEl { tag: tag.clone(), attrs: parse_attrs(&inner[name_end..]), children: vec![] };
        // raw text elements
        if tag == "script" || tag == "style" || tag == "title" {
            let close = format!("</{tag}");
            let lower = src[i..].to_ascii_lowercase();
            let e = lower.find(&close).map(|e| i + e).unwrap_or(b.len());
            let mut el = el;
            if tag == "title" {
                el.children.push(HNode::Text(entities(&src[i..e])));
            }
            stack.last_mut().unwrap().children.push(HNode::El(el));
            i = src[e..].find('>').map(|x| e + x + 1).unwrap_or(b.len());
            text_start = i;
            continue;
        }
        // implicit closes
        let closes_p = matches!(tag.as_str(), "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "table" | "blockquote" | "pre" | "hr");
        if closes_p {
            if let Some(pos) = stack.iter().rposition(|e| e.tag == "p") {
                if !stack[pos..].iter().any(|e| matches!(e.tag.as_str(), "td" | "th" | "li")) {
                    while stack.len() > pos {
                        let e = stack.pop().unwrap();
                        stack.last_mut().unwrap().children.push(HNode::El(e));
                    }
                }
            }
        }
        let sibling_closes: &[&str] = match tag.as_str() {
            "li" => &["li"],
            "td" | "th" => &["td", "th"],
            "tr" => &["tr"],
            _ => &[],
        };
        if !sibling_closes.is_empty() {
            let boundary = match tag.as_str() {
                "li" => &["ul", "ol"][..],
                "tr" => &["table"][..],
                _ => &["tr", "table"][..],
            };
            if let Some(pos) = stack.iter().rposition(|e| sibling_closes.contains(&e.tag.as_str()) || boundary.contains(&e.tag.as_str())) {
                if sibling_closes.contains(&stack[pos].tag.as_str()) {
                    while stack.len() > pos {
                        let e = stack.pop().unwrap();
                        stack.last_mut().unwrap().children.push(HNode::El(e));
                    }
                }
            }
        }
        if self_close || VOID.contains(&tag.as_str()) {
            stack.last_mut().unwrap().children.push(HNode::El(el));
        } else {
            stack.push(el);
        }
    }
    push_text(&mut stack, &src[text_start.min(src.len())..]);
    while stack.len() > 1 {
        let e = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(HNode::El(e));
    }
    stack.pop().unwrap()
}

fn find_tag_end(src: &str, start: usize) -> Option<usize> {
    let mut q: Option<char> = None;
    for (k, c) in src[start..].char_indices() {
        match (q, c) {
            (Some(qc), c) if c == qc => q = None,
            (None, '"' | '\'') if k > 0 => q = Some(c),
            (None, '>') => return Some(start + k + 1),
            _ => {}
        }
    }
    None
}

fn parse_attrs(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < c.len() {
        while i < c.len() && c[i].is_whitespace() {
            i += 1;
        }
        let ks = i;
        while i < c.len() && !c[i].is_whitespace() && c[i] != '=' {
            i += 1;
        }
        let key: String = c[ks..i].iter().collect::<String>().to_ascii_lowercase();
        while i < c.len() && c[i].is_whitespace() {
            i += 1;
        }
        let mut val = String::new();
        if i < c.len() && c[i] == '=' {
            i += 1;
            while i < c.len() && c[i].is_whitespace() {
                i += 1;
            }
            if i < c.len() && (c[i] == '"' || c[i] == '\'') {
                let q = c[i];
                i += 1;
                let vs = i;
                while i < c.len() && c[i] != q {
                    i += 1;
                }
                val = c[vs..i].iter().collect();
                i += 1;
            } else {
                let vs = i;
                while i < c.len() && !c[i].is_whitespace() {
                    i += 1;
                }
                val = c[vs..i].iter().collect();
            }
        }
        if !key.is_empty() {
            out.push((key, entities(&val)));
        }
    }
    out
}

pub fn entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let end = after.find(';').filter(|e| *e <= 10);
        let decoded = end.and_then(|e| {
            let name = &after[..e];
            if let Some(num) = name.strip_prefix('#') {
                let v = if let Some(h) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) { u32::from_str_radix(h, 16).ok() } else { num.parse().ok() };
                v.and_then(char::from_u32).map(|c| c.to_string())
            } else {
                Some(
                    match name {
                        "amp" => "&",
                        "lt" => "<",
                        "gt" => ">",
                        "quot" => "\"",
                        "apos" => "'",
                        "nbsp" => "\u{a0}",
                        "mdash" => "—",
                        "ndash" => "–",
                        "hellip" => "…",
                        "lsquo" => "‘",
                        "rsquo" => "’",
                        "ldquo" => "“",
                        "rdquo" => "”",
                        "copy" => "©",
                        "reg" => "®",
                        "trade" => "™",
                        "bull" => "•",
                        "middot" => "·",
                        "euro" => "€",
                        "pound" => "£",
                        "times" => "×",
                        "deg" => "°",
                        _ => return None,
                    }
                    .to_string(),
                )
            }
        });
        match decoded {
            Some(d) => {
                out.push_str(&d);
                rest = &after[end.unwrap() + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Bytes of a `data:` URI.
pub fn data_uri(url: &str) -> Option<Vec<u8>> {
    let rest = url.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    if meta.ends_with(";base64") {
        base64::engine::general_purpose::STANDARD.decode(data.trim()).ok()
    } else {
        Some(data.as_bytes().to_vec())
    }
}

pub fn css_color(v: &str) -> Option<Color> {
    let v = v.trim();
    if let Some(inner) = v.strip_prefix("rgba(").or_else(|| v.strip_prefix("rgb(")) {
        let parts: Vec<f32> =
            inner.trim_end_matches(')').split([',', ' ', '/']).filter(|s| !s.is_empty()).filter_map(|s| s.trim().trim_end_matches('%').parse().ok()).collect();
        if parts.len() >= 3 {
            let a = parts.get(3).map(|a| if *a <= 1.0 { a * 255.0 } else { *a }).unwrap_or(255.0);
            return Some(Color::rgba(parts[0] as u8, parts[1] as u8, parts[2] as u8, a as u8));
        }
        return None;
    }
    if v == "transparent" || v == "inherit" || v == "initial" {
        return None;
    }
    Color::parse(v)
}

fn css_pt(v: &str) -> Option<f32> {
    let v = v.trim();
    let px = affice_core::units::parse_length_px(v).or_else(|| match v {
        "small" => Some(13.0),
        "medium" => Some(16.0),
        "large" => Some(18.0),
        "x-large" => Some(24.0),
        "xx-large" => Some(32.0),
        _ => None,
    })?;
    Some((px * 0.75 * 2.0).round() / 2.0)
}

// ------------------------------------------------------------------ to model

struct Builder {
    blocks: Vec<Block>,
    cur: Option<Paragraph>,
}

impl Builder {
    fn para(&mut self) -> &mut Paragraph {
        self.cur.get_or_insert_with(Paragraph::default)
    }
    fn end_para(&mut self) {
        if let Some(mut p) = self.cur.take() {
            // collapse whitespace edges created by source formatting
            if let Some(first) = p.runs.first_mut() {
                let t = first.text.trim_start().to_string();
                first.text = t;
            }
            if let Some(last) = p.runs.last_mut() {
                let t = last.text.trim_end().to_string();
                last.text = t;
            }
            p.normalize();
            if !p.is_empty() || p.style != ParaStyle::Normal || p.list.is_some() {
                self.blocks.push(Block::Para(p));
            }
        }
    }
    fn start_para(&mut self, template: Paragraph) {
        self.end_para();
        self.cur = Some(template);
    }
}

fn apply_inline(el: &HEl, f: &mut CharFmt) {
    match el.tag.as_str() {
        "b" | "strong" => f.bold = true,
        "i" | "em" | "cite" | "dfn" => f.italic = true,
        "u" | "ins" => f.underline = true,
        "s" | "strike" | "del" => f.strike = true,
        "sup" => f.script = 1,
        "sub" => f.script = -1,
        "code" | "kbd" | "samp" | "tt" => {
            f.code = true;
            f.font = Some("Liberation Mono".into())
        }
        "mark" => f.highlight = Some(Color::rgb(255, 240, 0)),
        "a" => {
            if let Some(h) = el.attr("href") {
                f.link = Some(h.to_string());
            }
        }
        "font" => {
            if let Some(c) = el.attr("color").and_then(css_color) {
                f.color = Some(c);
            }
            if let Some(face) = el.attr("face") {
                f.font = Some(clean_font(face));
            }
        }
        _ => {}
    }
    if let Some(w) = el.style("font-weight") {
        f.bold = w == "bold" || w == "bolder" || w.parse::<u32>().is_ok_and(|n| n >= 600);
    }
    if let Some(s) = el.style("font-style") {
        f.italic = s == "italic" || s == "oblique";
    }
    if let Some(d) = el.style("text-decoration").or_else(|| el.style("text-decoration-line")) {
        if d.contains("underline") {
            f.underline = true;
        }
        if d.contains("line-through") {
            f.strike = true;
        }
    }
    if let Some(c) = el.style("color").and_then(|c| css_color(&c)) {
        f.color = Some(c).filter(|c| *c != Color::BLACK);
    }
    if let Some(c) = el.style("background-color").or_else(|| el.style("background")).and_then(|c| css_color(&c)) {
        if c.a > 0 && c != Color::WHITE {
            f.highlight = Some(c);
        }
    }
    if let Some(s) = el.style("font-size").and_then(|s| css_pt(&s)) {
        f.size = Some(s);
    }
    if let Some(ff) = el.style("font-family") {
        f.font = Some(clean_font(&ff));
    }
    if let Some(v) = el.style("vertical-align") {
        f.script = match v.as_str() {
            "super" => 1,
            "sub" => -1,
            _ => f.script,
        };
    }
}

fn clean_font(f: &str) -> String {
    let first = f.split(',').next().unwrap_or(f).trim().trim_matches(['"', '\'']);
    map_font(first)
}

/// Maps proprietary fonts to their metric-compatible bundled equivalents.
pub fn map_font(f: &str) -> String {
    match f.to_ascii_lowercase().as_str() {
        "calibri" | "calibri light" => "Carlito".into(),
        "cambria" => "Caladea".into(),
        "courier new" | "consolas" | "courier" | "monospace" => "Liberation Mono".into(),
        _ => f.to_string(),
    }
}

fn block_format(el: &HEl, p: &mut Paragraph) {
    if let Some(a) = el.style("text-align").or_else(|| el.attr("align").map(String::from)) {
        p.align = match a.as_str() {
            "center" => Some(Align::Center),
            "right" | "end" => Some(Align::Right),
            "justify" => Some(Align::Justify),
            "left" | "start" => Some(Align::Left),
            _ => p.align,
        };
    }
    if let Some(m) = el.style("margin-left").or_else(|| el.style("padding-left")).and_then(|v| css_pt(&v)) {
        p.indent = m;
    }
    if let Some(t) = el.style("text-indent").and_then(|v| css_pt(&v)) {
        p.first_line = t;
    }
    if let Some(c) = el.style("background-color").and_then(|c| css_color(&c)) {
        if c != Color::WHITE && c.a > 0 {
            p.shading = Some(c);
        }
    }
    if el.style("page-break-before").or_else(|| el.style("break-before")).is_some_and(|v| v == "always" || v == "page") {
        p.page_break_before = true;
    }
}

struct Ctx {
    list: Vec<ListKind>,
    style: ParaStyle,
    pre: bool,
}

fn walk(node: &HNode, fmt: &CharFmt, ctx: &mut Ctx, b: &mut Builder) {
    match node {
        HNode::Text(t) => {
            if ctx.pre {
                let mut first = true;
                for line in t.split('\n') {
                    if !first {
                        let tmpl = b.para().clone_format();
                        b.start_para(tmpl);
                    }
                    first = false;
                    let p = b.para();
                    let n = p.len();
                    p.insert(n, line, fmt);
                }
                return;
            }
            let mut s = String::with_capacity(t.len());
            let mut ws = false;
            for c in t.chars() {
                if c.is_whitespace() && c != '\u{a0}' {
                    if !ws {
                        s.push(' ');
                    }
                    ws = true;
                } else {
                    s.push(if c == '\u{a0}' { ' ' } else { c });
                    ws = false;
                }
            }
            if s.trim().is_empty() && b.cur.as_ref().is_none_or(|p| p.is_empty()) {
                return;
            }
            let p = b.para();
            if p.text().ends_with(' ') && s.starts_with(' ') {
                s.remove(0);
            }
            let n = p.len();
            p.insert(n, &s, fmt);
        }
        HNode::El(el) => element(el, fmt, ctx, b),
    }
}

fn children(el: &HEl, fmt: &CharFmt, ctx: &mut Ctx, b: &mut Builder) {
    for c in &el.children {
        walk(c, fmt, ctx, b);
    }
}

fn element(el: &HEl, fmt: &CharFmt, ctx: &mut Ctx, b: &mut Builder) {
    let tag = el.tag.as_str();
    match tag {
        "head" | "script" | "style" | "noscript" | "template" | "svg" | "button" | "select" | "nav" => {}
        "title" => {}
        "br" => {
            let tmpl = b.para().clone_format();
            b.start_para(tmpl);
        }
        "hr" => {
            b.end_para();
            b.blocks.push(Block::Rule);
        }
        "img" => {
            if let Some(data) = el.attr("src").and_then(data_uri) {
                b.end_para();
                let mut img = Image::from_bytes(data, 468.0);
                if let Some(w) = el.attr("width").and_then(|w| w.trim_end_matches("px").parse::<f32>().ok()) {
                    let ratio = img.height / img.width.max(1.0);
                    img.width = (w * 0.75).min(468.0);
                    img.height = img.width * ratio;
                }
                img.alt = el.attr("alt").unwrap_or("").into();
                b.blocks.push(Block::Image(img));
            } else if let Some(alt) = el.attr("alt").filter(|a| !a.is_empty()) {
                let p = b.para();
                let n = p.len();
                p.insert(n, &format!("[{alt}]"), fmt);
            }
        }
        "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "pre" | "li" | "dt" | "dd" | "address" | "figcaption" | "section"
        | "article" | "header" | "footer" | "main" | "aside" | "figure" | "center" => {
            let mut p = Paragraph::default();
            let saved_style = ctx.style;
            let saved_pre = ctx.pre;
            p.style = match tag {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => ParaStyle::heading(tag[1..].parse().unwrap_or(1)),
                "blockquote" => ParaStyle::Quote,
                "pre" => ParaStyle::Code,
                _ => ctx.style,
            };
            if let Some(s) = el.attr("class").and_then(|c| c.split_whitespace().find_map(ParaStyle::from_name).filter(|s| *s != ParaStyle::Normal)) {
                p.style = s;
            }
            if tag == "pre" {
                ctx.pre = true;
            }
            if tag == "center" {
                p.align = Some(Align::Center);
            }
            if tag == "li" {
                let kind = *ctx.list.last().unwrap_or(&ListKind::Bullet);
                p.list = Some(ListInfo { kind, level: ctx.list.len().saturating_sub(1).min(8) as u8 });
                if let Some(cb) = el.children.iter().find_map(|c| match c {
                    HNode::El(e) if e.tag == "input" && e.attr("type") == Some("checkbox") => Some(e.attr("checked").is_some()),
                    _ => None,
                }) {
                    p.checked = Some(cb);
                }
            }
            block_format(el, &mut p);
            ctx.style = p.style;
            let is_container = matches!(tag, "div" | "section" | "article" | "header" | "footer" | "main" | "aside" | "figure" | "blockquote")
                && el.children.iter().any(|c| matches!(c, HNode::El(e) if is_block(&e.tag)));
            if is_container {
                b.end_para();
            } else {
                b.start_para(p);
            }
            let mut f = fmt.clone();
            apply_inline(el, &mut f);
            children(el, &f, ctx, b);
            b.end_para();
            ctx.style = saved_style;
            ctx.pre = saved_pre;
        }
        "ul" | "ol" | "menu" => {
            b.end_para();
            ctx.list.push(if tag == "ol" { ListKind::Number } else { ListKind::Bullet });
            children(el, fmt, ctx, b);
            ctx.list.pop();
            b.end_para();
        }
        "table" => {
            b.end_para();
            let mut t = Table { header: false, ..Table::new(0, 0) };
            let mut rows: Vec<&HEl> = Vec::new();
            collect(el, "tr", &mut rows);
            for tr in rows {
                let mut row = Vec::new();
                for c in tr.children.iter().filter_map(|c| if let HNode::El(e) = c { Some(e) } else { None }).filter(|e| e.tag == "td" || e.tag == "th") {
                    if c.tag == "th" && t.rows.is_empty() {
                        t.header = true;
                    }
                    let mut sub = Builder { blocks: vec![], cur: None };
                    let mut sctx = Ctx { list: vec![], style: ParaStyle::Normal, pre: false };
                    let mut f = fmt.clone();
                    if c.tag == "th" {
                        f.bold = true;
                    }
                    apply_inline(c, &mut f);
                    let mut p0 = Paragraph::default();
                    block_format(c, &mut p0);
                    p0.shading = None;
                    sub.start_para(p0);
                    children(c, &f, &mut sctx, &mut sub);
                    sub.end_para();
                    let paras: Vec<Paragraph> = sub.blocks.into_iter().filter_map(|b| if let Block::Para(p) = b { Some(p) } else { None }).collect();
                    let colspan = c.attr("colspan").and_then(|v| v.parse().ok()).unwrap_or(1u32).max(1);
                    let rowspan = c.attr("rowspan").and_then(|v| v.parse().ok()).unwrap_or(1u32).max(1);
                    let fill = c.style("background-color").or_else(|| c.attr("bgcolor").map(String::from)).and_then(|v| css_color(&v));
                    row.push(TableCell { paras: if paras.is_empty() { vec![Paragraph::default()] } else { paras }, fill, colspan, rowspan, merged: false });
                    for _ in 1..colspan {
                        row.push(TableCell { merged: true, ..Default::default() });
                    }
                }
                if !row.is_empty() {
                    t.rows.push(row);
                }
            }
            if !t.rows.is_empty() {
                t.normalize();
                b.blocks.push(Block::Table(t));
            }
        }
        _ => {
            let mut f = fmt.clone();
            apply_inline(el, &mut f);
            children(el, &f, ctx, b);
        }
    }
}

fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "p" | "div"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "table"
            | "blockquote"
            | "pre"
            | "hr"
            | "section"
            | "article"
            | "figure"
            | "header"
            | "footer"
            | "main"
            | "aside"
    )
}

fn collect<'a>(el: &'a HEl, tag: &str, out: &mut Vec<&'a HEl>) {
    for c in &el.children {
        if let HNode::El(e) = c {
            if e.tag == tag {
                out.push(e);
            } else if e.tag != "table" {
                collect(e, tag, out);
            }
        }
    }
}

/// Converts an HTML fragment or page to blocks.
pub fn to_blocks(src: &str) -> Vec<Block> {
    let root = parse(src);
    let mut b = Builder { blocks: vec![], cur: None };
    let mut ctx = Ctx { list: vec![], style: ParaStyle::Normal, pre: false };
    let body = find(&root, "body").unwrap_or(&root);
    for c in &body.children {
        walk(c, &CharFmt::default(), &mut ctx, &mut b);
    }
    b.end_para();
    b.blocks
}

fn find<'a>(el: &'a HEl, tag: &str) -> Option<&'a HEl> {
    for c in &el.children {
        if let HNode::El(e) = c {
            if e.tag == tag {
                return Some(e);
            }
            if let Some(f) = find(e, tag) {
                return Some(f);
            }
        }
    }
    None
}

pub fn read(src: &str) -> Document {
    let root = parse(src);
    let mut d = Document { blocks: to_blocks(src), ..Default::default() };
    if let Some(t) = find(&root, "title") {
        d.settings.title = t.text().trim().to_string();
    }
    d.ensure_editable();
    d
}

// ------------------------------------------------------------------ writing

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            _ => o.push(c),
        }
    }
    o
}

pub fn runs_html(runs: &[Run]) -> String {
    let mut out = String::new();
    for r in runs {
        let f = &r.fmt;
        let mut s = esc(&r.text).replace('\n', "<br>");
        let mut css = String::new();
        if let Some(c) = f.color {
            css.push_str(&format!("color:{};", c.hex()));
        }
        if let Some(h) = f.highlight {
            css.push_str(&format!("background-color:{};", h.hex()));
        }
        if let Some(sz) = f.size {
            css.push_str(&format!("font-size:{sz}pt;"));
        }
        if let Some(font) = &f.font {
            if !f.code {
                css.push_str(&format!("font-family:'{}';", font.replace('\'', "")));
            }
        }
        if !css.is_empty() {
            s = format!("<span style=\"{css}\">{s}</span>");
        }
        if f.code {
            s = format!("<code>{s}</code>");
        }
        if f.script > 0 {
            s = format!("<sup>{s}</sup>");
        } else if f.script < 0 {
            s = format!("<sub>{s}</sub>");
        }
        if f.strike {
            s = format!("<s>{s}</s>");
        }
        if f.underline {
            s = format!("<u>{s}</u>");
        }
        if f.italic {
            s = format!("<em>{s}</em>");
        }
        if f.bold {
            s = format!("<strong>{s}</strong>");
        }
        if let Some(l) = &f.link {
            s = format!("<a href=\"{}\">{s}</a>", esc(l));
        }
        out.push_str(&s);
    }
    out
}

fn para_attrs(p: &Paragraph) -> String {
    let mut css = String::new();
    match p.align {
        Some(Align::Center) => css.push_str("text-align:center;"),
        Some(Align::Right) => css.push_str("text-align:right;"),
        Some(Align::Justify) => css.push_str("text-align:justify;"),
        _ => {}
    }
    if p.indent != 0.0 {
        css.push_str(&format!("margin-left:{}pt;", p.indent));
    }
    if p.first_line != 0.0 {
        css.push_str(&format!("text-indent:{}pt;", p.first_line));
    }
    if let Some(s) = p.shading {
        css.push_str(&format!("background-color:{};", s.hex()));
    }
    if p.page_break_before {
        css.push_str("break-before:page;");
    }
    if let Some(v) = p.space_before {
        css.push_str(&format!("margin-top:{v}pt;"));
    }
    if let Some(v) = p.space_after {
        css.push_str(&format!("margin-bottom:{v}pt;"));
    }
    if let Some(v) = p.line_height {
        css.push_str(&format!("line-height:{v};"));
    }
    if css.is_empty() {
        String::new()
    } else {
        format!(" style=\"{css}\"")
    }
}

/// The document body as HTML (no page wrapper).
pub fn body_html(doc: &Document) -> String {
    let mut out = String::new();
    let mut list_stack: Vec<ListKind> = Vec::new();
    let mut in_pre = false;
    let close_lists = |out: &mut String, stack: &mut Vec<ListKind>, to: usize| {
        while stack.len() > to {
            let k = stack.pop().unwrap();
            out.push_str(if k == ListKind::Number { "</li></ol>" } else { "</li></ul>" });
        }
    };
    for b in &doc.blocks {
        let list = b.para().and_then(|p| p.list);
        if b.para().is_none_or(|p| p.style != ParaStyle::Code) && in_pre {
            out.push_str("</pre>\n");
            in_pre = false;
        }
        match list {
            Some(l) => {
                let depth = l.level as usize + 1;
                if list_stack.len() > depth {
                    close_lists(&mut out, &mut list_stack, depth);
                }
                if list_stack.len() == depth && list_stack.last() != Some(&l.kind) {
                    close_lists(&mut out, &mut list_stack, depth - 1);
                }
                if list_stack.len() == depth {
                    out.push_str("</li>");
                }
                while list_stack.len() < depth {
                    out.push_str(if l.kind == ListKind::Number { "<ol>" } else { "<ul>" });
                    list_stack.push(l.kind);
                }
                let p = b.para().unwrap();
                let check = match p.checked {
                    Some(true) => "<input type=\"checkbox\" checked disabled> ",
                    Some(false) => "<input type=\"checkbox\" disabled> ",
                    None => "",
                };
                out.push_str(&format!("<li{}>{check}{}", para_attrs(p), runs_html(&p.runs)));
                continue;
            }
            None => close_lists(&mut out, &mut list_stack, 0),
        }
        match b {
            Block::Para(p) => {
                let body = runs_html(&p.runs);
                let attrs = para_attrs(p);
                match p.style {
                    ParaStyle::Code => {
                        if !in_pre {
                            out.push_str("<pre>");
                            in_pre = true;
                        } else {
                            out.push('\n');
                        }
                        out.push_str(&esc(&p.text()));
                        continue;
                    }
                    ParaStyle::Title => out.push_str(&format!("<h1 class=\"title\"{attrs}>{body}</h1>")),
                    ParaStyle::Subtitle => out.push_str(&format!("<p class=\"subtitle\"{attrs}>{body}</p>")),
                    ParaStyle::Quote => out.push_str(&format!("<blockquote{attrs}>{body}</blockquote>")),
                    s if s.heading_level().is_some() => {
                        let l = s.heading_level().unwrap();
                        out.push_str(&format!("<h{l}{attrs}>{body}</h{l}>"))
                    }
                    _ => out.push_str(&format!("<p{attrs}>{}</p>", if body.is_empty() { "<br>".into() } else { body })),
                }
            }
            Block::Table(t) => {
                out.push_str(&format!("<table{}>", if t.borders { " class=\"bordered\"" } else { "" }));
                if !t.col_widths.is_empty() {
                    out.push_str("<colgroup>");
                    for w in &t.col_widths {
                        out.push_str(&format!("<col style=\"width:{w}pt\">"));
                    }
                    out.push_str("</colgroup>");
                }
                for (ri, r) in t.rows.iter().enumerate() {
                    out.push_str("<tr>");
                    for c in r.iter().filter(|c| !c.merged) {
                        let tag = if t.header && ri == 0 { "th" } else { "td" };
                        let mut attrs = String::new();
                        if c.colspan > 1 {
                            attrs.push_str(&format!(" colspan=\"{}\"", c.colspan));
                        }
                        if c.rowspan > 1 {
                            attrs.push_str(&format!(" rowspan=\"{}\"", c.rowspan));
                        }
                        if let Some(f) = c.fill {
                            attrs.push_str(&format!(" style=\"background-color:{}\"", f.hex()));
                        }
                        let inner: Vec<String> = c.paras.iter().map(|p| format!("<p{}>{}</p>", para_attrs(p), runs_html(&p.runs))).collect();
                        out.push_str(&format!("<{tag}{attrs}>{}</{tag}>", inner.join("")));
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</table>");
            }
            Block::Image(img) => {
                let align = match img.align {
                    Align::Center => "text-align:center",
                    Align::Right => "text-align:right",
                    _ => "",
                };
                out.push_str(&format!(
                    "<p style=\"{align}\"><img src=\"data:{};base64,{}\" style=\"width:{}pt;height:{}pt\" alt=\"{}\"></p>",
                    img.mime(),
                    base64::engine::general_purpose::STANDARD.encode(&img.data),
                    img.width,
                    img.height,
                    esc(&img.alt)
                ));
            }
            Block::PageBreak => out.push_str("<div style=\"break-after:page\"></div>"),
            Block::Rule => out.push_str("<hr>"),
        }
        out.push('\n');
    }
    if in_pre {
        out.push_str("</pre>\n");
    }
    close_lists(&mut out, &mut list_stack, 0);
    out
}

pub fn stylesheet(doc: &Document) -> String {
    let set = doc.settings.style_set;
    let mut css = String::new();
    let rule = |sel: &str, s: ParaStyle| {
        let d = set.def(s);
        format!(
            "{sel}{{font-family:'{}',{};font-size:{}pt;color:{};font-weight:{};font-style:{};margin:{}pt 0 {}pt;line-height:{};{}}}\n",
            d.font,
            if d.font.contains("Mono") {
                "monospace"
            } else if d.font == "Caladea" {
                "serif"
            } else {
                "sans-serif"
            },
            d.size,
            d.color.hex(),
            if d.bold { 700 } else { 400 },
            if d.italic { "italic" } else { "normal" },
            d.before,
            d.after,
            d.line,
            match d.align {
                Align::Center => "text-align:center;",
                _ => "",
            }
        )
    };
    css.push_str(&rule("body,p,li,td,th", ParaStyle::Normal));
    css.push_str(&rule("h1.title", ParaStyle::Title));
    css.push_str(&rule(".subtitle", ParaStyle::Subtitle));
    for l in 1..=6u8 {
        css.push_str(&rule(&format!("h{l}"), ParaStyle::heading(l)));
    }
    css.push_str(&rule("blockquote", ParaStyle::Quote));
    css.push_str(&rule("pre,code", ParaStyle::Code));
    css.push_str("body{max-width:");
    css.push_str(&format!("{}pt;margin:48px auto;padding:0 24px}}\n", doc.settings.page.content_width_pt()));
    css.push_str("li p{margin:0}table{border-collapse:collapse;margin:6pt 0}table.bordered td,table.bordered th{border:1px solid #999}td,th{padding:3pt 6pt;vertical-align:top}td p,th p{margin:0}blockquote{border-left:3px solid #ccc;padding-left:12pt}pre{white-space:pre-wrap}\n");
    if let Some(c) = doc.settings.page_color {
        css.push_str(&format!("html{{background:{}}}\n", c.hex()));
    }
    css
}

pub fn write(doc: &Document) -> String {
    let title = if doc.settings.title.is_empty() { "Document".to_string() } else { doc.settings.title.clone() };
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"generator\" content=\"Affice\">\n<title>{}</title>\n<style>\n{}</style>\n</head>\n<body>\n{}</body>\n</html>\n",
        esc(&title),
        stylesheet(doc),
        body_html(doc)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import() {
        let d = read("<html><head><title>T</title></head><body><h2>Head</h2><p>Hello <b>bold <i>both</i></b> &amp; <a href=\"x\">link</a></p><ul><li>a<li>b<ul><li>c</ul></ul><table><tr><th>H<th>v<tr><td>1<td>2</table><p style=\"text-align:center\">c</p></body></html>");
        assert_eq!(d.settings.title, "T");
        assert_eq!(d.blocks[0].para().unwrap().style, ParaStyle::H2);
        let p = d.blocks[1].para().unwrap();
        assert_eq!(p.text(), "Hello bold both & link");
        assert!(p.runs.iter().any(|r| r.fmt.bold && r.fmt.italic && r.text == "both"));
        assert_eq!(d.blocks[4].para().unwrap().list.unwrap().level, 1);
        assert!(matches!(&d.blocks[5], Block::Table(t) if t.header && t.rows[0].len() == 2 && t.rows.len() == 2));
        assert_eq!(d.blocks[6].para().unwrap().align, Some(Align::Center));
        let back = read(&write(&d));
        assert_eq!(back.blocks, d.blocks);
    }
}
