//! Word documents (.docx).

use crate::model::*;
use affice_core::package::{Package, PackageWriter};
use affice_core::xml::{escape, Element};
use affice_core::{Color, Error, Result};
use std::collections::HashMap;

struct Ctx<'a> {
    pkg: &'a Package,
    rels: std::collections::BTreeMap<String, (String, String)>,
    styles: HashMap<String, ParaStyle>,
    /// numId → level → is bullet
    numbering: HashMap<String, HashMap<u8, bool>>,
    max_w: f32,
}

fn twips(v: Option<f64>) -> Option<f32> {
    v.map(|t| (t / 20.0) as f32)
}

fn highlight_color(name: &str) -> Option<Color> {
    Some(match name {
        "yellow" => Color::rgb(255, 255, 0),
        "green" => Color::rgb(0, 255, 0),
        "cyan" => Color::rgb(0, 255, 255),
        "magenta" => Color::rgb(255, 0, 255),
        "blue" => Color::rgb(0, 0, 255),
        "red" => Color::rgb(255, 0, 0),
        "darkBlue" => Color::rgb(0, 0, 139),
        "darkCyan" => Color::rgb(0, 139, 139),
        "darkGreen" => Color::rgb(0, 100, 0),
        "darkMagenta" => Color::rgb(128, 0, 128),
        "darkRed" => Color::rgb(139, 0, 0),
        "darkYellow" => Color::rgb(128, 128, 0),
        "darkGray" => Color::rgb(169, 169, 169),
        "lightGray" => Color::rgb(211, 211, 211),
        "black" => Color::BLACK,
        _ => return None,
    })
}

fn on(el: Option<&Element>) -> bool {
    match el {
        Some(e) => !matches!(e.attr("w:val"), Some("0") | Some("false") | Some("off")),
        None => false,
    }
}

fn read_rpr(rpr: Option<&Element>, f: &mut CharFmt) {
    let Some(r) = rpr else { return };
    if let Some(rs) = r.child("rStyle").and_then(|s| s.attr("w:val")) {
        let l = rs.to_ascii_lowercase();
        if l.contains("verbatim") || l.contains("code") || l.contains("htmlcode") {
            f.code = true;
            f.font = Some("Liberation Mono".into());
        } else if l == "strong" {
            f.bold = true;
        } else if l == "emphasis" {
            f.italic = true;
        }
    }
    if r.child("b").is_some() {
        f.bold = on(r.child("b"));
    }
    if r.child("i").is_some() {
        f.italic = on(r.child("i"));
    }
    if let Some(u) = r.child("u") {
        f.underline = u.attr("w:val").is_none_or(|v| v != "none");
    }
    if r.child("strike").is_some() || r.child("dstrike").is_some() {
        f.strike = on(r.child("strike")) || on(r.child("dstrike"));
    }
    if let Some(v) = r.child("vertAlign").and_then(|v| v.attr("w:val")) {
        f.script = match v {
            "superscript" => 1,
            "subscript" => -1,
            _ => 0,
        };
    }
    if let Some(c) = r.child("color").and_then(|c| c.attr("w:val")).filter(|v| *v != "auto").and_then(Color::parse) {
        f.color = Some(c).filter(|c| *c != Color::BLACK);
    }
    if let Some(sz) = r.child("sz").and_then(|s| s.attr_f32("w:val")) {
        f.size = Some(sz / 2.0);
    }
    if let Some(font) = r.child("rFonts").and_then(|x| x.attr("w:ascii").or(x.attr("w:hAnsi"))) {
        f.font = Some(super::html::map_font(font));
    }
    if let Some(h) = r.child("highlight").and_then(|h| h.attr("w:val")).and_then(highlight_color) {
        f.highlight = Some(h);
    } else if let Some(s) = r.child("shd").and_then(|s| s.attr("w:fill")).filter(|v| *v != "auto").and_then(Color::parse) {
        if s != Color::WHITE {
            f.highlight = Some(s);
        }
    }
}

fn read_ppr(ppr: Option<&Element>, p: &mut Paragraph, ctx: &Ctx) {
    let Some(pp) = ppr else { return };
    if let Some(s) = pp.child("pStyle").and_then(|s| s.attr("w:val")) {
        p.style = ctx.styles.get(s).copied().or_else(|| ParaStyle::from_name(s)).unwrap_or(ParaStyle::Normal);
        if s.to_ascii_lowercase().contains("listbullet") {
            p.list = Some(ListInfo { kind: ListKind::Bullet, level: 0 });
        } else if s.to_ascii_lowercase().contains("listnumber") {
            p.list = Some(ListInfo { kind: ListKind::Number, level: 0 });
        }
    }
    if let Some(j) = pp.child("jc").and_then(|j| j.attr("w:val")) {
        p.align = match j {
            "center" => Some(Align::Center),
            "right" | "end" => Some(Align::Right),
            "both" | "distribute" => Some(Align::Justify),
            "left" | "start" => Some(Align::Left),
            _ => None,
        };
    }
    if let Some(n) = pp.child("numPr") {
        let id = n.child("numId").and_then(|x| x.attr("w:val")).unwrap_or("0");
        let lvl = n.child("ilvl").and_then(|x| x.attr_f32("w:val")).unwrap_or(0.0) as u8;
        if id != "0" {
            let bullet = ctx.numbering.get(id).and_then(|m| m.get(&lvl)).copied().unwrap_or(true);
            p.list = Some(ListInfo { kind: if bullet { ListKind::Bullet } else { ListKind::Number }, level: lvl.min(8) });
        } else {
            p.list = None;
        }
    }
    if let Some(ind) = pp.child("ind") {
        let left = twips(ind.attr_f64("w:left").or(ind.attr_f64("w:start"))).unwrap_or(0.0);
        let hanging = twips(ind.attr_f64("w:hanging")).unwrap_or(0.0);
        let first = twips(ind.attr_f64("w:firstLine")).unwrap_or(0.0);
        if p.list.is_none() {
            p.indent = left;
            p.first_line = if hanging > 0.0 { -hanging } else { first };
        } else {
            // list indentation is implied by the level
            let implied = 36.0 * (p.list.unwrap().level as f32 + 1.0);
            p.indent = (left - implied).max(0.0).round();
        }
    }
    if let Some(sp) = pp.child("spacing") {
        p.space_before = twips(sp.attr_f64("w:before")).filter(|_| sp.attr("w:beforeAutospacing") != Some("1"));
        p.space_after = twips(sp.attr_f64("w:after")).filter(|_| sp.attr("w:afterAutospacing") != Some("1"));
        if let Some(l) = sp.attr_f64("w:line") {
            if sp.attr("w:lineRule").is_none_or(|r| r == "auto") {
                p.line_height = Some(((l / 240.0) as f32 * 100.0).round() / 100.0);
            }
        }
    }
    if let Some(c) = pp.child("shd").and_then(|s| s.attr("w:fill")).filter(|v| *v != "auto").and_then(Color::parse) {
        if c != Color::WHITE {
            p.shading = Some(c);
        }
    }
    if on(pp.child("pageBreakBefore")) {
        p.page_break_before = true;
    }
}

/// Text-level content collected from a paragraph, interleaved with breaks and images.
enum Piece {
    Text(String, CharFmt),
    LineBreak,
    PageBreak,
    Image(Image),
}

fn read_run(r: &Element, base: &CharFmt, ctx: &Ctx, out: &mut Vec<Piece>, field: &mut FieldState) {
    let mut f = base.clone();
    read_rpr(r.child("rPr"), &mut f);
    for c in r.elements() {
        match c.local() {
            "t" => {
                if field.in_result_skip {
                    continue;
                }
                out.push(Piece::Text(c.text(), f.clone()))
            }
            "tab" => out.push(Piece::Text("\t".into(), f.clone())),
            "noBreakHyphen" => out.push(Piece::Text("‑".into(), f.clone())),
            "sym" => {
                if let Some(ch) =
                    c.attr("w:char").and_then(|h| u32::from_str_radix(h, 16).ok()).and_then(|v| char::from_u32(if v >= 0xF000 { v - 0xF000 } else { v }))
                {
                    out.push(Piece::Text(ch.to_string(), f.clone()));
                }
            }
            "br" | "cr" => match c.attr("w:type") {
                Some("page") => out.push(Piece::PageBreak),
                _ => out.push(Piece::LineBreak),
            },
            "lastRenderedPageBreak" => {}
            "drawing" | "pict" | "object" => {
                if let Some(img) = read_drawing(c, ctx) {
                    out.push(Piece::Image(img));
                }
            }
            "fldChar" => match c.attr("w:fldCharType") {
                Some("begin") => {
                    field.instr.clear();
                    field.active = true;
                }
                Some("separate") => {
                    let ins = field.instr.trim().to_ascii_uppercase();
                    if ins.starts_with("PAGE") || ins.starts_with("NUMPAGES") {
                        out.push(Piece::Text(if ins.starts_with("PAGE") { "{PAGE}".into() } else { "{PAGES}".into() }, f.clone()));
                        field.in_result_skip = true;
                    }
                    field.active = false;
                }
                Some("end") => {
                    field.active = false;
                    field.in_result_skip = false;
                }
                _ => {}
            },
            "instrText" => {
                if field.active {
                    field.instr.push_str(&c.text());
                }
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct FieldState {
    active: bool,
    instr: String,
    in_result_skip: bool,
}

fn read_drawing(d: &Element, ctx: &Ctx) -> Option<Image> {
    let blip = d.find("blip");
    let rid = blip.and_then(|b| b.attr("r:embed")).or_else(|| d.find("imagedata").and_then(|i| i.attr("r:id")))?;
    let (_, target) = ctx.rels.get(rid)?;
    let data = ctx.pkg.get(target)?.to_vec();
    let mut img = Image::from_bytes(data, ctx.max_w);
    if let Some(ext) = d.find("extent") {
        if let (Some(cx), Some(cy)) = (ext.attr_f64("cx"), ext.attr_f64("cy")) {
            img.width = (cx / 12700.0) as f32;
            img.height = (cy / 12700.0) as f32;
        }
    }
    if let Some(dp) = d.find("docPr") {
        img.alt = dp.attr("descr").or(dp.attr("title")).unwrap_or("").to_string();
    }
    Some(img)
}

fn collect_inline(el: &Element, base: &CharFmt, ctx: &Ctx, out: &mut Vec<Piece>, field: &mut FieldState) {
    for c in el.elements() {
        match c.local() {
            "r" => read_run(c, base, ctx, out, field),
            "hyperlink" => {
                let mut f = base.clone();
                let link = c.attr("r:id").and_then(|id| ctx.rels.get(id)).map(|(_, t)| t.clone()).or_else(|| c.attr("w:anchor").map(|a| format!("#{a}")));
                f.link = link;
                collect_inline(c, &f, ctx, out, field);
            }
            "fldSimple" => {
                let instr = c.attr("w:instr").unwrap_or("").trim().to_ascii_uppercase();
                if instr.starts_with("PAGE") {
                    out.push(Piece::Text("{PAGE}".into(), base.clone()));
                } else if instr.starts_with("NUMPAGES") {
                    out.push(Piece::Text("{PAGES}".into(), base.clone()));
                } else {
                    collect_inline(c, base, ctx, out, field);
                }
            }
            "ins" | "smartTag" | "customXml" | "sdt" | "sdtContent" | "moveTo" => collect_inline(c, base, ctx, out, field),
            "oMath" | "oMathPara" => out.push(Piece::Text(c.text(), CharFmt { italic: true, ..base.clone() })),
            _ => {}
        }
    }
}

fn read_para(p: &Element, ctx: &Ctx, blocks: &mut Vec<Block>) {
    let mut para = Paragraph::default();
    read_ppr(p.child("pPr"), &mut para, ctx);
    let mut base = CharFmt::default();
    // paragraph mark run properties don't apply to text, but style defaults might
    let _ = &mut base;
    let mut pieces = Vec::new();
    collect_inline(p, &base, ctx, &mut pieces, &mut FieldState::default());
    let mut cur = para.clone();
    let mut started = false;
    for piece in pieces {
        match piece {
            Piece::Text(t, f) => {
                let n = cur.len();
                cur.insert(n, &t, &f);
                started = true;
            }
            Piece::LineBreak => {
                let next = Paragraph { page_break_before: false, ..cur.clone_format() };
                blocks.push(Block::Para(std::mem::replace(&mut cur, next)));
            }
            Piece::PageBreak => {
                if started || !cur.is_empty() {
                    let next = cur.clone_format();
                    blocks.push(Block::Para(std::mem::replace(&mut cur, Paragraph { page_break_before: false, ..next })));
                }
                cur.page_break_before = true;
                started = false;
            }
            Piece::Image(mut img) => {
                if !cur.is_empty() {
                    let next = Paragraph { page_break_before: false, ..cur.clone_format() };
                    blocks.push(Block::Para(std::mem::replace(&mut cur, next)));
                }
                img.align = cur.align.unwrap_or(Align::Left);
                blocks.push(Block::Image(img));
                started = false;
            }
        }
    }
    // drop the empty paragraph that merely held an image
    let held_image = matches!(blocks.last(), Some(Block::Image(_))) && cur.is_empty() && !started;
    if !held_image {
        blocks.push(Block::Para(cur));
    }
}

fn read_table(t: &Element, ctx: &Ctx) -> Table {
    let mut table = Table::new(0, 0);
    table.col_widths = t.child("tblGrid").map(|g| g.children_named("gridCol").filter_map(|c| twips(c.attr_f64("w:w"))).collect()).unwrap_or_default();
    if table.col_widths.iter().all(|w| *w <= 0.0) {
        table.col_widths.clear();
    }
    let borders = t.child("tblPr").and_then(|p| p.child("tblBorders"));
    let style = t.child("tblPr").and_then(|p| p.child("tblStyle")).and_then(|s| s.attr("w:val")).unwrap_or("");
    table.borders = borders.is_some_and(|b| b.elements().any(|e| e.attr("w:val").is_some_and(|v| v != "none" && v != "nil")))
        || style.contains("Grid")
        || style.contains("Table");
    // vertical merges: track the cell that started each column's merge
    let mut vstart: HashMap<usize, (usize, usize)> = HashMap::new();
    for (ri, tr) in t.children_named("tr").enumerate() {
        if ri == 0 {
            table.header = tr.child("trPr").is_some_and(|p| p.child("tblHeader").is_some());
        }
        let mut row = Vec::new();
        for tc in tr.children_named("tc") {
            let pr = tc.child("tcPr");
            let span = pr.and_then(|p| p.child("gridSpan")).and_then(|g| g.attr_f32("w:val")).unwrap_or(1.0).max(1.0) as u32;
            let vmerge = pr.and_then(|p| p.child("vMerge")).map(|v| v.attr("w:val").unwrap_or("continue").to_string());
            let fill = pr.and_then(|p| p.child("shd")).and_then(|s| s.attr("w:fill")).filter(|v| *v != "auto").and_then(Color::parse);
            let mut blocks = Vec::new();
            for c in tc.elements() {
                match c.local() {
                    "p" => read_para(c, ctx, &mut blocks),
                    "tbl" => {
                        let inner = read_table(c, ctx);
                        for r in inner.rows {
                            blocks.push(Block::Para(Paragraph::new(
                                &r.iter().map(|c| c.paras.iter().map(|p| p.text()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\t"),
                            )));
                        }
                    }
                    _ => {}
                }
            }
            let paras: Vec<Paragraph> = blocks.into_iter().filter_map(|b| if let Block::Para(p) = b { Some(p) } else { None }).collect();
            let col = row.len();
            let mut cell =
                TableCell { paras: if paras.is_empty() { vec![Paragraph::default()] } else { paras }, fill, colspan: span, rowspan: 1, merged: false };
            match vmerge.as_deref() {
                Some("restart") => {
                    vstart.insert(col, (ri, col));
                }
                Some(_) => {
                    if let Some(&(sr, sc)) = vstart.get(&col) {
                        if let Some(start) = table.rows.get_mut(sr).and_then(|r| r.get_mut(sc)) {
                            start.rowspan += 1;
                        }
                        cell = TableCell { merged: true, ..Default::default() };
                    }
                }
                None => {
                    vstart.remove(&col);
                }
            }
            row.push(cell);
            for _ in 1..span {
                row.push(TableCell { merged: true, ..Default::default() });
            }
        }
        table.rows.push(row);
    }
    table.normalize();
    table
}

fn read_body(body: &Element, ctx: &Ctx, blocks: &mut Vec<Block>) {
    for c in body.elements() {
        match c.local() {
            "p" => read_para(c, ctx, blocks),
            "tbl" => blocks.push(Block::Table(read_table(c, ctx))),
            "sdt" => {
                if let Some(content) = c.child("sdtContent") {
                    read_body(content, ctx, blocks);
                }
            }
            "customXml" => read_body(c, ctx, blocks),
            _ => {}
        }
    }
}

fn header_footer(pkg: &Package, part: &str, ctx: &Ctx) -> HeaderFooter {
    let Ok(x) = pkg.xml(part) else { return HeaderFooter::default() };
    let sub = Ctx { pkg, rels: pkg.rels(part), styles: ctx.styles.clone(), numbering: HashMap::new(), max_w: ctx.max_w };
    let mut blocks = Vec::new();
    read_body(&x, &sub, &mut blocks);
    let lines: Vec<Paragraph> = blocks.into_iter().filter_map(|b| if let Block::Para(p) = b { Some(p) } else { None }).filter(|p| !p.is_empty()).collect();
    let mut hf = HeaderFooter::default();
    for p in lines {
        let text = p.text();
        let parts: Vec<&str> = text.split('\t').collect();
        match (parts.len(), p.align) {
            (3.., _) => {
                hf.left = parts[0].trim().into();
                hf.center = parts[1].trim().into();
                hf.right = parts[2..].join(" ").trim().into();
            }
            (2, _) => {
                hf.left = parts[0].trim().into();
                hf.right = parts[1].trim().into();
            }
            (_, Some(Align::Center)) => hf.center = text.trim().into(),
            (_, Some(Align::Right)) => hf.right = text.trim().into(),
            _ => {
                if hf.left.is_empty() {
                    hf.left = text.trim().into()
                } else {
                    hf.left.push_str(&format!(" {}", text.trim()))
                }
            }
        }
    }
    hf
}

pub fn read(bytes: &[u8]) -> Result<Document> {
    let pkg = Package::open(bytes)?;
    let root_rels = pkg.rels("");
    let main = root_rels
        .values()
        .find(|(t, _)| t.ends_with("/officeDocument"))
        .map(|(_, t)| t.trim_start_matches('/').to_string())
        .unwrap_or_else(|| "word/document.xml".into());
    let x = pkg.xml(&main)?;
    let body = x.child("body").ok_or_else(|| Error::Format("document has no body".into()))?;
    let rels = pkg.rels(&main);

    let find_part = |suffix: &str| rels.values().find(|(t, _)| t.ends_with(suffix)).map(|(_, target)| target.clone());

    let mut styles = HashMap::new();
    if let Some(sp) = find_part("/styles") {
        if let Ok(sx) = pkg.xml(&sp) {
            let mut based: HashMap<String, String> = HashMap::new();
            for s in sx.children_named("style") {
                let Some(id) = s.attr("w:styleId") else { continue };
                let name = s.child("name").and_then(|n| n.attr("w:val")).unwrap_or(id);
                if let Some(ps) = ParaStyle::from_name(name).or_else(|| ParaStyle::from_name(id)) {
                    styles.insert(id.to_string(), ps);
                } else if let Some(b) = s.child("basedOn").and_then(|b| b.attr("w:val")) {
                    based.insert(id.to_string(), b.to_string());
                }
            }
            for (id, mut b) in based.clone() {
                for _ in 0..8 {
                    if let Some(ps) = styles.get(&b) {
                        styles.insert(id.clone(), *ps);
                        break;
                    }
                    match based.get(&b) {
                        Some(n) => b = n.clone(),
                        None => break,
                    }
                }
            }
        }
    }
    let mut numbering = HashMap::new();
    if let Some(np) = find_part("/numbering") {
        if let Ok(nx) = pkg.xml(&np) {
            let mut abs: HashMap<String, HashMap<u8, bool>> = HashMap::new();
            for a in nx.children_named("abstractNum") {
                let mut lv = HashMap::new();
                for l in a.children_named("lvl") {
                    let i = l.attr_f32("w:ilvl").unwrap_or(0.0) as u8;
                    let fmt = l.child("numFmt").and_then(|f| f.attr("w:val")).unwrap_or("bullet");
                    lv.insert(i, fmt == "bullet" || fmt == "none");
                }
                abs.insert(a.attr("w:abstractNumId").unwrap_or("").to_string(), lv);
            }
            for n in nx.children_named("num") {
                if let (Some(id), Some(a)) = (n.attr("w:numId"), n.child("abstractNumId").and_then(|a| a.attr("w:val"))) {
                    numbering.insert(id.to_string(), abs.get(a).cloned().unwrap_or_default());
                }
            }
        }
    }
    let mut doc = Document { blocks: vec![], ..Default::default() };
    if let Some(sect) = body.child("sectPr") {
        if let Some(sz) = sect.child("pgSz") {
            let w = sz.attr_f64("w:w").unwrap_or(12240.0) as f32 / 1440.0;
            let h = sz.attr_f64("w:h").unwrap_or(15840.0) as f32 / 1440.0;
            let landscape = sz.attr("w:orient") == Some("landscape") || w > h;
            let (pw, ph) = if landscape { (h, w) } else { (w, h) };
            let id = PAPER_SIZES.iter().find(|p| (p.width - pw).abs() < 0.05 && (p.height - ph).abs() < 0.05).map(|p| p.id).unwrap_or("custom");
            doc.settings.page = PageSetup { size: id.into(), width: pw, height: ph, landscape, margins: doc.settings.page.margins };
        }
        if let Some(m) = sect.child("pgMar") {
            let g = |k: &str, d: f32| m.attr_f64(k).map(|v| v as f32 / 1440.0).unwrap_or(d);
            doc.settings.page.margins =
                Margins { top: g("w:top", 1.0).abs(), right: g("w:right", 1.0), bottom: g("w:bottom", 1.0).abs(), left: g("w:left", 1.0) };
        }
        doc.settings.different_first_page = sect.child("titlePg").is_some_and(|t| on(Some(t)));
    }
    let ctx = Ctx { pkg: &pkg, rels: rels.clone(), styles, numbering, max_w: doc.settings.page.content_width_pt() };
    if let Some(sect) = body.child("sectPr") {
        for (kind, slot) in [("headerReference", 0), ("footerReference", 1)] {
            let r = sect.children_named(kind).find(|h| h.attr("w:type").is_none_or(|t| t == "default"));
            if let Some((_, target)) = r.and_then(|r| r.attr("r:id")).and_then(|id| ctx.rels.get(id)) {
                let hf = header_footer(&pkg, &target.clone(), &ctx);
                if slot == 0 {
                    doc.settings.header = hf;
                } else {
                    doc.settings.footer = hf;
                }
            }
        }
    }
    read_body(body, &ctx, &mut doc.blocks);
    // a page-break-only paragraph followed by content → use PageBreak blocks for clarity
    if let Some(cp) = find_part("/comments") {
        if let Ok(cx) = pkg.xml(&cp) {
            for c in cx.children_named("comment") {
                doc.comments.push(Comment {
                    author: c.attr("w:author").unwrap_or("").into(),
                    date: c.attr("w:date").unwrap_or("").into(),
                    text: c.children_named("p").map(|p| p.text()).collect::<Vec<_>>().join("\n"),
                    quote: String::new(),
                    resolved: false,
                });
            }
        }
    }
    if let Ok(core) = pkg.xml("docProps/core.xml") {
        doc.settings.title = core.child("title").map(|t| t.text()).unwrap_or_default();
        doc.settings.author = core.child("creator").map(|t| t.text()).unwrap_or_default();
        doc.settings.subject = core.child("subject").map(|t| t.text()).unwrap_or_default();
        doc.settings.keywords = core.child("keywords").map(|t| t.text()).unwrap_or_default();
    }
    doc.ensure_editable();
    Ok(doc)
}

// ------------------------------------------------------------------ writing

fn tw(pt: f32) -> i64 {
    (pt * 20.0).round() as i64
}

fn rpr_xml(f: &CharFmt) -> String {
    let mut s = String::new();
    if let Some(font) = &f.font {
        let e = escape(font);
        s.push_str(&format!("<w:rFonts w:ascii=\"{e}\" w:hAnsi=\"{e}\" w:cs=\"{e}\"/>"));
    }
    if f.bold {
        s.push_str("<w:b/>");
    }
    if f.italic {
        s.push_str("<w:i/>");
    }
    if f.strike {
        s.push_str("<w:strike/>");
    }
    if let Some(c) = f.color {
        s.push_str(&format!("<w:color w:val=\"{}\"/>", c.hex6().trim_start_matches('#').to_uppercase()));
    } else if f.link.is_some() {
        s.push_str("<w:color w:val=\"0563C1\"/>");
    }
    if let Some(sz) = f.size {
        s.push_str(&format!("<w:sz w:val=\"{}\"/><w:szCs w:val=\"{0}\"/>", (sz * 2.0).round() as i64));
    }
    if let Some(h) = f.highlight {
        s.push_str(&format!("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>", h.hex6().trim_start_matches('#').to_uppercase()));
    }
    if f.underline || f.link.is_some() {
        s.push_str("<w:u w:val=\"single\"/>");
    }
    if f.script != 0 {
        s.push_str(&format!("<w:vertAlign w:val=\"{}\"/>", if f.script > 0 { "superscript" } else { "subscript" }));
    }
    if s.is_empty() {
        s
    } else {
        format!("<w:rPr>{s}</w:rPr>")
    }
}

fn text_runs(text: &str, rpr: &str) -> String {
    let mut out = String::new();
    // fields in header/footer text
    let mut rest = text;
    while !rest.is_empty() {
        let next_field = ["{PAGE}", "{PAGES}"].iter().filter_map(|f| rest.find(f).map(|i| (i, *f))).min_by_key(|x| x.0);
        let (chunk, field) = match next_field {
            Some((i, f)) => (&rest[..i], Some(f)),
            None => (rest, None),
        };
        for (k, part) in chunk.split('\t').enumerate() {
            if k > 0 {
                out.push_str(&format!("<w:r>{rpr}<w:tab/></w:r>"));
            }
            if !part.is_empty() {
                out.push_str(&format!("<w:r>{rpr}<w:t xml:space=\"preserve\">{}</w:t></w:r>", escape(part)));
            }
        }
        match field {
            Some(f) => {
                let instr = if f == "{PAGE}" { "PAGE" } else { "NUMPAGES" };
                out.push_str(&format!("<w:fldSimple w:instr=\" {instr} \"><w:r>{rpr}<w:t>1</w:t></w:r></w:fldSimple>"));
                rest = &rest[chunk.len() + f.len()..];
            }
            None => break,
        }
    }
    out
}

struct Writer {
    rels: Vec<(String, String, String, bool)>, // id, type, target, external
    media: Vec<(String, Vec<u8>)>,
    links: HashMap<String, String>,
    num_ids: Vec<(u32, ListKind)>, // numId → kind
}

impl Writer {
    fn rel(&mut self, ty: &str, target: &str, external: bool) -> String {
        let id = format!("rId{}", self.rels.len() + 10);
        self.rels.push((id.clone(), ty.into(), target.into(), external));
        id
    }
    fn link(&mut self, url: &str) -> String {
        if let Some(id) = self.links.get(url) {
            return id.clone();
        }
        let id = self.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink", url, true);
        self.links.insert(url.into(), id.clone());
        id
    }
    fn runs(&mut self, runs: &[Run]) -> String {
        let mut out = String::new();
        for r in runs {
            let rpr = rpr_xml(&r.fmt);
            let body = text_runs(&r.text, &rpr);
            match &r.fmt.link {
                Some(l) if l.starts_with('#') => out.push_str(&format!("<w:hyperlink w:anchor=\"{}\">{body}</w:hyperlink>", escape(&l[1..]))),
                Some(l) => {
                    let id = self.link(l);
                    out.push_str(&format!("<w:hyperlink r:id=\"{id}\">{body}</w:hyperlink>"));
                }
                None => out.push_str(&body),
            }
        }
        out
    }
    fn para(&mut self, p: &Paragraph, num_id: Option<u32>) -> String {
        let mut ppr = String::new();
        if p.style != ParaStyle::Normal {
            ppr.push_str(&format!("<w:pStyle w:val=\"{}\"/>", p.style.docx_id()));
        }
        if p.page_break_before {
            ppr.push_str("<w:pageBreakBefore/>");
        }
        if let (Some(l), Some(id)) = (p.list, num_id) {
            ppr.push_str(&format!("<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{id}\"/></w:numPr>", l.level));
        }
        if let Some(s) = p.shading {
            ppr.push_str(&format!("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>", s.hex6().trim_start_matches('#').to_uppercase()));
        }
        if p.space_before.is_some() || p.space_after.is_some() || p.line_height.is_some() {
            let mut a = String::new();
            if let Some(b) = p.space_before {
                a.push_str(&format!(" w:before=\"{}\"", tw(b)));
            }
            if let Some(b) = p.space_after {
                a.push_str(&format!(" w:after=\"{}\"", tw(b)));
            }
            if let Some(l) = p.line_height {
                a.push_str(&format!(" w:line=\"{}\" w:lineRule=\"auto\"", (l * 240.0).round() as i64));
            }
            ppr.push_str(&format!("<w:spacing{a}/>"));
        }
        if p.list.is_some() {
            if p.indent != 0.0 {
                let l = 36.0 * (p.list.unwrap().level as f32 + 1.0) + p.indent;
                ppr.push_str(&format!("<w:ind w:left=\"{}\" w:hanging=\"360\"/>", tw(l)));
            }
        } else if p.indent != 0.0 || p.first_line != 0.0 {
            let fl = if p.first_line < 0.0 {
                format!(" w:hanging=\"{}\"", tw(-p.first_line))
            } else if p.first_line > 0.0 {
                format!(" w:firstLine=\"{}\"", tw(p.first_line))
            } else {
                String::new()
            };
            ppr.push_str(&format!("<w:ind w:left=\"{}\"{fl}/>", tw(p.indent)));
        }
        if let Some(a) = p.align {
            ppr.push_str(&format!(
                "<w:jc w:val=\"{}\"/>",
                match a {
                    Align::Left => "left",
                    Align::Center => "center",
                    Align::Right => "right",
                    Align::Justify => "both",
                }
            ));
        }
        let mut runs = self.runs(&p.runs);
        if let Some(c) = p.checked {
            runs.insert_str(0, &format!("<w:r><w:t xml:space=\"preserve\">{} </w:t></w:r>", if c { "☒" } else { "☐" }));
        }
        format!("<w:p>{}{runs}</w:p>", if ppr.is_empty() { String::new() } else { format!("<w:pPr>{ppr}</w:pPr>") })
    }
    fn image(&mut self, img: &Image, idx: usize) -> String {
        let ext = affice_core::package::image_ext(img.mime());
        let name = format!("image{}.{ext}", self.media.len() + 1);
        self.media.push((name.clone(), img.data.clone()));
        let id = self.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/image", &format!("media/{name}"), false);
        let cx = (img.width as f64 * 12700.0).round() as i64;
        let cy = (img.height as f64 * 12700.0).round() as i64;
        let jc = match img.align {
            Align::Center => "<w:pPr><w:jc w:val=\"center\"/></w:pPr>",
            Align::Right => "<w:pPr><w:jc w:val=\"right\"/></w:pPr>",
            _ => "",
        };
        let alt = escape(&img.alt);
        format!(
            "<w:p>{jc}<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{n}\" name=\"Picture {n}\" descr=\"{alt}\"/><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{n}\" name=\"{name}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"{id}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>",
            n = idx + 1
        )
    }
    fn table(&mut self, t: &Table, content_w: f32) -> String {
        let cols = t.cols().max(1);
        let widths: Vec<f32> = if t.col_widths.len() == cols { t.col_widths.clone() } else { vec![content_w / cols as f32; cols] };
        let mut s = String::from("<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/>");
        if t.borders {
            s.push_str("<w:tblBorders>");
            for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
                s.push_str(&format!("<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"999999\"/>"));
            }
            s.push_str("</w:tblBorders>");
        }
        s.push_str("<w:tblCellMar><w:left w:w=\"108\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr><w:tblGrid>");
        for w in &widths {
            s.push_str(&format!("<w:gridCol w:w=\"{}\"/>", tw(*w)));
        }
        s.push_str("</w:tblGrid>");
        // which cells are covered vertically
        let mut vcover: HashMap<(usize, usize), bool> = HashMap::new();
        for (ri, row) in t.rows.iter().enumerate() {
            for (ci, c) in row.iter().enumerate() {
                if !c.merged && c.rowspan > 1 {
                    for k in 1..c.rowspan as usize {
                        vcover.insert((ri + k, ci), true);
                    }
                }
            }
        }
        for (ri, row) in t.rows.iter().enumerate() {
            s.push_str("<w:tr>");
            if t.header && ri == 0 {
                s.push_str("<w:trPr><w:tblHeader/></w:trPr>");
            }
            let mut ci = 0;
            while ci < row.len() {
                let c = &row[ci];
                let covered_v = vcover.contains_key(&(ri, ci));
                if c.merged && !covered_v {
                    ci += 1;
                    continue;
                }
                let span = if covered_v {
                    t.rows.iter().take(ri).rev().find_map(|r| r.get(ci).filter(|c| !c.merged).map(|c| c.colspan)).unwrap_or(1)
                } else {
                    c.colspan
                };
                let w: f32 = widths.iter().skip(ci).take(span as usize).sum();
                let mut pr = format!("<w:tcW w:w=\"{}\" w:type=\"dxa\"/>", tw(w));
                if span > 1 {
                    pr.push_str(&format!("<w:gridSpan w:val=\"{span}\"/>"));
                }
                if covered_v {
                    pr.push_str("<w:vMerge/>");
                } else if c.rowspan > 1 {
                    pr.push_str("<w:vMerge w:val=\"restart\"/>");
                }
                if let Some(f) = c.fill {
                    pr.push_str(&format!("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>", f.hex6().trim_start_matches('#').to_uppercase()));
                }
                s.push_str(&format!("<w:tc><w:tcPr>{pr}</w:tcPr>"));
                if covered_v {
                    s.push_str("<w:p/>");
                } else {
                    for p in &c.paras {
                        let mut p = p.clone();
                        if t.header && ri == 0 {
                            for r in &mut p.runs {
                                r.fmt.bold = true;
                            }
                        }
                        p.list = None;
                        let x = self.para(&p, None);
                        s.push_str(&x);
                    }
                }
                s.push_str("</w:tc>");
                ci += span as usize;
            }
            s.push_str("</w:tr>");
        }
        s.push_str("</w:tbl>");
        s
    }
}

fn hf_xml(tag: &str, hf: &HeaderFooter, w: f32) -> String {
    let rpr = "<w:rPr><w:sz w:val=\"18\"/><w:color w:val=\"595959\"/></w:rPr>";
    let text = format!("{}\t{}\t{}", hf.left, hf.center, hf.right);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:{tag} xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><w:p><w:pPr><w:tabs><w:tab w:val=\"center\" w:pos=\"{}\"/><w:tab w:val=\"right\" w:pos=\"{}\"/></w:tabs><w:spacing w:after=\"0\"/></w:pPr>{}</w:p></w:{tag}>",
        tw(w / 2.0),
        tw(w),
        text_runs(&text, rpr)
    )
}

fn styles_xml(set: StyleSet) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">",
    );
    let normal = set.def(ParaStyle::Normal);
    s.push_str(&format!(
        "<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"{f}\" w:hAnsi=\"{f}\" w:eastAsia=\"{f}\" w:cs=\"{f}\"/><w:sz w:val=\"{sz}\"/><w:szCs w:val=\"{sz}\"/><w:lang w:val=\"en-US\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"{a}\" w:line=\"{l}\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>",
        f = escape(&normal.font),
        sz = (normal.size * 2.0) as i64,
        a = tw(normal.after),
        l = (normal.line * 240.0) as i64
    ));
    for ps in ParaStyle::ALL {
        let d = set.def(ps);
        let id = ps.docx_id();
        let name = match ps {
            ParaStyle::Normal => "Normal".to_string(),
            ParaStyle::Title => "Title".into(),
            ParaStyle::Subtitle => "Subtitle".into(),
            ParaStyle::Quote => "Quote".into(),
            ParaStyle::Code => "Code".into(),
            h => format!("heading {}", h.heading_level().unwrap()),
        };
        s.push_str(&format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"{id}\"{}><w:name w:val=\"{name}\"/>",
            if ps == ParaStyle::Normal { " w:default=\"1\"" } else { "" }
        ));
        if ps != ParaStyle::Normal {
            s.push_str("<w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/>");
        }
        let mut ppr =
            format!("<w:spacing w:before=\"{}\" w:after=\"{}\" w:line=\"{}\" w:lineRule=\"auto\"/>", tw(d.before), tw(d.after), (d.line * 240.0) as i64);
        if ps.heading_level().is_some() || ps == ParaStyle::Title {
            ppr.insert_str(0, "<w:keepNext/>");
            if let Some(l) = ps.heading_level() {
                ppr.push_str(&format!("<w:outlineLvl w:val=\"{}\"/>", l - 1));
            }
        }
        if d.align == Align::Center {
            ppr.push_str("<w:jc w:val=\"center\"/>");
        }
        if ps == ParaStyle::Quote {
            ppr.push_str("<w:ind w:left=\"720\" w:right=\"720\"/>");
        }
        s.push_str(&format!("<w:pPr>{ppr}</w:pPr>"));
        let mut rpr = format!("<w:rFonts w:ascii=\"{f}\" w:hAnsi=\"{f}\" w:cs=\"{f}\"/>", f = escape(&d.font));
        if d.bold {
            rpr.push_str("<w:b/>");
        }
        if d.italic {
            rpr.push_str("<w:i/>");
        }
        rpr.push_str(&format!(
            "<w:color w:val=\"{}\"/><w:sz w:val=\"{}\"/><w:szCs w:val=\"{1}\"/>",
            d.color.hex6().trim_start_matches('#').to_uppercase(),
            (d.size * 2.0).round() as i64
        ));
        s.push_str(&format!("<w:rPr>{rpr}</w:rPr></w:style>"));
    }
    s.push_str("<w:style w:type=\"table\" w:default=\"1\" w:styleId=\"TableNormal\"><w:name w:val=\"Normal Table\"/><w:tblPr><w:tblInd w:w=\"0\" w:type=\"dxa\"/><w:tblCellMar><w:top w:w=\"0\" w:type=\"dxa\"/><w:left w:w=\"108\" w:type=\"dxa\"/><w:bottom w:w=\"0\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style>");
    s.push_str("<w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/><w:rPr><w:color w:val=\"0563C1\"/><w:u w:val=\"single\"/></w:rPr></w:style>");
    s.push_str("</w:styles>");
    s
}

fn numbering_xml(nums: &[(u32, ListKind)]) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:numbering xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">",
    );
    for (aid, kind) in [(0, ListKind::Bullet), (1, ListKind::Number)] {
        s.push_str(&format!("<w:abstractNum w:abstractNumId=\"{aid}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>"));
        for l in 0..9 {
            let (fmt, text) = match kind {
                ListKind::Bullet => ("bullet", ["•", "◦", "▪"][l % 3].to_string()),
                ListKind::Number => (["decimal", "lowerLetter", "lowerRoman"][l % 3], format!("%{}.", l + 1)),
            };
            let font = if kind == ListKind::Bullet { "<w:rPr><w:rFonts w:ascii=\"Carlito\" w:hAnsi=\"Carlito\"/></w:rPr>" } else { "" };
            s.push_str(&format!(
                "<w:lvl w:ilvl=\"{l}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{fmt}\"/><w:lvlText w:val=\"{text}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr>{font}</w:lvl>",
                720 * (l + 1)
            ));
        }
        s.push_str("</w:abstractNum>");
    }
    for (id, kind) in nums {
        let aid = if *kind == ListKind::Bullet { 0 } else { 1 };
        s.push_str(&format!("<w:num w:numId=\"{id}\"><w:abstractNumId w:val=\"{aid}\"/>"));
        if *kind == ListKind::Number {
            s.push_str("<w:lvlOverride w:ilvl=\"0\"><w:startOverride w:val=\"1\"/></w:lvlOverride>");
        }
        s.push_str("</w:num>");
    }
    s.push_str("</w:numbering>");
    s
}

pub fn write(doc: &Document) -> Result<Vec<u8>> {
    let mut w = Writer { rels: vec![], media: vec![], links: HashMap::new(), num_ids: vec![] };
    let content_w = doc.settings.page.content_width_pt();
    let mut body = String::new();
    let nums = doc.list_numbers();
    let mut cur_num: Option<u32> = None;
    let mut cur_kind: Option<ListKind> = None;
    let mut img_idx = 0;
    for (i, b) in doc.blocks.iter().enumerate() {
        match b {
            Block::Para(p) => {
                // a new numbered list (numbering restarted) gets its own numId
                let num_id = p.list.map(|l| {
                    let restart = l.level == 0 && (nums[i].as_deref() == Some("1.") || cur_kind != Some(l.kind) && l.kind == ListKind::Bullet);
                    if cur_num.is_none() || restart && cur_kind != Some(l.kind) || restart && l.kind == ListKind::Number {
                        let id = w.num_ids.len() as u32 + 1;
                        w.num_ids.push((id, l.kind));
                        cur_num = Some(id);
                        cur_kind = Some(l.kind);
                    }
                    cur_num.unwrap()
                });
                if p.list.is_none() && !p.is_empty() {
                    cur_num = None;
                    cur_kind = None;
                }
                let x = w.para(p, num_id);
                body.push_str(&x);
            }
            Block::Table(t) => {
                let x = w.table(t, content_w);
                body.push_str(&x);
                cur_num = None;
            }
            Block::Image(img) => {
                let x = w.image(img, img_idx);
                img_idx += 1;
                body.push_str(&x);
            }
            Block::PageBreak => body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>"),
            Block::Rule => body.push_str("<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"A6A6A6\"/></w:pBdr></w:pPr></w:p>"),
        }
    }
    let st = &doc.settings;
    let (pw, ph) = st.page.dims_pt();
    let m = st.page.margins;
    let mut refs = String::new();
    let mut extra_parts: Vec<(String, String)> = Vec::new();
    if !st.header.is_empty() {
        let id = w.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/header", "header1.xml", false);
        refs.push_str(&format!("<w:headerReference w:type=\"default\" r:id=\"{id}\"/>"));
        extra_parts.push(("word/header1.xml".into(), hf_xml("hdr", &st.header, content_w)));
    }
    if !st.footer.is_empty() {
        let id = w.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer", "footer1.xml", false);
        refs.push_str(&format!("<w:footerReference w:type=\"default\" r:id=\"{id}\"/>"));
        extra_parts.push(("word/footer1.xml".into(), hf_xml("ftr", &st.footer, content_w)));
    }
    let sect = format!(
        "<w:sectPr>{refs}<w:pgSz w:w=\"{}\" w:h=\"{}\"{}/><w:pgMar w:top=\"{}\" w:right=\"{}\" w:bottom=\"{}\" w:left=\"{}\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/>{}</w:sectPr>",
        tw(pw),
        tw(ph),
        if st.page.landscape { " w:orient=\"landscape\"" } else { "" },
        (m.top * 1440.0) as i64,
        (m.right * 1440.0) as i64,
        (m.bottom * 1440.0) as i64,
        (m.left * 1440.0) as i64,
        if st.different_first_page { "<w:titlePg/>" } else { "" }
    );
    let bg = st.page_color.map(|c| format!("<w:background w:color=\"{}\"/>", c.hex6().trim_start_matches('#').to_uppercase())).unwrap_or_default();
    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">{bg}<w:body>{body}{sect}</w:body></w:document>"
    );
    let mut pkg = PackageWriter::new();
    let mut ct = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/><Default Extension=\"jpg\" ContentType=\"image/jpeg\"/><Default Extension=\"gif\" ContentType=\"image/gif\"/><Default Extension=\"bmp\" ContentType=\"image/bmp\"/><Default Extension=\"svg\" ContentType=\"image/svg+xml\"/><Default Extension=\"webp\" ContentType=\"image/webp\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/><Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/><Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/><Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>");
    for (name, _) in &extra_parts {
        let kind = if name.contains("header") { "header" } else { "footer" };
        ct.push_str(&format!("<Override PartName=\"/{name}\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml\"/>"));
    }
    ct.push_str("</Types>");
    pkg.add("[Content_Types].xml", ct.as_bytes())?;
    pkg.add("_rels/.rels", b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/><Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/></Relationships>")?;
    let mut rels = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering\" Target=\"numbering.xml\"/>");
    for (id, ty, target, ext) in &w.rels {
        rels.push_str(&format!(
            "<Relationship Id=\"{id}\" Type=\"{ty}\" Target=\"{}\"{}/>",
            escape(target),
            if *ext { " TargetMode=\"External\"" } else { "" }
        ));
    }
    rels.push_str("</Relationships>");
    pkg.add("word/_rels/document.xml.rels", rels.as_bytes())?;
    pkg.add("word/document.xml", document.as_bytes())?;
    pkg.add("word/styles.xml", styles_xml(st.style_set).as_bytes())?;
    pkg.add("word/numbering.xml", numbering_xml(&w.num_ids).as_bytes())?;
    for (name, x) in &extra_parts {
        pkg.add(name, x.as_bytes())?;
    }
    for (name, data) in &w.media {
        pkg.add_stored(&format!("word/media/{name}"), data)?;
    }
    pkg.add(
        "docProps/core.xml",
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:title>{}</dc:title><dc:creator>{}</dc:creator><dc:subject>{}</dc:subject><cp:keywords>{}</cp:keywords></cp:coreProperties>",
            escape(&st.title),
            escape(&st.author),
            escape(&st.subject),
            escape(&st.keywords)
        )
        .as_bytes(),
    )?;
    pkg.add("docProps/app.xml", b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>Affice</Application></Properties>")?;
    pkg.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let mut d = super::super::markdown::read(
            "# Heading\n\nPlain **bold** *it* [link](https://example.com)\n\n- a\n  - b\n\n1. x\n2. y\n\n| H1 | H2 |\n| --- | --- |\n| 1 | 2 |\n",
        );
        d.settings.title = "My doc".into();
        d.settings.footer.center = "Page {PAGE} of {PAGES}".into();
        let png = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 0, 40, 0, 0, 0, 20, 8, 2, 0, 0, 0];
        d.blocks.push(Block::Image(Image::from_bytes(png, 400.0)));
        d.blocks.push(Block::Para(Paragraph::new("after")));
        let bytes = write(&d).unwrap();
        let back = read(&bytes).unwrap();
        assert_eq!(back.settings.title, "My doc");
        assert_eq!(back.settings.footer.center, "Page {PAGE} of {PAGES}");
        assert_eq!(back.blocks[0].para().unwrap().style, ParaStyle::H1);
        let p = back.blocks[1].para().unwrap();
        assert!(p.runs.iter().any(|r| r.fmt.bold && r.text == "bold"));
        assert!(p.runs.iter().any(|r| r.fmt.link.as_deref() == Some("https://example.com")));
        assert_eq!(back.blocks[3].para().unwrap().list, Some(ListInfo { kind: ListKind::Bullet, level: 1 }));
        assert_eq!(back.blocks[4].para().unwrap().list.unwrap().kind, ListKind::Number);
        assert!(matches!(&back.blocks[6], Block::Table(t) if t.rows.len() == 2));
        assert!(matches!(&back.blocks[8], Block::Image(i) if (i.width - 30.0).abs() < 0.1));
        assert_eq!(back.blocks[9].para().unwrap().text(), "after");
    }
}
