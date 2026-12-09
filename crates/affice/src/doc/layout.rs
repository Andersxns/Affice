//! Page layout for documents: paragraphs become galleys that are split across pages by row.
//! All coordinates are "canvas" pixels: pages are stacked vertically with a gap between them.

use crate::theme::{c32, family};
use affice_docs::model::*;
use eframe::egui::{self, pos2, text::LayoutJob, vec2, Align, Color32, FontId, Galley, Pos2, Rect, Stroke, TextFormat};
use std::sync::Arc;

pub const GAP: f32 = 24.0;
pub const PX_PER_PT: f32 = 96.0 / 72.0;

/// Where a paragraph lives: a top-level block or a paragraph inside a table cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PRef {
    Block(usize),
    Cell { b: usize, r: usize, c: usize, p: usize },
}

impl PRef {
    pub fn block(self) -> usize {
        match self {
            PRef::Block(b) | PRef::Cell { b, .. } => b,
        }
    }
    pub fn same_container(self, o: PRef) -> bool {
        match (self, o) {
            (PRef::Block(_), PRef::Block(_)) => true,
            (PRef::Cell { b, r, c, .. }, PRef::Cell { b: b2, r: r2, c: c2, .. }) => b == b2 && r == r2 && c == c2,
            _ => false,
        }
    }
}

/// Every editable paragraph in reading order.
pub fn refs(doc: &Document) -> Vec<PRef> {
    let mut out = Vec::new();
    for (i, b) in doc.blocks.iter().enumerate() {
        match b {
            Block::Para(_) => out.push(PRef::Block(i)),
            Block::Table(t) => {
                for (r, row) in t.rows.iter().enumerate() {
                    for (c, cell) in row.iter().enumerate() {
                        if cell.merged {
                            continue;
                        }
                        for p in 0..cell.paras.len() {
                            out.push(PRef::Cell { b: i, r, c, p });
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

pub fn para(doc: &Document, r: PRef) -> Option<&Paragraph> {
    match r {
        PRef::Block(b) => doc.blocks.get(b)?.para(),
        PRef::Cell { b, r, c, p } => match doc.blocks.get(b)? {
            Block::Table(t) => t.rows.get(r)?.get(c)?.paras.get(p),
            _ => None,
        },
    }
}

pub fn para_mut(doc: &mut Document, r: PRef) -> Option<&mut Paragraph> {
    match r {
        PRef::Block(b) => doc.blocks.get_mut(b)?.para_mut(),
        PRef::Cell { b, r, c, p } => match doc.blocks.get_mut(b)? {
            Block::Table(t) => t.rows.get_mut(r)?.get_mut(c)?.paras.get_mut(p),
            _ => None,
        },
    }
}

/// One piece of a paragraph on one page.
#[derive(Clone, Copy, Debug)]
pub struct Frag {
    pub page: usize,
    /// Canvas y where the galley row at `g0` is drawn.
    pub top: f32,
    pub g0: f32,
    pub g1: f32,
}

pub struct ParaBox {
    pub galley: Arc<Galley>,
    /// Canvas x of the galley origin (after alignment offset).
    pub x: f32,
    /// Horizontal extent of the paragraph's column (for hit testing).
    pub left: f32,
    pub right: f32,
    pub frags: Vec<Frag>,
    pub label: Option<(Arc<Galley>, Pos2)>,
    pub shading: Option<(Color32, bool)>,
}

pub enum Deco {
    Fill(Rect, Color32),
    Line(Pos2, Pos2, Stroke),
    Image(usize, Rect),
    Galley(Pos2, Arc<Galley>),
}

pub struct DocLayout {
    pub page_w: f32,
    pub page_h: f32,
    pub pages: usize,
    pub paras: Vec<ParaBox>,
    pub decos: Vec<Deco>,
    pub images: Vec<(usize, Rect)>,
    pub k: f32,
}

pub fn page_top(l: &DocLayout, page: usize) -> f32 {
    page as f32 * (l.page_h + GAP)
}

struct Ctx<'a, 'f> {
    doc: &'a Document,
    k: f32,
    fonts: &'a mut egui::epaint::text::FontsView<'f>,
}

fn style_def(doc: &Document, s: ParaStyle) -> StyleDef {
    doc.settings.style_set.def(s)
}

pub fn text_format(def: &StyleDef, f: &CharFmt, k: f32, line: f32, para_code: bool) -> TextFormat {
    let size_pt = f.size.unwrap_or(def.size) * if f.code && !para_code { 0.85 } else { 1.0 };
    let mut size = size_pt * k;
    let bold = f.bold || def.bold;
    let italic = f.italic || def.italic;
    let font = if f.code || para_code { "Liberation Mono" } else { f.font.as_deref().unwrap_or(&def.font) };
    let (fam, synth) = family(font, bold, italic);
    let line_h = size * 1.2 * line;
    let mut valign = Align::BOTTOM;
    if f.script != 0 {
        size *= 0.65;
        valign = if f.script > 0 { Align::TOP } else { Align::BOTTOM };
    }
    let mut color = f.color.map(c32).unwrap_or_else(|| c32(def.color));
    if f.link.is_some() && f.color.is_none() {
        color = Color32::from_rgb(0x1f, 0x4e, 0x8c);
    }
    let line_stroke = crate::theme::stroke((size / 14.0).max(1.0), color);
    TextFormat {
        font_id: FontId::new(size.max(1.0), fam),
        color,
        background: f.highlight.map(c32).unwrap_or(if f.code { Color32::from_gray(238) } else { Color32::TRANSPARENT }),
        italics: synth,
        underline: if f.underline || f.link.is_some() { line_stroke } else { Stroke::NONE },
        strikethrough: if f.strike { line_stroke } else { Stroke::NONE },
        valign,
        line_height: Some(line_h.max(1.0)),
        ..Default::default()
    }
}

/// Builds the text job for one paragraph.
pub fn para_job(doc: &Document, p: &Paragraph, k: f32, width: f32) -> LayoutJob {
    let def = style_def(doc, p.style);
    let line = p.line_height.unwrap_or(def.line);
    let code = p.style == ParaStyle::Code;
    let mut job = LayoutJob::default();
    job.wrap.max_width = width.max(10.0);
    let first = (p.first_line.max(0.0)) * k;
    let mut leading = first;
    for r in &p.runs {
        if r.text.is_empty() {
            continue;
        }
        let mut fmt = text_format(&def, &r.fmt, k, line, code);
        if let Some(c) = p.shading {
            if fmt.background == Color32::TRANSPARENT {
                let _ = c;
            }
        }
        job.append(&r.text, leading, std::mem::take(&mut fmt));
        leading = 0.0;
    }
    if job.sections.is_empty() {
        let f = p.runs.first().map(|r| r.fmt.clone()).unwrap_or_default();
        job.append("", leading, text_format(&def, &f, k, line, code));
    }
    let align = p.align.unwrap_or(def.align);
    job.halign = match align {
        affice_docs::model::Align::Center => Align::Center,
        affice_docs::model::Align::Right => Align::RIGHT,
        _ => Align::LEFT,
    };
    job.justify = align == affice_docs::model::Align::Justify;
    job
}

fn align_offset(p: &Paragraph, def: &StyleDef, width: f32) -> f32 {
    match p.align.unwrap_or(def.align) {
        affice_docs::model::Align::Center => width / 2.0,
        affice_docs::model::Align::Right => width,
        _ => 0.0,
    }
}

/// Lays a paragraph out in a column; returns its box with fragments starting at (`x`, `*y`) on `*page`,
/// moving to new pages as needed. `bottom(page)` is the canvas y where content must stop.
#[allow(clippy::too_many_arguments)]
fn flow_para(
    cx: &mut Ctx<'_, '_>,
    p: &Paragraph,
    label: Option<&str>,
    x: f32,
    width: f32,
    y: &mut f32,
    page: &mut usize,
    page_h: f32,
    margin_top: f32,
    content_h: f32,
    paginate: bool,
    tight_after: bool,
) -> ParaBox {
    let k = cx.k;
    let def = style_def(cx.doc, p.style);
    let list_indent = p.list.map(|l| (l.level as f32 + 1.0) * 18.0).unwrap_or(0.0);
    let indent = (p.indent.max(0.0) + list_indent) * k;
    let quote_pad = if p.style == ParaStyle::Quote { 10.0 * k } else { 0.0 };
    let code_pad = if p.style == ParaStyle::Code || p.shading.is_some() { 4.0 * k } else { 0.0 };
    let tx = x + indent + quote_pad + code_pad;
    let tw = (width - indent - quote_pad - code_pad * 2.0).max(20.0);
    let job = para_job(cx.doc, p, k, tw);
    let galley = cx.fonts.layout_job(job);
    let off = align_offset(p, &def, tw);
    let before = p.space_before.unwrap_or(def.before) * k;
    let after = if tight_after { 0.0 } else { p.space_after.unwrap_or(def.after) * k };
    let page_bottom = |pg: usize| pg as f32 * (page_h + GAP) + margin_top + content_h;
    let page_content_top = |pg: usize| pg as f32 * (page_h + GAP) + margin_top;
    if paginate && (*y - page_content_top(*page)).abs() > 0.5 {
        *y += before;
    } else if !paginate {
        *y += before;
    }
    let mut frags = Vec::new();
    let mut start_row_y = galley.rows.first().map(|r| r.min_y()).unwrap_or(0.0);
    let mut frag_top = *y;
    let mut label_pos = None;
    for (ri, row) in galley.rows.iter().enumerate() {
        let bottom_in_canvas = frag_top + (row.max_y() - start_row_y);
        if paginate && bottom_in_canvas > page_bottom(*page) + 0.5 && !(ri == 0 && (frag_top - page_content_top(*page)).abs() < 0.5) {
            // the row does not fit: close the fragment, start on the next page
            if row.min_y() > start_row_y {
                frags.push(Frag { page: *page, top: frag_top, g0: start_row_y, g1: row.min_y() });
            }
            *page += 1;
            start_row_y = row.min_y();
            frag_top = page_content_top(*page);
        }
        if ri == 0 {
            label_pos = Some(pos2(tx - 18.0 * k, frag_top + row.min_y() - start_row_y));
        }
    }
    let end_y = galley.rows.last().map(|r| r.max_y()).unwrap_or(start_row_y);
    frags.push(Frag { page: *page, top: frag_top, g0: start_row_y, g1: end_y.max(start_row_y + 1.0) });
    *y = frag_top + (end_y - start_row_y) + after;
    let label = label.and_then(|l| {
        let first_fmt = p.runs.first().map(|r| r.fmt.clone()).unwrap_or_default();
        let mut f = text_format(
            &def,
            &CharFmt { underline: false, strike: false, link: None, highlight: None, ..first_fmt },
            k,
            p.line_height.unwrap_or(def.line),
            false,
        );
        f.background = Color32::TRANSPARENT;
        let mut job = LayoutJob::default();
        job.append(l, 0.0, f);
        let g = cx.fonts.layout_job(job);
        label_pos.map(|pos| (g, pos))
    });
    let shading = if p.style == ParaStyle::Code {
        Some((p.shading.map(c32).unwrap_or(Color32::from_gray(244)), false))
    } else if p.style == ParaStyle::Quote {
        Some((Color32::from_gray(190), true))
    } else {
        p.shading.map(|c| (c32(c), false))
    };
    ParaBox { galley, x: tx + off, left: x, right: x + width, frags, label, shading }
}

pub fn layout(doc: &Document, k: f32, fonts: &mut egui::epaint::text::FontsView<'_>) -> DocLayout {
    let (wpt, hpt) = doc.settings.page.dims_pt();
    let m = &doc.settings.page.margins;
    let page_w = wpt * k;
    let page_h = hpt * k;
    let margin_top = m.top * 72.0 * k;
    let margin_left = m.left * 72.0 * k;
    let content_w = doc.settings.page.content_width_pt() * k;
    let content_h = doc.settings.page.content_height_pt() * k;
    let refs = refs(doc);
    let mut cx = Ctx { doc, k, fonts };
    let numbers = doc.list_numbers();
    let mut paras: Vec<Option<ParaBox>> = (0..refs.len()).map(|_| None).collect();
    let index_of = |r: PRef| refs.iter().position(|x| *x == r);
    let mut decos = Vec::new();
    let mut images = Vec::new();
    let mut page = 0usize;
    let ctop = |pg: usize| pg as f32 * (page_h + GAP) + margin_top;
    let cbottom = |pg: usize| ctop(pg) + content_h;
    let mut y = ctop(0);
    let mut flat = 0usize;
    for (bi, b) in doc.blocks.iter().enumerate() {
        match b {
            Block::Para(p) => {
                if p.page_break_before && (y - ctop(page)).abs() > 0.5 {
                    page += 1;
                    y = ctop(page);
                }
                let label = numbers.get(bi).cloned().flatten().or_else(|| p.checked.map(|c| if c { "☑".into() } else { "☐".into() }));
                let next_list = matches!(doc.blocks.get(bi + 1), Some(Block::Para(q)) if q.list.is_some() || q.checked.is_some());
                let tight = (p.list.is_some() || p.checked.is_some()) && next_list && p.space_after.is_none();
                let pb = flow_para(&mut cx, p, label.as_deref(), margin_left, content_w, &mut y, &mut page, page_h, margin_top, content_h, true, tight);
                if let Some(i) = index_of(PRef::Block(bi)) {
                    paras[i] = Some(pb);
                }
                flat += 1;
            }
            Block::PageBreak => {
                decos.push(Deco::Line(pos2(margin_left, y + 6.0), pos2(margin_left + content_w, y + 6.0), crate::theme::stroke(1.0, Color32::from_gray(200))));
                page += 1;
                y = ctop(page);
            }
            Block::Rule => {
                y += 6.0 * k;
                decos.push(Deco::Line(pos2(margin_left, y), pos2(margin_left + content_w, y), crate::theme::stroke(1.0, Color32::from_gray(150))));
                y += 8.0 * k;
            }
            Block::Image(img) => {
                let mut w = img.width * k;
                let mut h = img.height * k;
                if w > content_w {
                    h *= content_w / w;
                    w = content_w;
                }
                if h > content_h {
                    w *= content_h / h;
                    h = content_h;
                }
                if y + h > cbottom(page) && (y - ctop(page)).abs() > 0.5 {
                    page += 1;
                    y = ctop(page);
                }
                let x = match img.align {
                    affice_docs::model::Align::Center => margin_left + (content_w - w) / 2.0,
                    affice_docs::model::Align::Right => margin_left + content_w - w,
                    _ => margin_left,
                };
                let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
                decos.push(Deco::Image(bi, r));
                images.push((bi, r));
                y += h + 6.0 * k;
            }
            Block::Table(t) => {
                let cols = t.cols().max(1);
                let mut widths: Vec<f32> = if t.col_widths.len() == cols && t.col_widths.iter().all(|w| *w > 0.0) {
                    t.col_widths.iter().map(|w| w * k).collect()
                } else {
                    vec![content_w / cols as f32; cols]
                };
                let total: f32 = widths.iter().sum();
                if total > content_w + 1.0 || total < content_w * 0.3 {
                    let s = content_w / total;
                    widths.iter_mut().for_each(|w| *w *= s);
                }
                let xs: Vec<f32> = std::iter::once(margin_left)
                    .chain(widths.iter().scan(margin_left, |acc, w| {
                        *acc += w;
                        Some(*acc)
                    }))
                    .collect();
                let pad_x = 5.0 * k;
                let pad_y = 3.0 * k;
                let border = crate::theme::stroke(1.0, if t.borders { Color32::from_gray(140) } else { Color32::from_gray(225) });
                y += 4.0 * k;
                let t_page = page;
                for (ri, row) in t.rows.iter().enumerate() {
                    // lay cells out off-page first to know the row height
                    let mut boxes: Vec<(usize, Vec<ParaBox>, f32)> = Vec::new();
                    let mut row_h: f32 = 0.0;
                    for (ci, cell) in row.iter().enumerate() {
                        if cell.merged {
                            continue;
                        }
                        let span = (cell.colspan.max(1) as usize).min(cols - ci.min(cols - 1));
                        let x0 = xs[ci.min(cols - 1)];
                        let x1 = xs[(ci + span).min(cols)];
                        let mut cy = 0.0;
                        let mut pg = 0usize;
                        let mut bs = Vec::new();
                        let np = cell.paras.len();
                        for (pi, p) in cell.paras.iter().enumerate() {
                            let pb = flow_para(
                                &mut cx,
                                p,
                                None,
                                x0 + pad_x,
                                x1 - x0 - pad_x * 2.0,
                                &mut cy,
                                &mut pg,
                                page_h,
                                0.0,
                                f32::INFINITY,
                                false,
                                pi + 1 == np,
                            );
                            bs.push(pb);
                        }
                        row_h = row_h.max(cy);
                        boxes.push((ci, bs, x1 - x0));
                    }
                    let row_h = row_h + pad_y * 2.0;
                    if y + row_h > cbottom(page) && (y - ctop(page)).abs() > 0.5 {
                        page += 1;
                        y = ctop(page);
                    }
                    for (ci, bs, w) in boxes {
                        let cell = &row[ci];
                        let x0 = xs[ci.min(cols - 1)];
                        let r = Rect::from_min_size(pos2(x0, y), vec2(w, row_h));
                        let fill = cell.fill.map(c32).or(if t.header && ri == 0 { Some(Color32::from_gray(242)) } else { None });
                        if let Some(f) = fill {
                            decos.push(Deco::Fill(r, f));
                        }
                        decos.push(Deco::Line(r.left_top(), r.right_top(), border));
                        decos.push(Deco::Line(r.left_bottom(), r.right_bottom(), border));
                        decos.push(Deco::Line(r.left_top(), r.left_bottom(), border));
                        decos.push(Deco::Line(r.right_top(), r.right_bottom(), border));
                        for (pi, mut pb) in bs.into_iter().enumerate() {
                            for f in &mut pb.frags {
                                f.page = page;
                                f.top += y + pad_y;
                            }
                            if let Some((_, pos)) = &mut pb.label {
                                pos.y += y + pad_y;
                            }
                            if let Some(i) = index_of(PRef::Cell { b: bi, r: ri, c: ci, p: pi }) {
                                paras[i] = Some(pb);
                            }
                        }
                    }
                    y += row_h;
                }
                if t_page == page {}
                y += 8.0 * k;
            }
        }
        if y > cbottom(page) + 0.5 {
            // content ran past the page (an oversized item); continue on the next page
            let over = matches!(b, Block::Para(_));
            if !over {
                page += 1;
                y = ctop(page);
            }
        }
    }
    let _ = flat;
    let pages = page + 1;
    // header and footer
    let s = &doc.settings;
    for pg in 0..pages {
        if s.different_first_page && pg == 0 {
            continue;
        }
        for (hf, at_top) in [(&s.header, true), (&s.footer, false)] {
            if hf.is_empty() {
                continue;
            }
            let base = pg as f32 * (page_h + GAP);
            let yy = if at_top { base + (margin_top * 0.45).max(10.0 * k) } else { base + page_h - (m.bottom * 72.0 * k * 0.45).max(10.0 * k) };
            for (text, align) in [(&hf.left, 0), (&hf.center, 1), (&hf.right, 2)] {
                if text.is_empty() {
                    continue;
                }
                let t = expand_fields(text, pg + 1, pages, &s.title);
                let mut job = LayoutJob::default();
                job.append(
                    &t,
                    0.0,
                    TextFormat { font_id: FontId::new(9.0 * k, family("Carlito", false, false).0), color: Color32::from_gray(90), ..Default::default() },
                );
                let g = cx.fonts.layout_job(job);
                let x = match align {
                    0 => margin_left,
                    1 => margin_left + (content_w - g.size().x) / 2.0,
                    _ => margin_left + content_w - g.size().x,
                };
                decos.push(Deco::Galley(pos2(x, yy - g.size().y / 2.0), g));
            }
        }
    }
    // any paragraph we failed to place gets an empty box at the end so indices stay valid
    let paras = paras
        .into_iter()
        .map(|p| {
            p.unwrap_or_else(|| {
                let g = cx.fonts.layout_job(LayoutJob::simple(String::new(), FontId::proportional(12.0 * k), Color32::BLACK, 100.0));
                ParaBox {
                    galley: g,
                    x: margin_left,
                    left: margin_left,
                    right: margin_left + content_w,
                    frags: vec![Frag { page: 0, top: margin_top, g0: 0.0, g1: 1.0 }],
                    label: None,
                    shading: None,
                }
            })
        })
        .collect();
    DocLayout { page_w, page_h, pages, paras, decos, images, k }
}

/// Row index, first char index of that row, for a char offset.
pub fn row_of(g: &Galley, ch: usize) -> (usize, usize) {
    let mut start = 0;
    for (i, r) in g.rows.iter().enumerate() {
        let n_ex = r.char_count_excluding_newline();
        let last = i + 1 == g.rows.len();
        if ch < start + n_ex || (ch == start + n_ex && (r.ends_with_newline || last)) || last {
            return (i, start);
        }
        start += r.char_count_including_newline();
    }
    (g.rows.len().saturating_sub(1), start)
}

/// The caret rectangle in galley coordinates (handles aligned rows correctly).
pub fn galley_caret(g: &Galley, ch: usize) -> Rect {
    if g.rows.is_empty() {
        return Rect::from_min_size(Pos2::ZERO, vec2(0.0, 12.0));
    }
    let (ri, start) = row_of(g, ch);
    let row = &g.rows[ri];
    let col = (ch - start).min(row.char_count_excluding_newline());
    let x = row.pos.x + row.x_offset(col);
    Rect::from_min_max(pos2(x, row.min_y()), pos2(x, row.max_y()))
}

impl DocLayout {
    fn frag_for_y(pb: &ParaBox, gy: f32) -> &Frag {
        pb.frags.iter().find(|f| gy >= f.g0 - 0.01 && gy < f.g1).unwrap_or_else(|| pb.frags.last().unwrap())
    }

    /// Caret rectangle in canvas coordinates.
    pub fn caret(&self, para: usize, ch: usize) -> Option<Rect> {
        let pb = self.paras.get(para)?;
        let r = galley_caret(&pb.galley, ch);
        let f = Self::frag_for_y(pb, r.center().y);
        Some(r.translate(vec2(pb.x, f.top - f.g0)))
    }

    /// The nearest paragraph position to a canvas point.
    pub fn hit(&self, pt: Pos2) -> (usize, usize) {
        let mut best = (f32::INFINITY, 0usize, 0usize);
        for (i, pb) in self.paras.iter().enumerate() {
            for (fi, f) in pb.frags.iter().enumerate() {
                let top = f.top;
                let bottom = f.top + (f.g1 - f.g0);
                let dy = if pt.y < top {
                    top - pt.y
                } else if pt.y > bottom {
                    pt.y - bottom
                } else {
                    0.0
                };
                let dx = if pt.x < pb.left {
                    pb.left - pt.x
                } else if pt.x > pb.right {
                    pt.x - pb.right
                } else {
                    0.0
                };
                let d = dy * 2.0 + dx;
                if d < best.0 {
                    best = (d, i, fi);
                }
            }
        }
        let (_, i, fi) = best;
        let Some(pb) = self.paras.get(i) else { return (0, 0) };
        let f = pb.frags[fi];
        let gy = (pt.y - f.top + f.g0).clamp(f.g0 + 0.5, f.g1 - 0.5);
        let c = pb.galley.cursor_from_pos(vec2(pt.x - pb.x, gy));
        (i, c.index)
    }

    /// Canvas rectangles covering characters `from..to` of a paragraph.
    pub fn range_rects(&self, para: usize, from: usize, to: usize) -> Vec<Rect> {
        let mut out = Vec::new();
        let Some(pb) = self.paras.get(para) else { return out };
        let mut start = 0;
        for row in &pb.galley.rows {
            let n = row.char_count_excluding_newline();
            let a = from.max(start);
            let b = to.min(start + n);
            let extends = to > start + n && from <= start + n;
            if a < b || (extends && a <= start + n) {
                let x0 = row.pos.x + row.x_offset(a - start);
                let x1 = if b > a { row.pos.x + row.x_offset(b - start) } else { x0 };
                let x1 = if extends { x1 + 4.0 } else { x1 };
                let r = Rect::from_min_max(pos2(x0, row.min_y()), pos2(x1.max(x0 + 1.0), row.max_y()));
                let f = Self::frag_for_y(pb, r.center().y);
                out.push(r.translate(vec2(pb.x, f.top - f.g0)));
            }
            start += row.char_count_including_newline();
        }
        out
    }

    pub fn page_of_y(&self, y: f32) -> usize {
        ((y / (self.page_h + GAP)).floor().max(0.0) as usize).min(self.pages.saturating_sub(1))
    }
}

/// Paints the given galley fragment-by-fragment, clipped to each fragment.
pub fn paint_para(painter: &egui::Painter, origin: egui::Vec2, pb: &ParaBox, k: f32) {
    for f in &pb.frags {
        let clip = Rect::from_min_max(pos2(-1e6, f.top), pos2(1e6, f.top + (f.g1 - f.g0))).translate(origin).expand2(vec2(0.0, 0.5));
        let p = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
        if let Some((col, bar)) = pb.shading {
            let r = Rect::from_min_max(pos2(pb.left, f.top - 2.0 * k), pos2(pb.right, f.top + (f.g1 - f.g0) + 2.0 * k)).translate(origin);
            if bar {
                painter.rect_filled(Rect::from_min_size(r.min + vec2(0.0, 2.0 * k), vec2(3.0 * k.max(0.7), r.height() - 4.0 * k)), 0.0, col);
            } else {
                painter.rect_filled(r, 0.0, col);
            }
        }
        p.galley(pos2(pb.x, f.top - f.g0) + origin, pb.galley.clone(), Color32::BLACK);
    }
    if let Some((g, pos)) = &pb.label {
        painter.galley(*pos + origin, g.clone(), Color32::BLACK);
    }
}
