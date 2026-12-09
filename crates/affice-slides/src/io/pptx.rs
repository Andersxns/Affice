//! PowerPoint presentations (.pptx).

use crate::model::Element as El;
use crate::model::*;
use affice_core::package::{Package, PackageWriter};
use affice_core::xml::{escape, Element as X};
use affice_core::{Color, Error, Result};
use std::collections::{BTreeMap, HashMap};

const EMU: f32 = 9525.0;

fn emu(v: Option<f64>) -> f32 {
    v.map(|x| x as f32 / EMU).unwrap_or(0.0)
}

// ------------------------------------------------------------------ colours

struct ThemeCtx {
    theme: Theme,
}

fn paint_of(el: &X, tc: &ThemeCtx) -> Option<Paint> {
    for c in el.elements() {
        let (base, slot): (Option<Color>, Option<ThemeSlot>) = match c.local() {
            "srgbClr" => (c.attr("val").and_then(Color::parse), None),
            "sysClr" => (
                c.attr("lastClr").and_then(Color::parse).or_else(|| if c.attr("val") == Some("window") { Some(Color::WHITE) } else { Some(Color::BLACK) }),
                None,
            ),
            "prstClr" => (c.attr("val").and_then(Color::parse), None),
            "scrgbClr" => {
                let f = |k: &str| (c.attr_f64(k).unwrap_or(0.0) / 100000.0 * 255.0) as u8;
                (Some(Color::rgb(f("r"), f("g"), f("b"))), None)
            }
            "schemeClr" => {
                let v = c.attr("val").unwrap_or("tx1");
                (
                    None,
                    ThemeSlot::from_ooxml(v).or(match v {
                        "phClr" => Some(ThemeSlot::Accent1),
                        _ => None,
                    }),
                )
            }
            _ => continue,
        };
        let mut lum_mod = 1.0f32;
        let mut lum_off = 0.0f32;
        let mut alpha = 1.0f32;
        let mut shade = None;
        let mut tint = None;
        for m in c.elements() {
            let v = m.attr_f64("val").unwrap_or(0.0) as f32 / 100000.0;
            match m.local() {
                "lumMod" => lum_mod = v,
                "lumOff" => lum_off = v,
                "alpha" => alpha = v,
                "shade" => shade = Some(v),
                "tint" => tint = Some(v),
                _ => {}
            }
        }
        // brightness: positive lightens toward white, negative darkens toward black
        let mut bright = if lum_off > 0.0 {
            lum_off
        } else if lum_mod < 1.0 {
            -(1.0 - lum_mod)
        } else {
            0.0
        };
        if let Some(s) = shade {
            bright = -(1.0 - s);
        }
        if let Some(t) = tint {
            bright = 1.0 - t;
        }
        let p = match (base, slot) {
            (Some(col), _) => {
                let mut col = col;
                if bright > 0.0 {
                    col = col.lerp(Color::WHITE, bright);
                } else if bright < 0.0 {
                    col = col.lerp(Color::BLACK, -bright);
                }
                Paint::Rgb(col.with_alpha((alpha * 255.0) as u8))
            }
            (None, Some(s)) => {
                if alpha < 1.0 {
                    let mut col = Paint::Theme(s, bright).resolve(&tc.theme);
                    col.a = (alpha * 255.0) as u8;
                    Paint::Rgb(col)
                } else {
                    Paint::Theme(s, bright)
                }
            }
            _ => continue,
        };
        return Some(p);
    }
    None
}

fn fill_of(sppr: &X, tc: &ThemeCtx, ctx: &SlideCtx) -> Option<Fill> {
    for c in sppr.elements() {
        match c.local() {
            "noFill" => return Some(Fill::None),
            "solidFill" => return paint_of(c, tc).map(Fill::Solid),
            "gradFill" => {
                let mut stops: Vec<(f32, Paint)> = c
                    .child("gsLst")
                    .map(|g| g.children_named("gs").filter_map(|s| Some((s.attr_f64("pos").unwrap_or(0.0) as f32 / 100000.0, paint_of(s, tc)?))).collect())
                    .unwrap_or_default();
                stops.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
                let angle = c.child("lin").and_then(|l| l.attr_f64("ang")).map(|a| a as f32 / 60000.0).unwrap_or(90.0);
                if stops.len() >= 2 {
                    return Some(Fill::Gradient(stops, angle));
                }
                return stops.first().map(|s| Fill::Solid(s.1));
            }
            "blipFill" => {
                let rid = c.child("blip").and_then(|b| b.attr("r:embed"))?;
                return ctx.media(rid).map(Fill::Image);
            }
            "grpFill" => return None,
            _ => {}
        }
    }
    None
}

fn stroke_of(ln: &X, tc: &ThemeCtx) -> Option<Option<Stroke>> {
    if ln.child("noFill").is_some() {
        return Some(None);
    }
    let paint = ln.child("solidFill").and_then(|f| paint_of(f, tc)).or_else(|| ln.child("gradFill").and_then(|g| g.find("gs")).and_then(|g| paint_of(g, tc)));
    let width = ln.attr_f64("w").map(|w| w as f32 / EMU).unwrap_or(1.0);
    let dash = match ln.child("prstDash").and_then(|d| d.attr("val")) {
        Some("dash" | "lgDash" | "sysDash" | "dashDot" | "lgDashDot") => Dash::Dash,
        Some("dot" | "sysDot") => Dash::Dot,
        _ => Dash::Solid,
    };
    let arrow = |n: &str| match ln.child(n).and_then(|e| e.attr("type")) {
        Some("none") | None => Arrow::None,
        Some(_) => Arrow::Triangle,
    };
    let paint = paint?;
    Some(Some(Stroke { paint, width: width.max(0.25), dash, head: arrow("headEnd"), tail: arrow("tailEnd") }))
}

// ------------------------------------------------------------------ text

#[derive(Clone, Default)]
struct TextDefaults {
    size: Option<f32>,
    color: Option<Paint>,
    bold: bool,
    font: Option<String>,
    /// per level: bullet
    bullets: Vec<Option<Bullet>>,
    level_sizes: Vec<Option<f32>>,
    level_align: Vec<Option<HAlign>>,
}

fn align_of(a: Option<&str>) -> Option<HAlign> {
    Some(match a? {
        "ctr" => HAlign::Center,
        "r" => HAlign::Right,
        "just" | "dist" => HAlign::Justify,
        _ => HAlign::Left,
    })
}

fn font_name(tf: &str, tc: &ThemeCtx) -> String {
    match tf {
        "+mj-lt" | "+mj-ea" | "+mj-cs" => tc.theme.major_font.clone(),
        "+mn-lt" | "+mn-ea" | "+mn-cs" => tc.theme.minor_font.clone(),
        f => map_font(f),
    }
}

pub fn map_font(f: &str) -> String {
    match f {
        "Calibri" | "Calibri Light" | "Aptos" | "Aptos Display" | "Segoe UI" | "Segoe UI Light" => "Carlito".into(),
        "Cambria" | "Georgia" | "Times New Roman" | "Garamond" => "Caladea".into(),
        "Consolas" | "Courier New" => "Liberation Mono".into(),
        "Arial" | "Helvetica" | "Verdana" | "Tahoma" => "Inter".into(),
        other => other.into(),
    }
}

fn read_rpr(rpr: &X, tc: &ThemeCtx, ctx: &SlideCtx, run: &mut TextRun) {
    if let Some(b) = rpr.attr_bool("b") {
        run.bold = b;
    }
    if let Some(i) = rpr.attr_bool("i") {
        run.italic = i;
    }
    if let Some(u) = rpr.attr("u") {
        run.underline = u != "none";
    }
    if let Some(s) = rpr.attr("strike") {
        run.strike = s != "noStrike";
    }
    if let Some(sz) = rpr.attr_f64("sz") {
        run.size = Some(sz as f32 / 100.0);
    }
    if let Some(f) = rpr.child("solidFill").and_then(|f| paint_of(f, tc)) {
        run.color = Some(f);
    }
    if let Some(l) = rpr.child("latin").and_then(|l| l.attr("typeface")) {
        run.font = Some(font_name(l, tc));
    }
    if let Some(rid) = rpr.child("hlinkClick").and_then(|h| h.attr("r:id")) {
        run.link = ctx.rels.get(rid).map(|(_, t)| t.clone());
    }
}

fn read_list_style(ls: Option<&X>, tc: &ThemeCtx, base: &mut TextDefaults) {
    let Some(ls) = ls else { return };
    for lvl in 1..=9 {
        let Some(p) = ls.child(&format!("lvl{lvl}pPr")) else { continue };
        let i = lvl - 1;
        while base.bullets.len() <= i {
            base.bullets.push(None);
            base.level_sizes.push(None);
        }
        while base.level_align.len() <= i {
            base.level_align.push(None);
        }
        if let Some(a) = align_of(p.attr("algn")) {
            base.level_align[i] = Some(a);
        }
        if p.child("buNone").is_some() {
            base.bullets[i] = None;
        } else if let Some(c) = p.child("buChar").and_then(|c| c.attr("char")) {
            base.bullets[i] = Some(Bullet::Char(bullet_char(c)));
        } else if p.child("buAutoNum").is_some() {
            base.bullets[i] = Some(Bullet::Number);
        }
        if let Some(d) = p.child("defRPr") {
            if let Some(sz) = d.attr_f64("sz") {
                base.level_sizes[i] = Some(sz as f32 / 100.0);
                if i == 0 {
                    base.size = Some(sz as f32 / 100.0);
                }
            }
            if i == 0 {
                if let Some(c) = d.child("solidFill").and_then(|f| paint_of(f, tc)) {
                    base.color = Some(c);
                }
                if let Some(b) = d.attr_bool("b") {
                    base.bold = b;
                }
                if let Some(l) = d.child("latin").and_then(|l| l.attr("typeface")) {
                    base.font = Some(font_name(l, tc));
                }
            }
        }
    }
}

fn bullet_char(c: &str) -> String {
    // Wingdings/Symbol private-use bullets → plain characters
    match c {
        "§" | "\u{f0a7}" | "\u{f0a8}" => "▪".into(),
        "Ø" | "\u{f0d8}" => "➢".into(),
        "ü" | "\u{f0fc}" => "✓".into(),
        "q" | "v" | "\u{f076}" => "◆".into(),
        "o" => "◦".into(),
        "-" | "–" => "–".into(),
        c => c.chars().next().map(|ch| if ('\u{f000}'..='\u{f0ff}').contains(&ch) { "•".to_string() } else { ch.to_string() }).unwrap_or_else(|| "•".into()),
    }
}

fn read_text(tx: &X, tc: &ThemeCtx, ctx: &SlideCtx, defaults: &TextDefaults) -> TextBody {
    let mut body = TextBody::default();
    let mut d = defaults.clone();
    read_list_style(tx.child("lstStyle"), tc, &mut d);
    if let Some(bp) = tx.child("bodyPr") {
        body.anchor = match bp.attr("anchor") {
            Some("ctr") => VAlign::Middle,
            Some("b") => VAlign::Bottom,
            _ => VAlign::Top,
        };
        let ins = |k: &str, def: f32| bp.attr_f64(k).map(|v| v as f32 / EMU).unwrap_or(def);
        body.inset = [ins("lIns", 9.6), ins("tIns", 4.8), ins("rIns", 9.6), ins("bIns", 4.8)];
        body.wrap = bp.attr("wrap") != Some("none");
        if let Some(n) = bp.child("normAutofit") {
            body.shrink = true;
            body.scale = n.attr_f64("fontScale").map(|v| v as f32 / 100000.0).unwrap_or(1.0);
        }
    }
    body.paras.clear();
    for p in tx.children_named("p") {
        let mut para = TextPara::default();
        let ppr = p.child("pPr");
        if let Some(pp) = ppr {
            para.level = pp.attr_f64("lvl").unwrap_or(0.0) as u8;
            if let Some(v) = pp.child("lnSpc").and_then(|l| l.child("spcPct")).and_then(|s| s.attr_f64("val")) {
                para.line = Some(v as f32 / 100000.0);
            }
            para.before = pp.child("spcBef").and_then(|l| l.child("spcPts")).and_then(|s| s.attr_f64("val")).map(|v| v as f32 / 100.0);
            para.after = pp.child("spcAft").and_then(|l| l.child("spcPts")).and_then(|s| s.attr_f64("val")).map(|v| v as f32 / 100.0);
        }
        para.align = align_of(ppr.and_then(|pp| pp.attr("algn"))).or_else(|| d.level_align.get(para.level as usize).copied().flatten()).unwrap_or(HAlign::Left);
        para.bullet = d.bullets.get(para.level as usize).cloned().flatten();
        if let Some(pp) = ppr {
            if pp.child("buNone").is_some() {
                para.bullet = None;
            } else if let Some(c) = pp.child("buChar").and_then(|c| c.attr("char")) {
                para.bullet = Some(Bullet::Char(bullet_char(c)));
            } else if pp.child("buAutoNum").is_some() {
                para.bullet = Some(Bullet::Number);
            }
        }
        let base_run = TextRun {
            bold: d.bold,
            size: d.level_sizes.get(para.level as usize).copied().flatten().or(d.size),
            color: d.color,
            font: d.font.clone(),
            ..Default::default()
        };
        if pp_def_rpr(ppr).is_some() {
            // paragraph-level default run properties
        }
        let mut lines: Vec<TextPara> = Vec::new();
        for c in p.elements() {
            match c.local() {
                "r" | "fld" => {
                    let mut run = base_run.clone();
                    if let Some(dr) = pp_def_rpr(ppr) {
                        read_rpr(dr, tc, ctx, &mut run);
                    }
                    if let Some(rpr) = c.child("rPr") {
                        read_rpr(rpr, tc, ctx, &mut run);
                    }
                    run.text = c.child("t").map(|t| t.text()).unwrap_or_default();
                    if c.local() == "fld" && c.attr("type") == Some("slidenum") {
                        run.text = "‹#›".into();
                    }
                    let n = para.len();
                    para.insert(n, &run.text.clone(), &run);
                }
                "br" => {
                    let next = para.clone_format();
                    lines.push(std::mem::replace(&mut para, next));
                }
                _ => {}
            }
        }
        lines.push(para);
        body.paras.extend(lines);
    }
    if body.paras.is_empty() {
        body.paras.push(TextPara::default());
    }
    body
}

fn pp_def_rpr(ppr: Option<&X>) -> Option<&X> {
    ppr.and_then(|p| p.child("defRPr"))
}

// ------------------------------------------------------------------ slides

struct SlideCtx<'a> {
    pkg: &'a Package,
    rels: BTreeMap<String, (String, String)>,
}

impl SlideCtx<'_> {
    fn media(&self, rid: &str) -> Option<Vec<u8>> {
        let (_, t) = self.rels.get(rid)?;
        self.pkg.get(t).map(|b| b.to_vec())
    }
}

#[derive(Clone)]
struct PhInfo {
    kind: String,
    idx: Option<String>,
    xfrm: Option<(f32, f32, f32, f32)>,
    text: TextDefaults,
    anchor: Option<VAlign>,
}

/// Placeholders of a layout or master, with their frames and text defaults.
fn placeholders(x: &X, tc: &ThemeCtx, ctx: &SlideCtx, master_styles: &HashMap<String, TextDefaults>, parent: &[PhInfo]) -> Vec<PhInfo> {
    let mut out = Vec::new();
    let Some(tree) = x.find("spTree") else { return out };
    for sp in tree.children_named("sp") {
        let Some(ph) = sp.find("nvPr").and_then(|n| n.child("ph")) else { continue };
        let kind = ph.attr("type").unwrap_or("body").to_string();
        let idx = ph.attr("idx").map(String::from);
        let inherited = find_ph(parent, &kind, idx.as_deref());
        let mut text = inherited.map(|p| p.text.clone()).or_else(|| master_styles.get(style_key(&kind)).cloned()).unwrap_or_default();
        let xfrm = sp.child("spPr").and_then(|s| s.child("xfrm")).map(read_xfrm).or(inherited.and_then(|p| p.xfrm));
        let mut anchor = inherited.and_then(|p| p.anchor);
        if let Some(tx) = sp.child("txBody") {
            read_list_style(tx.child("lstStyle"), tc, &mut text);
            if let Some(a) = tx.child("bodyPr").and_then(|b| b.attr("anchor")) {
                anchor = Some(match a {
                    "ctr" => VAlign::Middle,
                    "b" => VAlign::Bottom,
                    _ => VAlign::Top,
                });
            }
        }
        let _ = ctx;
        out.push(PhInfo { kind, idx, xfrm, text, anchor });
    }
    out
}

fn style_key(kind: &str) -> &'static str {
    match kind {
        "title" | "ctrTitle" => "title",
        "body" | "subTitle" | "obj" => "body",
        _ => "other",
    }
}

fn find_ph<'a>(list: &'a [PhInfo], kind: &str, idx: Option<&str>) -> Option<&'a PhInfo> {
    let norm = |k: &str| match k {
        "ctrTitle" => "title".to_string(),
        "subTitle" | "obj" => "body".to_string(),
        k => k.to_string(),
    };
    list.iter()
        .find(|p| idx.is_some() && p.idx.as_deref() == idx && p.kind == kind)
        .or_else(|| list.iter().find(|p| p.kind == kind))
        .or_else(|| list.iter().find(|p| idx.is_some() && p.idx.as_deref() == idx))
        .or_else(|| list.iter().find(|p| norm(&p.kind) == norm(kind)))
}

fn read_xfrm(x: &X) -> (f32, f32, f32, f32) {
    let off = x.child("off");
    let ext = x.child("ext");
    (
        emu(off.and_then(|o| o.attr_f64("x"))),
        emu(off.and_then(|o| o.attr_f64("y"))),
        emu(ext.and_then(|o| o.attr_f64("cx"))),
        emu(ext.and_then(|o| o.attr_f64("cy"))),
    )
}

struct Reader<'a> {
    tc: ThemeCtx,
    ctx: SlideCtx<'a>,
    phs: Vec<PhInfo>,
    next_id: u64,
}

impl Reader<'_> {
    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }
    fn base(&mut self, el: &X, sppr: Option<&X>) -> El {
        let xfrm = sppr.and_then(|s| s.child("xfrm")).or_else(|| el.child("xfrm"));
        let (x, y, w, h) = xfrm.map(read_xfrm).unwrap_or((0.0, 0.0, 0.0, 0.0));
        let rot = xfrm.and_then(|x| x.attr_f64("rot")).map(|r| r as f32 / 60000.0).unwrap_or(0.0);
        let name = el.find("cNvPr").and_then(|c| c.attr("name")).unwrap_or("").to_string();
        El {
            id: self.id(),
            x,
            y,
            w,
            h,
            rot,
            flip_h: xfrm.and_then(|x| x.attr_bool("flipH")).unwrap_or(false),
            flip_v: xfrm.and_then(|x| x.attr_bool("flipV")).unwrap_or(false),
            placeholder: None,
            name,
            content: Content::Group(vec![]),
        }
    }
    fn shape(&mut self, sp: &X) -> Option<El> {
        let sppr = sp.child("spPr");
        let mut el = self.base(sp, sppr);
        let ph = sp.find("nvPr").and_then(|n| n.child("ph"));
        let mut defaults = TextDefaults::default();
        let mut ph_anchor = None;
        if let Some(ph) = ph {
            let kind = ph.attr("type").unwrap_or("body");
            if matches!(kind, "dt" | "ftr" | "sldNum") {
                return None;
            }
            el.placeholder = Some(match kind {
                "title" => Placeholder::Title,
                "ctrTitle" => Placeholder::CenterTitle,
                "subTitle" => Placeholder::Subtitle,
                "body" | "obj" => Placeholder::Body,
                _ => Placeholder::Other,
            });
            if let Some(info) = find_ph(&self.phs, kind, ph.attr("idx")) {
                if el.w == 0.0 && el.h == 0.0 {
                    if let Some((x, y, w, h)) = info.xfrm {
                        el.x = x;
                        el.y = y;
                        el.w = w;
                        el.h = h;
                    }
                }
                defaults = info.text.clone();
                ph_anchor = info.anchor;
            }
        }
        let style = sp.child("style");
        let style_fill = style.and_then(|s| s.child("fillRef")).filter(|f| f.attr("idx") != Some("0")).and_then(|f| paint_of(f, &self.tc)).map(Fill::Solid);
        let style_line = style.and_then(|s| s.child("lnRef")).filter(|f| f.attr("idx") != Some("0")).and_then(|f| paint_of(f, &self.tc)).map(|p| Stroke {
            paint: p,
            width: 1.0,
            dash: Dash::Solid,
            head: Arrow::None,
            tail: Arrow::None,
        });
        let style_font = style.and_then(|s| s.child("fontRef")).and_then(|f| paint_of(f, &self.tc));
        if style_font.is_some() && defaults.color.is_none() {
            defaults.color = style_font;
        }
        let geom = sppr.and_then(|s| s.child("prstGeom")).and_then(|g| g.attr("prst")).and_then(Geom::from_prst).unwrap_or(Geom::Rect);
        let custom = sppr.and_then(|s| s.child("custGeom")).map(read_custom).unwrap_or_default();
        let fill = sppr.and_then(|s| fill_of(s, &self.tc, &self.ctx)).or(style_fill).unwrap_or(Fill::None);
        let stroke = match sppr.and_then(|s| s.child("ln")).and_then(|l| stroke_of(l, &self.tc)) {
            Some(s) => s,
            None => {
                let mut s = style_line;
                if let (Some(st), Some(w)) = (s.as_mut(), sppr.and_then(|s| s.child("ln")).and_then(|l| l.attr_f64("w"))) {
                    st.width = w as f32 / EMU;
                }
                s
            }
        };
        let textbox = sp.find("cNvSpPr").and_then(|c| c.attr_bool("txBox")).unwrap_or(false) || ph.is_some();
        let mut text = sp.child("txBody").map(|t| read_text(t, &self.tc, &self.ctx, &defaults)).unwrap_or_default();
        if let Some(a) = ph_anchor {
            if sp.child("txBody").and_then(|t| t.child("bodyPr")).and_then(|b| b.attr("anchor")).is_none() {
                text.anchor = a;
            }
        }
        el.content = Content::Shape(Shape { geom, custom, fill, stroke, text, textbox });
        Some(el)
    }
    fn picture(&mut self, pic: &X) -> Option<El> {
        let sppr = pic.child("spPr");
        let mut el = self.base(pic, sppr);
        let bf = pic.child("blipFill")?;
        let rid = bf.child("blip").and_then(|b| b.attr("r:embed"))?;
        let data = self.ctx.media(rid)?;
        let crop = bf
            .child("srcRect")
            .map(|r| {
                let g = |k: &str| r.attr_f64(k).unwrap_or(0.0) as f32 / 100000.0;
                [g("l"), g("t"), g("r"), g("b")]
            })
            .unwrap_or_default();
        let stroke = sppr.and_then(|s| s.child("ln")).and_then(|l| stroke_of(l, &self.tc)).flatten();
        if pic.find("nvPr").and_then(|n| n.child("ph")).is_some() && el.w == 0.0 {
            if let Some(info) = self.phs.iter().find(|p| p.kind == "pic" || p.kind == "body") {
                if let Some((x, y, w, h)) = info.xfrm {
                    (el.x, el.y, el.w, el.h) = (x, y, w, h);
                }
            }
        }
        el.content = Content::Picture(Picture { data, crop, stroke });
        Some(el)
    }
    fn frame(&mut self, gf: &X) -> Option<El> {
        let mut el = self.base(gf, None);
        if let Some(t) = gf.find("tbl") {
            let cols: Vec<f32> = t.child("tblGrid").map(|g| g.children_named("gridCol").map(|c| emu(c.attr_f64("w"))).collect()).unwrap_or_default();
            let mut rows = Vec::new();
            let mut cells = Vec::new();
            for tr in t.children_named("tr") {
                rows.push(emu(tr.attr_f64("h")));
                let mut row = Vec::new();
                for tc in tr.children_named("tc") {
                    let text = tc
                        .child("txBody")
                        .map(|b| read_text(b, &self.tc, &self.ctx, &TextDefaults { size: Some(14.0), ..Default::default() }))
                        .unwrap_or_default();
                    let fill = tc.child("tcPr").and_then(|p| p.child("solidFill")).and_then(|f| paint_of(f, &self.tc));
                    let merged = tc.attr_bool("hMerge").unwrap_or(false) || tc.attr_bool("vMerge").unwrap_or(false);
                    row.push(Cell {
                        text: TextBody { inset: [7.0, 4.0, 7.0, 4.0], ..text },
                        fill,
                        colspan: tc.attr_f64("gridSpan").unwrap_or(1.0) as u32,
                        rowspan: tc.attr_f64("rowSpan").unwrap_or(1.0) as u32,
                        merged,
                    });
                }
                cells.push(row);
            }
            let tpr = t.child("tblPr");
            let header = tpr.and_then(|p| p.attr_bool("firstRow")).unwrap_or(false);
            let banded = tpr.and_then(|p| p.attr_bool("bandRow")).unwrap_or(false);
            let ncols = cols.len().max(cells.iter().map(|r| r.len()).max().unwrap_or(0));
            for r in &mut cells {
                while r.len() < ncols {
                    r.push(Cell::default());
                }
            }
            el.content = Content::Table(SlideTable { cols, rows, cells, header, banded });
            return Some(el);
        }
        if let Some(c) = gf.find("chart") {
            let rid = c.attr("r:id")?;
            let (_, target) = self.ctx.rels.get(rid)?;
            let x = self.ctx.pkg.xml(target).ok()?;
            el.content = Content::Chart(read_chart(&x));
            return Some(el);
        }
        // OLE objects and others: use the fallback picture if present
        if let Some(p) = gf.find("pic") {
            let mut pe = self.picture(p)?;
            (pe.x, pe.y, pe.w, pe.h) = (el.x, el.y, el.w, el.h);
            return Some(pe);
        }
        None
    }
    fn tree(&mut self, tree: &X, out: &mut Vec<El>) {
        for c in tree.elements() {
            let el = match c.local() {
                "sp" | "cxnSp" => self.shape(c),
                "pic" => self.picture(c),
                "graphicFrame" => self.frame(c),
                "grpSp" => self.group(c),
                "AlternateContent" => {
                    let mut sub = Vec::new();
                    if let Some(f) = c.child("Fallback").or(c.child("Choice")) {
                        self.tree(f, &mut sub);
                    }
                    out.extend(sub);
                    None
                }
                _ => None,
            };
            if let Some(e) = el {
                if e.w > 0.0 || e.h > 0.0 || matches!(e.content, Content::Shape(Shape { geom: Geom::Line, .. })) {
                    out.push(e);
                }
            }
        }
    }
    fn group(&mut self, g: &X) -> Option<El> {
        let gp = g.child("grpSpPr");
        let mut el = self.base(g, gp);
        let x = gp.and_then(|p| p.child("xfrm"));
        let (chx, chy, chw, chh) = x
            .map(|x| {
                let o = x.child("chOff");
                let e = x.child("chExt");
                (
                    emu(o.and_then(|o| o.attr_f64("x"))),
                    emu(o.and_then(|o| o.attr_f64("y"))),
                    emu(e.and_then(|o| o.attr_f64("cx"))),
                    emu(e.and_then(|o| o.attr_f64("cy"))),
                )
            })
            .unwrap_or((el.x, el.y, el.w, el.h));
        let mut kids = Vec::new();
        self.tree(g, &mut kids);
        let sx = if chw > 0.0 { el.w / chw } else { 1.0 };
        let sy = if chh > 0.0 { el.h / chh } else { 1.0 };
        fn map(e: &mut El, chx: f32, chy: f32, sx: f32, sy: f32, ox: f32, oy: f32) {
            e.x = ox + (e.x - chx) * sx;
            e.y = oy + (e.y - chy) * sy;
            e.w *= sx;
            e.h *= sy;
            if let Content::Group(k) = &mut e.content {
                for c in k {
                    // children of nested groups were already mapped into the nested group's space
                    let _ = c;
                }
            }
        }
        for k in &mut kids {
            map(k, chx, chy, sx, sy, el.x, el.y);
            if let Content::Group(inner) = &mut k.content {
                for c in inner.iter_mut() {
                    map(c, chx, chy, sx, sy, el.x, el.y);
                }
            }
        }
        // flatten simple groups: keep the elements, drop the wrapper (keeps editing simple)
        el.content = Content::Group(kids);
        Some(el)
    }
}

fn read_custom(cg: &X) -> Vec<Vec<(f32, f32)>> {
    let mut out = Vec::new();
    let Some(pl) = cg.child("pathLst") else { return out };
    for path in pl.children_named("path") {
        let pw = path.attr_f64("w").unwrap_or(1.0).max(1.0) as f32;
        let ph = path.attr_f64("h").unwrap_or(1.0).max(1.0) as f32;
        let pt = |e: &X| (e.attr_f64("x").unwrap_or(0.0) as f32 / pw, e.attr_f64("y").unwrap_or(0.0) as f32 / ph);
        let mut cur: Vec<(f32, f32)> = Vec::new();
        for c in path.elements() {
            match c.local() {
                "moveTo" => {
                    if cur.len() > 1 {
                        out.push(std::mem::take(&mut cur));
                    }
                    cur.clear();
                    if let Some(p) = c.child("pt") {
                        cur.push(pt(p));
                    }
                }
                "lnTo" => {
                    if let Some(p) = c.child("pt") {
                        cur.push(pt(p));
                    }
                }
                "cubicBezTo" | "quadBezTo" => {
                    let pts: Vec<(f32, f32)> = c.children_named("pt").map(pt).collect();
                    let start = cur.last().copied().unwrap_or((0.0, 0.0));
                    for k in 1..=12 {
                        let t = k as f32 / 12.0;
                        let p = if pts.len() == 3 {
                            let u = 1.0 - t;
                            let f = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
                            (f(start.0, pts[0].0, pts[1].0, pts[2].0), f(start.1, pts[0].1, pts[1].1, pts[2].1))
                        } else if pts.len() == 2 {
                            let u = 1.0 - t;
                            let f = |a: f32, b: f32, c: f32| u * u * a + 2.0 * u * t * b + t * t * c;
                            (f(start.0, pts[0].0, pts[1].0), f(start.1, pts[0].1, pts[1].1))
                        } else {
                            continue;
                        };
                        cur.push(p);
                    }
                }
                "arcTo" => {
                    // approximate an elliptical arc from the current point
                    let wr = c.attr_f64("wR").unwrap_or(0.0) as f32 / pw;
                    let hr = c.attr_f64("hR").unwrap_or(0.0) as f32 / ph;
                    let st = (c.attr_f64("stAng").unwrap_or(0.0) / 60000.0) as f32;
                    let sw = (c.attr_f64("swAng").unwrap_or(0.0) / 60000.0) as f32;
                    let start = cur.last().copied().unwrap_or((0.0, 0.0));
                    let a0 = st.to_radians();
                    let (cx, cy) = (start.0 - wr * a0.cos(), start.1 - hr * a0.sin());
                    for k in 1..=16 {
                        let a = (st + sw * k as f32 / 16.0).to_radians();
                        cur.push((cx + wr * a.cos(), cy + hr * a.sin()));
                    }
                }
                "close" => {
                    if cur.len() > 1 {
                        out.push(std::mem::take(&mut cur));
                    }
                }
                _ => {}
            }
        }
        if cur.len() > 1 {
            out.push(cur);
        }
    }
    out
}

fn read_chart(x: &X) -> ChartData {
    let mut cd = ChartData { legend: x.find("legend").is_some(), ..Default::default() };
    if let Some(t) = x.find("chart").and_then(|c| c.child("title")) {
        let mut ts = Vec::new();
        t.find_all("t", &mut ts);
        cd.title = ts.iter().map(|t| t.text()).collect();
    }
    let Some(plot) = x.find("plotArea") else { return cd };
    let chart = plot.elements().find(|e| e.local().ends_with("Chart"));
    let Some(chart) = chart else { return cd };
    cd.kind = match chart.local() {
        "barChart" | "bar3DChart" => {
            if chart.child("barDir").and_then(|b| b.attr("val")) == Some("bar") {
                ChartKind::Bar
            } else {
                ChartKind::Column
            }
        }
        "lineChart" | "line3DChart" | "scatterChart" | "radarChart" => ChartKind::Line,
        "pieChart" | "pie3DChart" | "doughnutChart" | "ofPieChart" => ChartKind::Pie,
        "areaChart" | "area3DChart" => ChartKind::Area,
        _ => ChartKind::Column,
    };
    let cache = |e: Option<&X>| -> Vec<(usize, String)> {
        let Some(e) = e else { return vec![] };
        let mut pts = Vec::new();
        e.find_all("pt", &mut pts);
        pts.iter().map(|p| (p.attr_f64("idx").unwrap_or(0.0) as usize, p.child("v").map(|v| v.text()).unwrap_or_default())).collect()
    };
    for (si, ser) in chart.children_named("ser").enumerate() {
        let name = cache(ser.child("tx"))
            .first()
            .map(|x| x.1.clone())
            .or_else(|| ser.child("tx").and_then(|t| t.child("v")).map(|v| v.text()))
            .unwrap_or_else(|| format!("Series {}", si + 1));
        if si == 0 {
            let cats = cache(ser.child("cat").or(ser.child("xVal")));
            let n = cats.iter().map(|c| c.0 + 1).max().unwrap_or(0);
            cd.categories = vec![String::new(); n];
            for (i, v) in cats {
                cd.categories[i] = v;
            }
        }
        let vals = cache(ser.child("val").or(ser.child("yVal")));
        let n = vals.iter().map(|c| c.0 + 1).max().unwrap_or(0).max(cd.categories.len());
        let mut v = vec![0.0; n];
        for (i, s) in vals {
            v[i] = s.parse().unwrap_or(0.0);
        }
        cd.series.push((name, v));
    }
    if cd.categories.is_empty() {
        let n = cd.series.first().map(|s| s.1.len()).unwrap_or(0);
        cd.categories = (1..=n).map(|i| i.to_string()).collect();
    }
    cd
}

fn read_theme(x: &X) -> Theme {
    let tc = ThemeCtx { theme: Theme::default() };
    let mut t = Theme::default();
    t.name = x.attr("name").unwrap_or("Theme").into();
    if let Some(cs) = x.find("clrScheme") {
        for (k, slot) in [
            ("lt1", ThemeSlot::Background),
            ("dk1", ThemeSlot::Text),
            ("lt2", ThemeSlot::Background2),
            ("dk2", ThemeSlot::Text2),
            ("accent1", ThemeSlot::Accent1),
            ("accent2", ThemeSlot::Accent2),
            ("accent3", ThemeSlot::Accent3),
            ("accent4", ThemeSlot::Accent4),
            ("accent5", ThemeSlot::Accent5),
            ("accent6", ThemeSlot::Accent6),
            ("hlink", ThemeSlot::Link),
        ] {
            if let Some(Paint::Rgb(c)) = cs.child(k).and_then(|e| paint_of(e, &tc)) {
                t.set(slot, c);
            }
        }
    }
    if let Some(fs) = x.find("fontScheme") {
        if let Some(f) = fs.child("majorFont").and_then(|m| m.child("latin")).and_then(|l| l.attr("typeface")) {
            t.major_font = map_font(f);
        }
        if let Some(f) = fs.child("minorFont").and_then(|m| m.child("latin")).and_then(|l| l.attr("typeface")) {
            t.minor_font = map_font(f);
        }
    }
    t
}

fn bg_of(x: &X, tc: &ThemeCtx, ctx: &SlideCtx) -> Option<Fill> {
    let bg = x.find("cSld").and_then(|c| c.child("bg"))?;
    if let Some(p) = bg.child("bgPr") {
        return fill_of(p, tc, ctx);
    }
    bg.child("bgRef").and_then(|r| paint_of(r, tc)).map(Fill::Solid)
}

pub fn read(bytes: &[u8]) -> Result<Presentation> {
    let pkg = Package::open(bytes)?;
    let root = pkg.rels("");
    let main = root.values().find(|(t, _)| t.ends_with("/officeDocument")).map(|(_, t)| t.clone()).unwrap_or_else(|| "ppt/presentation.xml".into());
    let px = pkg.xml(&main)?;
    let prels = pkg.rels(&main);
    let mut pres = Presentation { slides: vec![], ..Default::default() };
    if let Some(sz) = px.child("sldSz") {
        pres.width = emu(sz.attr_f64("cx")).max(100.0);
        pres.height = emu(sz.attr_f64("cy")).max(100.0);
    }
    // theme via the first master
    let master_part =
        px.child("sldMasterIdLst").and_then(|l| l.elements().next()).and_then(|m| m.attr("r:id")).and_then(|id| prels.get(id)).map(|(_, t)| t.clone());
    let theme_part = prels.values().find(|(t, _)| t.ends_with("/theme")).map(|(_, t)| t.clone());
    if let Some(t) = theme_part.and_then(|p| pkg.xml(&p).ok()) {
        pres.theme = read_theme(&t);
    }
    let tc = ThemeCtx { theme: pres.theme.clone() };
    let mut master_cache: HashMap<String, (Vec<PhInfo>, HashMap<String, TextDefaults>, Option<Fill>)> = HashMap::new();
    let load_master = |part: &str| -> (Vec<PhInfo>, HashMap<String, TextDefaults>, Option<Fill>) {
        let Ok(mx) = pkg.xml(part) else { return (vec![], HashMap::new(), None) };
        let ctx = SlideCtx { pkg: &pkg, rels: pkg.rels(part) };
        let mut styles = HashMap::new();
        if let Some(ts) = mx.child("txStyles") {
            for (k, name) in [("titleStyle", "title"), ("bodyStyle", "body"), ("otherStyle", "other")] {
                let mut d = TextDefaults::default();
                read_list_style(ts.child(k), &tc, &mut d);
                styles.insert(name.to_string(), d);
            }
        }
        let phs = placeholders(&mx, &tc, &ctx, &styles, &[]);
        let bg = bg_of(&mx, &tc, &ctx);
        (phs, styles, bg)
    };
    if let Some(mp) = &master_part {
        let m = load_master(mp);
        if let Some(bg) = &m.2 {
            pres.background = bg.clone();
        }
        master_cache.insert(mp.clone(), m);
    }
    let slide_ids: Vec<String> = px.child("sldIdLst").map(|l| l.elements().filter_map(|s| s.attr("r:id").map(String::from)).collect()).unwrap_or_default();
    let mut next_id = 0;
    for rid in slide_ids {
        let Some((_, part)) = prels.get(&rid) else { continue };
        let Ok(sx) = pkg.xml(part) else { continue };
        let srels = pkg.rels(part);
        let layout_part = srels.values().find(|(t, _)| t.ends_with("/slideLayout")).map(|(_, t)| t.clone());
        let mut phs = Vec::new();
        let mut layout_bg = None;
        let mut layout_kind = Layout::TitleAndContent;
        let mut decor: Vec<El> = Vec::new();
        if let Some(lp) = &layout_part {
            let lrels = pkg.rels(lp);
            let mpart = lrels.values().find(|(t, _)| t.ends_with("/slideMaster")).map(|(_, t)| t.clone());
            let (mph, mstyles, mbg) = match &mpart {
                Some(mp) => master_cache.entry(mp.clone()).or_insert_with(|| load_master(mp)).clone(),
                None => (vec![], HashMap::new(), None),
            };
            if let Ok(lx) = pkg.xml(lp) {
                let lctx = SlideCtx { pkg: &pkg, rels: lrels.clone() };
                phs = placeholders(&lx, &tc, &lctx, &mstyles, &mph);
                // keep master placeholders that the layout doesn't override
                for m in &mph {
                    if find_ph(&phs, &m.kind, m.idx.as_deref()).is_none() {
                        phs.push(m.clone());
                    }
                }
                layout_bg = bg_of(&lx, &tc, &lctx).or(mbg);
                layout_kind = match lx.find("cSld").and_then(|_| lx.attr("type")) {
                    Some("title") => Layout::Title,
                    Some("secHead") => Layout::SectionHeader,
                    Some("twoObj" | "twoTxTwoObj") => Layout::TwoContent,
                    Some("titleOnly") => Layout::TitleOnly,
                    Some("blank") => Layout::Blank,
                    _ => Layout::TitleAndContent,
                };
                // non-placeholder shapes on the layout (logos, bands) are part of the slide's look
                if sx.attr("showMasterSp") != Some("0") {
                    let mut r = Reader { tc: ThemeCtx { theme: pres.theme.clone() }, ctx: lctx, phs: vec![], next_id };
                    if let Some(tree) = lx.find("spTree") {
                        let mut els = Vec::new();
                        r.tree(tree, &mut els);
                        decor.extend(els.into_iter().filter(|e| e.placeholder.is_none()));
                    }
                    next_id = r.next_id;
                }
            }
        }
        let ctx = SlideCtx { pkg: &pkg, rels: srels.clone() };
        let bg = bg_of(&sx, &tc, &ctx).or(layout_bg);
        let mut r = Reader { tc: ThemeCtx { theme: pres.theme.clone() }, ctx, phs, next_id };
        let mut els = decor;
        if let Some(tree) = sx.find("spTree") {
            r.tree(tree, &mut els);
        }
        next_id = r.next_id;
        // drop empty placeholders (they only show prompts in PowerPoint's editor)
        let mut slide = Slide {
            elements: els,
            background: bg.filter(|b| *b != pres.background),
            notes: String::new(),
            transition: Transition::default(),
            animations: vec![],
            hidden: sx.attr("show") == Some("0"),
            layout: layout_kind,
        };
        if let Some(t) = sx.child("transition").or_else(|| sx.find("transition")) {
            let kind = t.elements().next().map(|e| e.local().to_string()).unwrap_or_default();
            slide.transition.kind = match kind.as_str() {
                "fade" | "dissolve" => TransitionKind::Fade,
                "push" | "pull" => TransitionKind::Push,
                "wipe" | "split" | "strips" => TransitionKind::Wipe,
                "cover" => TransitionKind::Cover,
                "zoom" | "newsflash" => TransitionKind::Zoom,
                "" => TransitionKind::None,
                _ => TransitionKind::Fade,
            };
            slide.transition.duration = t.attr_f64("p14:dur").or(t.attr_f64("dur")).map(|d| d as f32 / 1000.0).unwrap_or(match t.attr("spd") {
                Some("fast") => 0.5,
                Some("slow") => 1.0,
                _ => 0.75,
            });
            slide.transition.auto_advance = t.attr_f64("advTm").map(|v| v as f32 / 1000.0);
        }
        if let Some((_, np)) = srels.values().find(|(t, _)| t.ends_with("/notesSlide")) {
            if let Ok(nx) = pkg.xml(np) {
                if let Some(tree) = nx.find("spTree") {
                    for sp in tree.children_named("sp") {
                        let is_body = sp.find("ph").is_some_and(|p| p.attr("type").is_none_or(|t| t == "body"));
                        if is_body {
                            if let Some(tx) = sp.child("txBody") {
                                slide.notes = tx
                                    .children_named("p")
                                    .map(|p| {
                                        let mut v = Vec::new();
                                        p.find_all("t", &mut v);
                                        v.iter().map(|t| t.text()).collect::<String>()
                                    })
                                    .collect::<Vec<_>>()
                                    .join("\n")
                                    .trim()
                                    .to_string();
                            }
                        }
                    }
                }
            }
        }
        pres.slides.push(slide);
    }
    if let Ok(core) = pkg.xml("docProps/core.xml") {
        pres.title = core.child("title").map(|t| t.text()).unwrap_or_default();
        pres.author = core.child("creator").map(|t| t.text()).unwrap_or_default();
    }
    if pres.slides.is_empty() {
        let s = pres.new_slide(Layout::Title);
        pres.slides.push(s);
    }
    pres.next_id = next_id + 1;
    pres.fix_ids();
    Ok(pres)
}

// ------------------------------------------------------------------ writing

fn e(px: f32) -> i64 {
    (px * EMU).round() as i64
}

fn paint_xml(p: &Paint) -> String {
    match p {
        Paint::Rgb(c) => {
            let alpha = if c.a < 255 { format!("<a:alpha val=\"{}\"/>", (c.a as f32 / 255.0 * 100000.0) as i64) } else { String::new() };
            format!("<a:srgbClr val=\"{}\">{alpha}</a:srgbClr>", c.hex6().trim_start_matches('#').to_uppercase())
        }
        Paint::Theme(s, b) => {
            let m = if *b > 0.0 {
                format!("<a:lumMod val=\"{}\"/><a:lumOff val=\"{}\"/>", ((1.0 - b) * 100000.0) as i64, (b * 100000.0) as i64)
            } else if *b < 0.0 {
                format!("<a:lumMod val=\"{}\"/>", ((1.0 + b) * 100000.0) as i64)
            } else {
                String::new()
            };
            format!("<a:schemeClr val=\"{}\">{m}</a:schemeClr>", s.ooxml())
        }
    }
}

struct Out {
    media: Vec<(String, Vec<u8>)>,
    rels: Vec<(String, String, String, bool)>,
    charts: Vec<(String, String)>,
}

impl Out {
    fn rel(&mut self, ty: &str, target: &str, ext: bool) -> String {
        let id = format!("rId{}", self.rels.len() + 2);
        self.rels.push((id.clone(), ty.into(), target.into(), ext));
        id
    }
    fn image(&mut self, data: &[u8], all_media: &mut usize) -> String {
        *all_media += 1;
        let ext = affice_core::package::image_ext(affice_core::package::sniff_image(data));
        let name = format!("image{all_media}.{ext}");
        self.media.push((name.clone(), data.to_vec()));
        self.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/image", &format!("../media/{name}"), false)
    }
}

fn fill_xml(f: &Fill, out: &mut Out, media: &mut usize) -> String {
    match f {
        Fill::None => "<a:noFill/>".into(),
        Fill::Solid(p) => format!("<a:solidFill>{}</a:solidFill>", paint_xml(p)),
        Fill::Gradient(stops, angle) => {
            let gs: String = stops.iter().map(|(pos, p)| format!("<a:gs pos=\"{}\">{}</a:gs>", (pos * 100000.0) as i64, paint_xml(p))).collect();
            format!("<a:gradFill rotWithShape=\"1\"><a:gsLst>{gs}</a:gsLst><a:lin ang=\"{}\" scaled=\"0\"/></a:gradFill>", (angle * 60000.0) as i64)
        }
        Fill::Image(data) => {
            let id = out.image(data, media);
            format!("<a:blipFill dpi=\"0\" rotWithShape=\"1\"><a:blip r:embed=\"{id}\"/><a:srcRect/><a:stretch><a:fillRect/></a:stretch></a:blipFill>")
        }
    }
}

fn stroke_xml(s: &Option<Stroke>) -> String {
    match s {
        None => "<a:ln><a:noFill/></a:ln>".into(),
        Some(s) => {
            let dash = match s.dash {
                Dash::Solid => "",
                Dash::Dash => "<a:prstDash val=\"dash\"/>",
                Dash::Dot => "<a:prstDash val=\"sysDot\"/>",
            };
            let head = if s.head == Arrow::Triangle { "<a:headEnd type=\"triangle\"/>" } else { "" };
            let tail = if s.tail == Arrow::Triangle { "<a:tailEnd type=\"triangle\"/>" } else { "" };
            format!("<a:ln w=\"{}\"><a:solidFill>{}</a:solidFill>{dash}{head}{tail}</a:ln>", e(s.width), paint_xml(&s.paint))
        }
    }
}

fn text_xml(t: &TextBody, pres: &Presentation, ph: Option<Placeholder>, out: &mut Out, tag: &str) -> String {
    let (dfont, dsize, _) = pres.default_run(ph);
    let anchor = match t.anchor {
        VAlign::Top => "t",
        VAlign::Middle => "ctr",
        VAlign::Bottom => "b",
    };
    let fit = if t.shrink {
        if t.scale < 1.0 {
            format!("<a:normAutofit fontScale=\"{}\"/>", (t.scale * 100000.0) as i64)
        } else {
            "<a:normAutofit/>".into()
        }
    } else {
        String::new()
    };
    let mut s = format!(
        "<{tag}><a:bodyPr wrap=\"{}\" lIns=\"{}\" tIns=\"{}\" rIns=\"{}\" bIns=\"{}\" rtlCol=\"0\" anchor=\"{anchor}\">{fit}</a:bodyPr><a:lstStyle/>",
        if t.wrap { "square" } else { "none" },
        e(t.inset[0]),
        e(t.inset[1]),
        e(t.inset[2]),
        e(t.inset[3])
    );
    for p in &t.paras {
        let algn = match p.align {
            HAlign::Left => "l",
            HAlign::Center => "ctr",
            HAlign::Right => "r",
            HAlign::Justify => "just",
        };
        let indent = if p.bullet.is_some() {
            format!(" marL=\"{}\" indent=\"-285750\"", 285750 + p.level as i64 * 457200)
        } else if p.level > 0 {
            format!(" marL=\"{}\"", p.level as i64 * 457200)
        } else {
            " marL=\"0\" indent=\"0\"".into()
        };
        s.push_str(&format!("<a:p><a:pPr lvl=\"{}\" algn=\"{algn}\"{indent}>", p.level));
        if let Some(l) = p.line {
            s.push_str(&format!("<a:lnSpc><a:spcPct val=\"{}\"/></a:lnSpc>", (l * 100000.0) as i64));
        }
        if let Some(b) = p.before {
            s.push_str(&format!("<a:spcBef><a:spcPts val=\"{}\"/></a:spcBef>", (b * 100.0) as i64));
        }
        if let Some(b) = p.after {
            s.push_str(&format!("<a:spcAft><a:spcPts val=\"{}\"/></a:spcAft>", (b * 100.0) as i64));
        }
        match &p.bullet {
            None => s.push_str("<a:buNone/>"),
            Some(Bullet::Char(c)) => s.push_str(&format!("<a:buFont typeface=\"Arial\"/><a:buChar char=\"{}\"/>", escape(c))),
            Some(Bullet::Number) => s.push_str("<a:buFont typeface=\"+mj-lt\"/><a:buAutoNum type=\"arabicPeriod\"/>"),
        }
        s.push_str("</a:pPr>");
        let lvl_size = |sz: f32| if ph == Some(Placeholder::Body) { (sz - 2.0 * p.level as f32).max(10.0) } else { sz };
        let rpr = |r: &TextRun, out: &mut Out| -> String {
            let mut a = format!(" lang=\"en-US\" sz=\"{}\"", (r.size.unwrap_or(lvl_size(dsize)) * 100.0).round() as i64);
            if r.bold {
                a.push_str(" b=\"1\"");
            }
            if r.italic {
                a.push_str(" i=\"1\"");
            }
            if r.underline {
                a.push_str(" u=\"sng\"");
            }
            if r.strike {
                a.push_str(" strike=\"sngStrike\"");
            }
            let color = r.color.unwrap_or(match ph {
                Some(Placeholder::Subtitle) => Paint::Theme(ThemeSlot::Text, 0.35),
                _ => Paint::theme(ThemeSlot::Text),
            });
            let font = r.font.clone().unwrap_or(dfont.clone());
            let link = r
                .link
                .as_ref()
                .map(|l| {
                    let id = out.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink", l, true);
                    format!("<a:hlinkClick r:id=\"{id}\"/>")
                })
                .unwrap_or_default();
            format!(
                "<a:rPr{a} dirty=\"0\"><a:solidFill>{}</a:solidFill><a:latin typeface=\"{f}\"/><a:cs typeface=\"{f}\"/>{link}</a:rPr>",
                paint_xml(&color),
                f = escape(&font)
            )
        };
        for r in &p.runs {
            if r.text.contains("‹#›") {
                s.push_str(&format!("<a:fld id=\"{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}\" type=\"slidenum\">{}<a:t>‹#›</a:t></a:fld>", rpr(r, out)));
                continue;
            }
            s.push_str(&format!("<a:r>{}<a:t>{}</a:t></a:r>", rpr(r, out), escape(&r.text)));
        }
        let end = TextRun { size: p.runs.last().and_then(|r| r.size), ..Default::default() };
        s.push_str(&format!("<a:endParaRPr lang=\"en-US\" sz=\"{}\" dirty=\"0\"/></a:p>", (end.size.unwrap_or(lvl_size(dsize)) * 100.0) as i64));
    }
    s.push_str(&format!("</{tag}>"));
    s
}

fn xfrm(el: &El, tag: &str) -> String {
    let mut a = String::new();
    if el.rot != 0.0 {
        a.push_str(&format!(" rot=\"{}\"", (el.rot * 60000.0) as i64));
    }
    if el.flip_h {
        a.push_str(" flipH=\"1\"");
    }
    if el.flip_v {
        a.push_str(" flipV=\"1\"");
    }
    format!("<{tag}{a}><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></{tag}>", e(el.x), e(el.y), e(el.w.max(0.0)), e(el.h.max(0.0)))
}

fn custom_xml(paths: &[Vec<(f32, f32)>], w: f32, h: f32) -> String {
    let (pw, ph) = (e(w).max(1), e(h).max(1));
    let mut s = String::from("<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l=\"0\" t=\"0\" r=\"r\" b=\"b\"/><a:pathLst>");
    s.push_str(&format!("<a:path w=\"{pw}\" h=\"{ph}\">"));
    for p in paths {
        for (i, (x, y)) in p.iter().enumerate() {
            let tag = if i == 0 { "moveTo" } else { "lnTo" };
            s.push_str(&format!("<a:{tag}><a:pt x=\"{}\" y=\"{}\"/></a:{tag}>", (x * pw as f32) as i64, (y * ph as f32) as i64));
        }
        s.push_str("<a:close/>");
    }
    s.push_str("</a:path></a:pathLst></a:custGeom>");
    s
}

fn chart_xml(c: &ChartData, theme: &Theme) -> String {
    let esc = |s: &str| escape(s);
    let kind = match c.kind {
        ChartKind::Column | ChartKind::Bar => "barChart",
        ChartKind::Line => "lineChart",
        ChartKind::Pie => "pieChart",
        ChartKind::Area => "areaChart",
    };
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><c:roundedCorners val=\"0\"/><c:chart>");
    if !c.title.is_empty() {
        s.push_str(&format!("<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title><c:autoTitleDeleted val=\"0\"/>", esc(&c.title)));
    } else {
        s.push_str("<c:autoTitleDeleted val=\"1\"/>");
    }
    s.push_str(&format!("<c:plotArea><c:layout/><c:{kind}>"));
    match c.kind {
        ChartKind::Column => s.push_str("<c:barDir val=\"col\"/><c:grouping val=\"clustered\"/>"),
        ChartKind::Bar => s.push_str("<c:barDir val=\"bar\"/><c:grouping val=\"clustered\"/>"),
        ChartKind::Line | ChartKind::Area => s.push_str("<c:grouping val=\"standard\"/>"),
        ChartKind::Pie => {}
    }
    s.push_str("<c:varyColors val=\"0\"/>");
    let accents = [ThemeSlot::Accent1, ThemeSlot::Accent2, ThemeSlot::Accent3, ThemeSlot::Accent4, ThemeSlot::Accent5, ThemeSlot::Accent6];
    for (i, (name, vals)) in c.series.iter().enumerate() {
        let col = theme.color(accents[i % 6]).hex6().trim_start_matches('#').to_uppercase();
        s.push_str(&format!("<c:ser><c:idx val=\"{i}\"/><c:order val=\"{i}\"/><c:tx><c:strRef><c:f>Sheet1!${}$1</c:f><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>{}</c:v></c:pt></c:strCache></c:strRef></c:tx>", affice_core_col(i + 1), esc(name)));
        if c.kind == ChartKind::Line {
            s.push_str(&format!(
                "<c:spPr><a:ln w=\"28575\"><a:solidFill><a:srgbClr val=\"{col}\"/></a:solidFill></a:ln></c:spPr><c:marker><c:symbol val=\"none\"/></c:marker>"
            ));
        } else if c.kind != ChartKind::Pie {
            s.push_str(&format!("<c:spPr><a:solidFill><a:srgbClr val=\"{col}\"/></a:solidFill></c:spPr>"));
        } else {
            for k in 0..vals.len() {
                let pc = theme.color(accents[k % 6]).hex6().trim_start_matches('#').to_uppercase();
                s.push_str(&format!(
                    "<c:dPt><c:idx val=\"{k}\"/><c:bubble3D val=\"0\"/><c:spPr><a:solidFill><a:srgbClr val=\"{pc}\"/></a:solidFill></c:spPr></c:dPt>"
                ));
            }
        }
        if c.kind == ChartKind::Column || c.kind == ChartKind::Bar {
            s.push_str("<c:invertIfNegative val=\"0\"/>");
        }
        s.push_str(&format!("<c:cat><c:strRef><c:f>Sheet1!$A$2:$A${}</c:f><c:strCache><c:ptCount val=\"{}\"/>", c.categories.len() + 1, c.categories.len()));
        for (k, cat) in c.categories.iter().enumerate() {
            s.push_str(&format!("<c:pt idx=\"{k}\"><c:v>{}</c:v></c:pt>", esc(cat)));
        }
        s.push_str(&format!("</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>Sheet1!${col}$2:${col}${}</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val=\"{}\"/>", vals.len() + 1, vals.len(), col = affice_core_col(i + 1)));
        for (k, v) in vals.iter().enumerate() {
            s.push_str(&format!("<c:pt idx=\"{k}\"><c:v>{v}</c:v></c:pt>"));
        }
        s.push_str("</c:numCache></c:numRef></c:val>");
        if c.kind == ChartKind::Line {
            s.push_str("<c:smooth val=\"0\"/>");
        }
        s.push_str("</c:ser>");
    }
    match c.kind {
        ChartKind::Pie => s.push_str("<c:firstSliceAng val=\"0\"/>"),
        ChartKind::Line => s.push_str("<c:marker val=\"1\"/><c:axId val=\"1001\"/><c:axId val=\"1002\"/>"),
        ChartKind::Column | ChartKind::Bar => s.push_str("<c:gapWidth val=\"150\"/><c:axId val=\"1001\"/><c:axId val=\"1002\"/>"),
        ChartKind::Area => s.push_str("<c:axId val=\"1001\"/><c:axId val=\"1002\"/>"),
    }
    s.push_str(&format!("</c:{kind}>"));
    if c.kind != ChartKind::Pie {
        let (cat_pos, val_pos) = if c.kind == ChartKind::Bar { ("l", "b") } else { ("b", "l") };
        s.push_str(&format!("<c:catAx><c:axId val=\"1001\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"{cat_pos}\"/><c:numFmt formatCode=\"General\" sourceLinked=\"1\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:crossAx val=\"1002\"/><c:crosses val=\"autoZero\"/><c:auto val=\"1\"/><c:lblAlgn val=\"ctr\"/><c:lblOffset val=\"100\"/><c:noMultiLvlLbl val=\"0\"/></c:catAx><c:valAx><c:axId val=\"1002\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"{val_pos}\"/><c:majorGridlines><c:spPr><a:ln w=\"6350\"><a:solidFill><a:srgbClr val=\"D9D9D9\"/></a:solidFill></a:ln></c:spPr></c:majorGridlines><c:numFmt formatCode=\"General\" sourceLinked=\"1\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:crossAx val=\"1001\"/><c:crosses val=\"autoZero\"/><c:crossBetween val=\"between\"/></c:valAx>"));
    }
    s.push_str("</c:plotArea>");
    if c.legend {
        s.push_str("<c:legend><c:legendPos val=\"b\"/><c:overlay val=\"0\"/></c:legend>");
    }
    s.push_str("<c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"1200\"/></a:pPr><a:endParaRPr lang=\"en-US\"/></a:p></c:txPr></c:chartSpace>");
    s
}

fn affice_core_col(i: usize) -> String {
    let mut n = i + 1;
    let mut s = String::new();
    while n > 0 {
        n -= 1;
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    s
}

struct Ctx<'a> {
    pres: &'a Presentation,
    media_count: usize,
    chart_count: usize,
}

fn element_xml(el: &El, out: &mut Out, cx: &mut Ctx, idn: &mut u32) -> String {
    *idn += 1;
    let id = *idn;
    let name = if el.name.is_empty() { format!("X {id}") } else { el.name.clone() };
    let name = escape(&name);
    match &el.content {
        Content::Shape(s) => {
            let ph = el.placeholder.map(|p| match p {
                Placeholder::Title => "<p:ph type=\"title\"/>".to_string(),
                Placeholder::CenterTitle => "<p:ph type=\"ctrTitle\"/>".to_string(),
                Placeholder::Subtitle => format!("<p:ph type=\"subTitle\" idx=\"{id}\"/>"),
                Placeholder::Body => format!("<p:ph idx=\"{id}\"/>"),
                Placeholder::Other => format!("<p:ph type=\"body\" idx=\"{id}\"/>"),
            });
            let is_line = s.geom == Geom::Line && s.custom.is_empty();
            let tag = if is_line { "p:cxnSp" } else { "p:sp" };
            let nv = if is_line {
                format!("<p:nvCxnSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr>")
            } else {
                format!(
                    "<p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr{}/><p:nvPr>{}</p:nvPr></p:nvSpPr>",
                    if s.textbox && ph.is_none() { " txBox=\"1\"" } else { "" },
                    ph.clone().unwrap_or_default()
                )
            };
            let geom =
                if s.custom.is_empty() { format!("<a:prstGeom prst=\"{}\"><a:avLst/></a:prstGeom>", s.geom.prst()) } else { custom_xml(&s.custom, el.w, el.h) };
            let fill = fill_xml(&s.fill, out, &mut cx.media_count);
            let line = stroke_xml(&s.stroke);
            let text = if is_line { String::new() } else { text_xml(&s.text, cx.pres, el.placeholder, out, "p:txBody") };
            format!("<{tag}>{nv}<p:spPr>{}{geom}{fill}{line}</p:spPr>{text}</{tag}>", xfrm(el, "a:xfrm"))
        }
        Content::Picture(p) => {
            let rid = out.image(&p.data, &mut cx.media_count);
            let crop = if p.crop != [0.0; 4] {
                format!(
                    "<a:srcRect l=\"{}\" t=\"{}\" r=\"{}\" b=\"{}\"/>",
                    (p.crop[0] * 100000.0) as i64,
                    (p.crop[1] * 100000.0) as i64,
                    (p.crop[2] * 100000.0) as i64,
                    (p.crop[3] * 100000.0) as i64
                )
            } else {
                String::new()
            };
            let line = if p.stroke.is_some() { stroke_xml(&p.stroke) } else { String::new() };
            format!("<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"{rid}\"/>{crop}<a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>{line}</p:spPr></p:pic>", xfrm(el, "a:xfrm"))
        }
        Content::Table(t) => {
            let mut s = format!("<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>{}<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr firstRow=\"{}\" bandRow=\"{}\"/><a:tblGrid>", xfrm(el, "p:xfrm"), t.header as u8, t.banded as u8);
            for c in &t.cols {
                s.push_str(&format!("<a:gridCol w=\"{}\"/>", e(*c)));
            }
            s.push_str("</a:tblGrid>");
            let theme = &cx.pres.theme;
            for (ri, row) in t.cells.iter().enumerate() {
                s.push_str(&format!("<a:tr h=\"{}\">", e(*t.rows.get(ri).unwrap_or(&40.0))));
                for (ci, c) in row.iter().enumerate() {
                    let mut attrs = String::new();
                    if c.colspan > 1 {
                        attrs.push_str(&format!(" gridSpan=\"{}\"", c.colspan));
                    }
                    if c.rowspan > 1 {
                        attrs.push_str(&format!(" rowSpan=\"{}\"", c.rowspan));
                    }
                    if c.merged {
                        // covered by a span: decide direction from the neighbour
                        let h = ci > 0 && row[..ci].iter().rev().find(|x| !x.merged).is_some_and(|x| x.colspan > 1);
                        attrs.push_str(if h { " hMerge=\"1\"" } else { " vMerge=\"1\"" });
                    }
                    let mut body = c.text.clone();
                    if t.header && ri == 0 {
                        for p in &mut body.paras {
                            for r in &mut p.runs {
                                r.bold = true;
                                r.color.get_or_insert(Paint::theme(ThemeSlot::Background));
                            }
                        }
                    }
                    for p in &mut body.paras {
                        for r in &mut p.runs {
                            r.size.get_or_insert(14.0);
                        }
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
                    let fill = fill.map(|p| format!("<a:solidFill>{}</a:solidFill>", paint_xml(&p))).unwrap_or_default();
                    let border = format!("<a:lnL w=\"6350\"><a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill></a:lnL><a:lnR w=\"6350\"><a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill></a:lnR><a:lnT w=\"6350\"><a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill></a:lnT><a:lnB w=\"6350\"><a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill></a:lnB>", c = theme.color(ThemeSlot::Background).hex6().trim_start_matches('#').to_uppercase());
                    let tx = text_xml(&body, cx.pres, None, out, "a:txBody");
                    s.push_str(&format!(
                        "<a:tc{attrs}>{tx}<a:tcPr marL=\"{}\" marR=\"{}\" marT=\"{}\" marB=\"{}\">{border}{fill}</a:tcPr></a:tc>",
                        e(c.text.inset[0]),
                        e(c.text.inset[2]),
                        e(c.text.inset[1]),
                        e(c.text.inset[3])
                    ));
                }
                s.push_str("</a:tr>");
            }
            s.push_str("</a:tbl></a:graphicData></a:graphic></p:graphicFrame>");
            s
        }
        Content::Chart(c) => {
            cx.chart_count += 1;
            let name_part = format!("chart{}.xml", cx.chart_count);
            out.charts.push((name_part.clone(), chart_xml(c, &cx.pres.theme)));
            let rid = out.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart", &format!("../charts/{name_part}"), false);
            format!("<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>{}<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"{rid}\"/></a:graphicData></a:graphic></p:graphicFrame>", xfrm(el, "p:xfrm"))
        }
        Content::Group(kids) => {
            let inner: String = kids.iter().map(|k| element_xml(k, out, cx, idn)).collect();
            let x = format!(
                "<a:xfrm><a:off x=\"{0}\" y=\"{1}\"/><a:ext cx=\"{2}\" cy=\"{3}\"/><a:chOff x=\"{0}\" y=\"{1}\"/><a:chExt cx=\"{2}\" cy=\"{3}\"/></a:xfrm>",
                e(el.x),
                e(el.y),
                e(el.w),
                e(el.h)
            );
            format!(
                "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>{x}</p:grpSpPr>{inner}</p:grpSp>"
            )
        }
    }
}

const NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";

fn theme_xml(t: &Theme) -> String {
    let c = |s: ThemeSlot| t.color(s).hex6().trim_start_matches('#').to_uppercase();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"{}\"><a:themeElements><a:clrScheme name=\"{0}\"><a:dk1><a:srgbClr val=\"{}\"/></a:dk1><a:lt1><a:srgbClr val=\"{}\"/></a:lt1><a:dk2><a:srgbClr val=\"{}\"/></a:dk2><a:lt2><a:srgbClr val=\"{}\"/></a:lt2><a:accent1><a:srgbClr val=\"{}\"/></a:accent1><a:accent2><a:srgbClr val=\"{}\"/></a:accent2><a:accent3><a:srgbClr val=\"{}\"/></a:accent3><a:accent4><a:srgbClr val=\"{}\"/></a:accent4><a:accent5><a:srgbClr val=\"{}\"/></a:accent5><a:accent6><a:srgbClr val=\"{}\"/></a:accent6><a:hlink><a:srgbClr val=\"{}\"/></a:hlink><a:folHlink><a:srgbClr val=\"{}\"/></a:folHlink></a:clrScheme><a:fontScheme name=\"{0}\"><a:majorFont><a:latin typeface=\"{}\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:majorFont><a:minorFont><a:latin typeface=\"{}\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:minorFont></a:fontScheme><a:fmtScheme name=\"{0}\"><a:fillStyleLst><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w=\"6350\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln><a:ln w=\"12700\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln><a:ln w=\"19050\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements><a:objectDefaults/><a:extraClrSchemeLst/></a:theme>",
        escape(&t.name),
        c(ThemeSlot::Text),
        c(ThemeSlot::Background),
        c(ThemeSlot::Text2),
        c(ThemeSlot::Background2),
        c(ThemeSlot::Accent1),
        c(ThemeSlot::Accent2),
        c(ThemeSlot::Accent3),
        c(ThemeSlot::Accent4),
        c(ThemeSlot::Accent5),
        c(ThemeSlot::Accent6),
        c(ThemeSlot::Link),
        c(ThemeSlot::Link),
        escape(&t.major_font),
        escape(&t.minor_font)
    )
}

const CLR_MAP: &str = "<p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/>";

pub fn write(pres: &Presentation) -> Result<Vec<u8>> {
    let mut pkg = PackageWriter::new();
    let mut ct_over = String::new();
    let mut cx = Ctx { pres, media_count: 0, chart_count: 0 };
    let mut all_media: Vec<(String, Vec<u8>)> = Vec::new();
    let mut all_charts: Vec<(String, String)> = Vec::new();
    let mut slide_entries = String::new();
    let mut pres_rels = String::new();
    let mut master_out = Out { media: vec![], rels: vec![], charts: vec![] };
    let master_bg = fill_xml(&pres.background, &mut master_out, &mut cx.media_count);
    for (i, s) in pres.slides.iter().enumerate() {
        let n = i + 1;
        let mut out = Out { media: vec![], rels: vec![], charts: vec![] };
        let mut idn = 1u32;
        let shapes: String = s.elements.iter().map(|el| element_xml(el, &mut out, &mut cx, &mut idn)).collect();
        let bg = s
            .background
            .as_ref()
            .map(|b| format!("<p:bg><p:bgPr>{}<a:effectLst/></p:bgPr></p:bg>", fill_xml(b, &mut out, &mut cx.media_count)))
            .unwrap_or_default();
        let mut footer = String::new();
        if pres.slide_numbers {
            idn += 1;
            footer.push_str(&format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{idn}\" name=\"Slide Number\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldNum\" sz=\"quarter\" idx=\"12\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr algn=\"r\"/><a:fld id=\"{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}\" type=\"slidenum\"><a:rPr lang=\"en-US\" sz=\"1200\"/><a:t>{n}</a:t></a:fld></a:p></p:txBody></p:sp>", e(pres.width - 300.0), e(pres.height - 50.0), e(260.0), e(36.0)));
        }
        if !pres.footer.is_empty() {
            idn += 1;
            footer.push_str(&format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{idn}\" name=\"Footer\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr algn=\"ctr\"/><a:r><a:rPr lang=\"en-US\" sz=\"1200\"><a:solidFill><a:schemeClr val=\"tx1\"><a:lumMod val=\"65000\"/></a:schemeClr></a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p></p:txBody></p:sp>", e(pres.width / 2.0 - 300.0), e(pres.height - 50.0), e(600.0), e(36.0), escape(&pres.footer)));
        }
        let transition = match s.transition.kind {
            TransitionKind::None => s.transition.auto_advance.map(|a| format!("<p:transition advTm=\"{}\"/>", (a * 1000.0) as i64)).unwrap_or_default(),
            k => {
                let inner = match k {
                    TransitionKind::Fade => "<p:fade/>",
                    TransitionKind::Push => "<p:push dir=\"u\"/>",
                    TransitionKind::Wipe => "<p:wipe dir=\"r\"/>",
                    TransitionKind::Cover => "<p:cover dir=\"l\"/>",
                    TransitionKind::Zoom => "<p:zoom/>",
                    TransitionKind::None => "",
                };
                let spd = if s.transition.duration <= 0.5 {
                    "fast"
                } else if s.transition.duration >= 1.0 {
                    "slow"
                } else {
                    "med"
                };
                let adv = s.transition.auto_advance.map(|a| format!(" advTm=\"{}\"", (a * 1000.0) as i64)).unwrap_or_default();
                format!("<p:transition spd=\"{spd}\"{adv}>{inner}</p:transition>")
            }
        };
        let show = if s.hidden { " show=\"0\"" } else { "" };
        let xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:sld {NS}{show}><p:cSld>{bg}<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>{shapes}{footer}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>{transition}</p:sld>");
        // notes
        let mut rels = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout\" Target=\"../slideLayouts/slideLayout1.xml\"/>");
        if !s.notes.is_empty() {
            let rid =
                out.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide", &format!("../notesSlides/notesSlide{n}.xml"), false);
            let _ = rid;
            let paras: String = s.notes.lines().map(|l| format!("<a:p><a:r><a:rPr lang=\"en-US\" dirty=\"0\"/><a:t>{}</a:t></a:r></a:p>", escape(l))).collect();
            let notes = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:notes {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide Image Placeholder 1\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp><p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes Placeholder 2\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{paras}</p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>");
            pkg.add(&format!("ppt/notesSlides/notesSlide{n}.xml"), notes.as_bytes())?;
            pkg.add(&format!("ppt/notesSlides/_rels/notesSlide{n}.xml.rels"), format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster\" Target=\"../notesMasters/notesMaster1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"../slides/slide{n}.xml\"/></Relationships>").as_bytes())?;
            ct_over.push_str(&format!("<Override PartName=\"/ppt/notesSlides/notesSlide{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml\"/>"));
        }
        for (id, ty, target, ext) in &out.rels {
            rels.push_str(&format!(
                "<Relationship Id=\"{id}\" Type=\"{ty}\" Target=\"{}\"{}/>",
                escape(target),
                if *ext { " TargetMode=\"External\"" } else { "" }
            ));
        }
        rels.push_str("</Relationships>");
        pkg.add(&format!("ppt/slides/slide{n}.xml"), xml.as_bytes())?;
        pkg.add(&format!("ppt/slides/_rels/slide{n}.xml.rels"), rels.as_bytes())?;
        ct_over.push_str(&format!(
            "<Override PartName=\"/ppt/slides/slide{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/>"
        ));
        slide_entries.push_str(&format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 255 + n, n + 10));
        pres_rels.push_str(&format!(
            "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide{n}.xml\"/>",
            n + 10
        ));
        all_media.extend(out.media);
        all_charts.extend(out.charts);
    }
    let has_notes = pres.slides.iter().any(|s| !s.notes.is_empty());
    for (name, x) in &all_charts {
        pkg.add(&format!("ppt/charts/{name}"), x.as_bytes())?;
        ct_over.push_str(&format!(
            "<Override PartName=\"/ppt/charts/{name}\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/>"
        ));
    }
    all_media.extend(master_out.media.clone());
    for (name, data) in &all_media {
        pkg.add_stored(&format!("ppt/media/{name}"), data)?;
    }
    // master + one blank layout
    let (dfont_t, _, _) = pres.default_run(Some(Placeholder::Title));
    let mut mrels = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout\" Target=\"../slideLayouts/slideLayout1.xml\"/><Relationship Id=\"rId99\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" Target=\"../theme/theme1.xml\"/>");
    for (id, ty, target, _) in &master_out.rels {
        mrels.push_str(&format!("<Relationship Id=\"{id}\" Type=\"{ty}\" Target=\"{target}\"/>"));
    }
    mrels.push_str("</Relationships>");
    let lvl = |i: usize, sz: i64| {
        format!("<a:lvl{i}pPr marL=\"{}\" indent=\"-228600\" algn=\"l\"><a:spcBef><a:spcPts val=\"600\"/></a:spcBef><a:buFont typeface=\"Arial\"/><a:buChar char=\"•\"/><a:defRPr sz=\"{sz}\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl{i}pPr>", 228600 + (i as i64 - 1) * 457200)
    };
    let body_levels: String = (1..=5).map(|i| lvl(i, (2200 - (i as i64 - 1) * 200).max(1200))).collect();
    let master = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:sldMaster {NS}><p:cSld><p:bg><p:bgPr>{master_bg}<a:effectLst/></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Title Placeholder 1\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"title\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr anchor=\"ctr\"/><a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\"/><a:t>Click to edit title</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Text Placeholder 2\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr lvl=\"0\"/><a:r><a:rPr lang=\"en-US\"/><a:t>Click to edit text</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld>{CLR_MAP}<p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr algn=\"l\"><a:defRPr sz=\"3600\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"{}\"/></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle>{body_levels}</p:bodyStyle><p:otherStyle><a:lvl1pPr><a:defRPr sz=\"1800\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill></a:defRPr></a:lvl1pPr></p:otherStyle></p:txStyles></p:sldMaster>",
        e(88.0 * pres.width / DEFAULT_W), e(38.0 * pres.height / DEFAULT_H), e(1104.0 * pres.width / DEFAULT_W), e(140.0 * pres.height / DEFAULT_H),
        e(88.0 * pres.width / DEFAULT_W), e(190.0 * pres.height / DEFAULT_H), e(1104.0 * pres.width / DEFAULT_W), e(457.0 * pres.height / DEFAULT_H),
        escape(&dfont_t));
    pkg.add("ppt/slideMasters/slideMaster1.xml", master.as_bytes())?;
    pkg.add("ppt/slideMasters/_rels/slideMaster1.xml.rels", mrels.as_bytes())?;
    pkg.add("ppt/slideLayouts/slideLayout1.xml", format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:sldLayout {NS} type=\"blank\" preserve=\"1\"><p:cSld name=\"Blank\"><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>").as_bytes())?;
    pkg.add("ppt/slideLayouts/_rels/slideLayout1.xml.rels", b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster\" Target=\"../slideMasters/slideMaster1.xml\"/></Relationships>")?;
    pkg.add("ppt/theme/theme1.xml", theme_xml(&pres.theme).as_bytes())?;
    let mut notes_master_entry = String::new();
    if has_notes {
        pkg.add("ppt/theme/theme2.xml", theme_xml(&pres.theme).as_bytes())?;
        pkg.add("ppt/notesMasters/notesMaster1.xml", format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:notesMaster {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Notes Placeholder 1\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" sz=\"quarter\" idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"685800\" y=\"4400550\"/><a:ext cx=\"5486400\" cy=\"3600450\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"en-US\"/></a:p></p:txBody></p:sp></p:spTree></p:cSld>{CLR_MAP}<p:notesStyle><a:lvl1pPr><a:defRPr sz=\"1200\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl1pPr></p:notesStyle></p:notesMaster>").as_bytes())?;
        pkg.add("ppt/notesMasters/_rels/notesMaster1.xml.rels", b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" Target=\"../theme/theme2.xml\"/></Relationships>")?;
        ct_over.push_str("<Override PartName=\"/ppt/notesMasters/notesMaster1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml\"/><Override PartName=\"/ppt/theme/theme2.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/>");
        pres_rels.push_str("<Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster\" Target=\"notesMasters/notesMaster1.xml\"/>");
        notes_master_entry = "<p:notesMasterIdLst><p:notesMasterId r:id=\"rId3\"/></p:notesMasterIdLst>".into();
    }
    let presentation = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><p:presentation {NS} saveSubsetFonts=\"1\"><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst>{notes_master_entry}<p:sldIdLst>{slide_entries}</p:sldIdLst><p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/><p:defaultTextStyle><a:lvl1pPr><a:defRPr sz=\"1800\"><a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl1pPr></p:defaultTextStyle></p:presentation>", e(pres.width), e(pres.height));
    pkg.add("ppt/presentation.xml", presentation.as_bytes())?;
    pkg.add("ppt/_rels/presentation.xml.rels", format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster\" Target=\"slideMasters/slideMaster1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" Target=\"theme/theme1.xml\"/>{pres_rels}</Relationships>").as_bytes())?;
    pkg.add("_rels/.rels", b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"ppt/presentation.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/><Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/></Relationships>")?;
    pkg.add("docProps/core.xml", format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title><dc:creator>{}</dc:creator></cp:coreProperties>", escape(&pres.title), escape(&pres.author)).as_bytes())?;
    pkg.add("docProps/app.xml", b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>Affice</Application></Properties>")?;
    let ct = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/><Default Extension=\"jpg\" ContentType=\"image/jpeg\"/><Default Extension=\"gif\" ContentType=\"image/gif\"/><Default Extension=\"bmp\" ContentType=\"image/bmp\"/><Default Extension=\"svg\" ContentType=\"image/svg+xml\"/><Default Extension=\"webp\" ContentType=\"image/webp\"/><Override PartName=\"/ppt/presentation.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml\"/><Override PartName=\"/ppt/slideMasters/slideMaster1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml\"/><Override PartName=\"/ppt/slideLayouts/slideLayout1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml\"/><Override PartName=\"/ppt/theme/theme1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/><Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/><Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>{ct_over}</Types>");
    pkg.add("[Content_Types].xml", ct.as_bytes())?;
    let _ = Error::Format(String::new());
    pkg.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let mut p = Presentation::default();
        p.title = "Deck".into();
        if let Some(t) = p.slides[0].elements[0].text_mut() {
            t.paras[0] = TextPara::new("Hello");
            t.paras[0].runs[0].bold = true;
        }
        let mut s = p.new_slide(Layout::TitleAndContent);
        if let Some(t) = s.elements[1].text_mut() {
            t.paras = vec![
                TextPara { bullet: Some(Bullet::Char("•".into())), ..TextPara::new("Point one") },
                TextPara { level: 1, bullet: Some(Bullet::Char("•".into())), ..TextPara::new("Sub point") },
            ];
        }
        s.notes = "Speaker notes".into();
        s.transition.kind = TransitionKind::Fade;
        let id = p.id();
        s.elements.push(El {
            id,
            x: 100.0,
            y: 100.0,
            w: 200.0,
            h: 100.0,
            rot: 30.0,
            flip_h: false,
            flip_v: false,
            placeholder: None,
            name: String::new(),
            content: Content::Shape(Shape {
                geom: Geom::Ellipse,
                custom: vec![],
                fill: Fill::Solid(Paint::theme(ThemeSlot::Accent2)),
                stroke: None,
                text: TextBody::plain("In shape"),
                textbox: false,
            }),
        });
        let id = p.id();
        s.elements.push(El {
            id,
            x: 400.0,
            y: 300.0,
            w: 400.0,
            h: 200.0,
            rot: 0.0,
            flip_h: false,
            flip_v: false,
            placeholder: None,
            name: String::new(),
            content: Content::Table(SlideTable::new(2, 3, 400.0, 200.0)),
        });
        let id = p.id();
        s.elements.push(El {
            id,
            x: 700.0,
            y: 100.0,
            w: 400.0,
            h: 300.0,
            rot: 0.0,
            flip_h: false,
            flip_v: false,
            placeholder: None,
            name: String::new(),
            content: Content::Chart(ChartData::sample()),
        });
        p.slides.push(s);
        let bytes = write(&p).unwrap();
        let back = read(&bytes).unwrap();
        assert_eq!(back.title, "Deck");
        assert_eq!(back.slides.len(), 2);
        let t0 = back.slides[0].elements[0].text().unwrap();
        assert_eq!(t0.text(), "Hello");
        assert!(t0.paras[0].runs[0].bold);
        let s1 = &back.slides[1];
        assert_eq!(s1.notes, "Speaker notes");
        assert_eq!(s1.transition.kind, TransitionKind::Fade);
        let body = s1.elements[1].text().unwrap();
        assert_eq!(body.paras[1].level, 1);
        assert!(body.paras[0].bullet.is_some());
        let shape = &s1.elements[2];
        assert!((shape.rot - 30.0).abs() < 0.01);
        assert!(matches!(&shape.content, Content::Shape(sh) if sh.geom == Geom::Ellipse && sh.fill == Fill::Solid(Paint::theme(ThemeSlot::Accent2))));
        assert!(matches!(&s1.elements[3].content, Content::Table(t) if t.cells.len() == 2 && t.cols.len() == 3));
        assert!(matches!(&s1.elements[4].content, Content::Chart(c) if c.series.len() == 2 && c.categories.len() == 4));
    }
}
