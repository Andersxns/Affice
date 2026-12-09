//! PDF export and printing. Pages are painted by the same code that draws them on screen, into a
//! hidden layer; the recorded shapes are then written as PDF drawing operators, with the fonts
//! subset and embedded so the text stays sharp, selectable and searchable.

use crate::images::ImageCache;
use crate::theme::FONT_FILES;
use eframe::egui::{
    self,
    epaint::{ClippedShape, ColorMode, PathStroke, TextShape},
    layers::ShapeIdx,
    pos2, Color32, FontFamily, Pos2, Rect, Shape, Stroke, StrokeKind, TextureId, Vec2,
};
use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect as PRect, Ref, Str};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::sync::Arc;

/// One page: its paper size in points, the area of the recorded drawing that fills it, and the drawing.
pub struct Page {
    pub size: Vec2,
    pub area: Rect,
    pub shapes: Vec<ClippedShape>,
}

/// Runs `f` with a painter whose output is captured instead of shown.
pub fn record(ctx: &egui::Context, area: Rect, f: impl FnOnce(&egui::Painter)) -> Vec<ClippedShape> {
    let layer = egui::LayerId::new(egui::Order::Background, egui::Id::new("pdf-record"));
    let start = ctx.graphics_mut(|g| g.entry(layer).next_idx().0);
    f(&egui::Painter::new(ctx.clone(), layer, area));
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        let out: Vec<ClippedShape> = list.all_entries().skip(start).cloned().collect();
        for i in start..list.next_idx().0 {
            list.reset_shape(ShapeIdx(i));
        }
        out
    })
}

/// Draws recorded pages scaled into `rect` (used by the print preview).
pub fn preview(painter: &egui::Painter, page: &Page, rect: Rect) {
    painter.rect_filled(rect, 0.0, Color32::WHITE);
    let k = rect.width() / page.area.width();
    let t = egui::emath::TSTransform::new(rect.min.to_vec2() - page.area.min.to_vec2() * k, k);
    let p = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    for cs in &page.shapes {
        let mut s = cs.shape.clone();
        s.transform(t);
        p.with_clip_rect(t.mul_rect(cs.clip_rect).intersect(p.clip_rect())).add(s);
    }
}

struct FontUse {
    name: &'static str,
    data: &'static [u8],
    face: ttf_parser::Face<'static>,
    remap: subsetter::GlyphRemapper,
    /// New glyph id -> (character, width in 1/1000 em).
    glyphs: BTreeMap<u16, (char, f32)>,
}

struct Writer<'a> {
    pdf: Pdf,
    next: i32,
    fonts: Vec<FontUse>,
    font_ix: HashMap<&'static str, usize>,
    alphas: BTreeSet<(bool, u8)>,
    images: Vec<(Ref, Arc<[u8]>)>,
    cache: &'a ImageCache,
}

fn family_name(f: &FontFamily) -> &str {
    match f {
        FontFamily::Proportional => "Inter",
        FontFamily::Monospace => "Mono",
        FontFamily::Name(n) if &**n == "UI Bold" => "Inter Bold",
        FontFamily::Name(n) => n,
    }
}

fn rgba(c: Color32) -> ([f32; 3], u8) {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    ([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0], a)
}

impl<'a> Writer<'a> {
    fn alloc(&mut self) -> Ref {
        self.next += 1;
        Ref::new(self.next)
    }

    fn font(&mut self, name: &str) -> Option<usize> {
        if let Some(&i) = self.font_ix.get(name) {
            return Some(i);
        }
        let &(key, data) = FONT_FILES.iter().find(|(n, _)| *n == name)?;
        let face = ttf_parser::Face::parse(data, 0).ok()?;
        self.fonts.push(FontUse { name: key, data, face, remap: subsetter::GlyphRemapper::new(), glyphs: BTreeMap::new() });
        self.font_ix.insert(key, self.fonts.len() - 1);
        Some(self.fonts.len() - 1)
    }

    /// The font and new glyph id to draw `ch` with, falling back to DejaVu Sans.
    fn glyph(&mut self, family: &str, ch: char) -> Option<(usize, u16)> {
        for name in [family, "DejaVu"] {
            let Some(fi) = self.font(name) else { continue };
            let f = &mut self.fonts[fi];
            if let Some(g) = f.face.glyph_index(ch) {
                let new = f.remap.remap(g.0);
                let upem = f.face.units_per_em() as f32;
                let w = f.face.glyph_hor_advance(g).unwrap_or(0) as f32 * 1000.0 / upem;
                f.glyphs.entry(new).or_insert((ch, w));
                return Some((fi, new));
            }
        }
        None
    }

    fn fill(&mut self, c: &mut Content, col: Color32) -> bool {
        let (rgb, a) = rgba(col);
        if a == 0 {
            return false;
        }
        c.set_fill_rgb(rgb[0], rgb[1], rgb[2]);
        if a < 255 {
            self.alphas.insert((false, a));
            c.set_parameters(Name(format!("F{a}").as_bytes()));
        }
        true
    }

    fn stroke(&mut self, c: &mut Content, s: Stroke) -> bool {
        let (rgb, a) = rgba(s.color);
        if a == 0 || s.width <= 0.0 {
            return false;
        }
        c.set_stroke_rgb(rgb[0], rgb[1], rgb[2]);
        c.set_line_width(s.width);
        if a < 255 {
            self.alphas.insert((true, a));
            c.set_parameters(Name(format!("S{a}").as_bytes()));
        }
        true
    }

    fn shape(&mut self, c: &mut Content, s: &Shape) {
        match s {
            Shape::Noop | Shape::Callback(_) => {}
            Shape::Vec(v) => {
                for s in v {
                    self.shape(c, s);
                }
            }
            Shape::Rect(r) => {
                if let Some(b) = &r.brush {
                    self.image(c, b.fill_texture_id, [r.rect.left_top(), r.rect.right_top(), r.rect.left_bottom()], b.uv);
                    return;
                }
                let rad = r.corner_radius.average();
                c.save_state();
                if self.fill(c, r.fill) {
                    rect_path(c, r.rect, rad);
                    c.fill_nonzero();
                }
                if self.stroke(c, r.stroke) {
                    let w = r.stroke.width / 2.0;
                    let rr = match r.stroke_kind {
                        StrokeKind::Inside => r.rect.shrink(w),
                        StrokeKind::Outside => r.rect.expand(w),
                        StrokeKind::Middle => r.rect,
                    };
                    rect_path(c, rr, rad);
                    c.stroke();
                }
                c.restore_state();
            }
            Shape::Circle(e) => self.ellipse(c, e.center, Vec2::splat(e.radius), e.fill, e.stroke),
            Shape::Ellipse(e) => self.ellipse(c, e.center, e.radius, e.fill, e.stroke),
            Shape::LineSegment { points, stroke } => {
                c.save_state();
                if self.stroke(c, *stroke) {
                    c.move_to(points[0].x, points[0].y);
                    c.line_to(points[1].x, points[1].y);
                    c.stroke();
                }
                c.restore_state();
            }
            Shape::Path(p) => {
                if p.points.len() < 2 {
                    return;
                }
                c.save_state();
                let fill = p.closed && self.fill(c, p.fill);
                let stroke = self.path_stroke(c, &p.stroke);
                if fill || stroke {
                    c.move_to(p.points[0].x, p.points[0].y);
                    for q in &p.points[1..] {
                        c.line_to(q.x, q.y);
                    }
                    if p.closed {
                        c.close_path();
                    }
                    paint_op(c, fill, stroke);
                }
                c.restore_state();
            }
            Shape::QuadraticBezier(q) => {
                let [a, b, d] = q.points;
                c.save_state();
                let fill = q.closed && self.fill(c, q.fill);
                let stroke = self.path_stroke(c, &q.stroke);
                c.move_to(a.x, a.y);
                let c1 = a + (b - a) * (2.0 / 3.0);
                let c2 = d + (b - d) * (2.0 / 3.0);
                c.cubic_to(c1.x, c1.y, c2.x, c2.y, d.x, d.y);
                if q.closed {
                    c.close_path();
                }
                paint_op(c, fill, stroke);
                c.restore_state();
            }
            Shape::CubicBezier(q) => {
                let [a, b, d, e] = q.points;
                c.save_state();
                let fill = q.closed && self.fill(c, q.fill);
                let stroke = self.path_stroke(c, &q.stroke);
                c.move_to(a.x, a.y);
                c.cubic_to(b.x, b.y, d.x, d.y, e.x, e.y);
                if q.closed {
                    c.close_path();
                }
                paint_op(c, fill, stroke);
                c.restore_state();
            }
            Shape::Mesh(m) => {
                if m.texture_id != TextureId::default() && m.vertices.len() == 4 {
                    let v = &m.vertices;
                    // vertices of add_rect_with_uv: left-top, right-top, left-bottom, right-bottom
                    let (u0, u1) = (v[0].uv.x, v[1].uv.x);
                    let (v0, v1) = (v[0].uv.y, v[2].uv.y);
                    self.image(c, m.texture_id, [v[0].pos, v[1].pos, v[2].pos], Rect::from_min_max(pos2(u0, v0), pos2(u1, v1)));
                    return;
                }
                c.save_state();
                for t in m.indices.chunks_exact(3) {
                    let [a, b, d] = [t[0], t[1], t[2]].map(|i| m.vertices[i as usize]);
                    if self.fill(c, a.color) {
                        c.move_to(a.pos.x, a.pos.y);
                        c.line_to(b.pos.x, b.pos.y);
                        c.line_to(d.pos.x, d.pos.y);
                        c.close_path();
                        c.fill_nonzero();
                    }
                }
                c.restore_state();
            }
            Shape::Text(t) => self.text(c, t),
        }
    }

    fn path_stroke(&mut self, c: &mut Content, s: &PathStroke) -> bool {
        let col = match &s.color {
            ColorMode::Solid(col) => *col,
            ColorMode::UV(_) => Color32::GRAY,
        };
        self.stroke(c, Stroke::new(s.width, col))
    }

    fn ellipse(&mut self, c: &mut Content, ctr: Pos2, r: Vec2, fill: Color32, stroke: Stroke) {
        c.save_state();
        let f = self.fill(c, fill);
        let s = self.stroke(c, stroke);
        if f || s {
            ellipse_path(c, ctr, r);
            paint_op(c, f, s);
        }
        c.restore_state();
    }

    /// Places an image given the on-page positions of its top-left, top-right and bottom-left corners
    /// for the part `uv` of it; anything outside `uv` is clipped away.
    fn image(&mut self, c: &mut Content, tex: TextureId, corners: [Pos2; 3], uv: Rect) {
        let Some(bytes) = self.cache.bytes_of(tex) else { return };
        let idx = match self.images.iter().position(|(_, b)| Arc::ptr_eq(b, &bytes)) {
            Some(i) => i,
            None => {
                let r = self.alloc();
                self.images.push((r, bytes));
                self.images.len() - 1
            }
        };
        let [a, b, d] = corners;
        let (du, dv) = ((uv.max.x - uv.min.x).max(1e-6), (uv.max.y - uv.min.y).max(1e-6));
        let ex = (b - a) / du;
        let ey = (d - a) / dv;
        let at = |u: f32, v: f32| a + ex * (u - uv.min.x) + ey * (v - uv.min.y);
        let (tl, tr, bl) = (at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0));
        c.save_state();
        // clip to the visible quad
        let e = b + (d - a);
        c.move_to(a.x, a.y);
        c.line_to(b.x, b.y);
        c.line_to(e.x, e.y);
        c.line_to(d.x, d.y);
        c.close_path();
        c.clip_nonzero();
        c.end_path();
        let x = tr - tl;
        let y = tl - bl;
        c.transform([x.x, x.y, y.x, y.y, bl.x, bl.y]);
        c.x_object(Name(format!("Im{idx}").as_bytes()));
        c.restore_state();
    }

    fn text(&mut self, c: &mut Content, t: &TextShape) {
        let g = &t.galley;
        let job = &g.job;
        let chars: Vec<(usize, char)> = job.text.char_indices().collect();
        let mut ci = 0;
        c.save_state();
        if t.angle != 0.0 {
            let (s, co) = t.angle.sin_cos();
            let p = t.pos;
            c.transform([co, s, -s, co, p.x - (co * p.x - s * p.y), p.y - (s * p.x + co * p.y)]);
        }
        let mut cur_font: Option<(usize, f32)> = None;
        let mut in_text = false;
        for placed in &g.rows {
            let row = &placed.row;
            let row_top = t.pos.y + placed.pos.y;
            for gl in &row.glyphs {
                while ci < chars.len() && chars[ci].1 != gl.chr {
                    ci += 1;
                }
                let byte = chars.get(ci).map(|x| x.0).unwrap_or(usize::MAX);
                ci += 1;
                let Some(sec) = job.sections.iter().find(|s| s.byte_range.contains(&byte)).or(job.sections.last()) else { continue };
                let fmt = &sec.format;
                let mut col = fmt.color;
                if col == Color32::PLACEHOLDER {
                    col = t.fallback_color;
                }
                if let Some(o) = t.override_text_color {
                    col = o;
                }
                if t.opacity_factor < 1.0 {
                    col = col.gamma_multiply(t.opacity_factor);
                }
                let base = t.pos + placed.pos.to_vec2() + gl.pos.to_vec2();
                let x0 = base.x;
                let x1 = base.x + gl.advance_width;
                // decorations are drawn outside the text object
                let deco = fmt.background != Color32::TRANSPARENT || fmt.underline.width > 0.0 || fmt.strikethrough.width > 0.0;
                if deco {
                    if in_text {
                        c.end_text();
                        in_text = false;
                        cur_font = None;
                    }
                    if fmt.background != Color32::TRANSPARENT && self.fill(c, fmt.background) {
                        c.rect(x0, row_top, x1 - x0, row.size.y);
                        c.fill_nonzero();
                    }
                    let size = fmt.font_id.size;
                    for (st, y) in [(fmt.underline, base.y + size * 0.12), (fmt.strikethrough, base.y - size * 0.28)] {
                        if st.width > 0.0 {
                            let col = if st.color == Color32::PLACEHOLDER { col } else { st.color };
                            if self.stroke(c, Stroke::new(st.width, col)) {
                                c.move_to(x0, y);
                                c.line_to(x1, y);
                                c.stroke();
                            }
                        }
                    }
                }
                if gl.chr.is_whitespace() || gl.chr.is_control() {
                    continue;
                }
                let fam = family_name(&fmt.font_id.family).to_string();
                let Some((fi, gid)) = self.glyph(&fam, gl.chr) else { continue };
                if !in_text {
                    c.begin_text();
                    in_text = true;
                }
                let size = fmt.font_id.size;
                if cur_font != Some((fi, size)) {
                    c.set_font(Name(format!("F{fi}").as_bytes()), 1.0);
                    cur_font = Some((fi, size));
                }
                self.fill(c, col);
                let skew = if fmt.italics { size * 0.2 } else { 0.0 };
                c.set_text_matrix([size, 0.0, skew, -size, base.x, base.y]);
                c.show(Str(&gid.to_be_bytes()));
            }
        }
        if in_text {
            c.end_text();
        }
        c.restore_state();
    }

    fn write_fonts(&mut self) -> Vec<Ref> {
        let mut refs = Vec::new();
        let fonts = std::mem::take(&mut self.fonts);
        for (i, f) in fonts.iter().enumerate() {
            let [t0, cid, desc, file, cmap] = [(); 5].map(|_| self.alloc());
            refs.push(t0);
            let cff = f.face.tables().cff.is_some();
            let tag: String = (0..6).map(|k| (b'A' + ((i * 7 + k * 3) % 26) as u8) as char).collect();
            let ps = f.name.replace(' ', "-");
            let base = format!("{tag}+{ps}");
            let sub = subsetter::subset(f.data, 0, &f.remap).unwrap_or_default();
            self.pdf.type0_font(t0).base_font(Name(base.as_bytes())).encoding_predefined(Name(b"Identity-H")).descendant_font(cid).to_unicode(cmap);
            let info = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 };
            let mut cf = self.pdf.cid_font(cid);
            cf.subtype(if cff { CidFontType::Type0 } else { CidFontType::Type2 })
                .base_font(Name(base.as_bytes()))
                .system_info(info)
                .font_descriptor(desc)
                .default_width(0.0);
            if !cff {
                cf.cid_to_gid_map_predefined(Name(b"Identity"));
            }
            {
                let mut w = cf.widths();
                for (g, (_, wd)) in &f.glyphs {
                    w.consecutive(*g, [*wd]);
                }
            }
            cf.finish();
            let upem = f.face.units_per_em() as f32;
            let k = 1000.0 / upem;
            let bb = f.face.global_bounding_box();
            let mut flags = FontFlags::NON_SYMBOLIC;
            if f.name.contains("Italic") {
                flags |= FontFlags::ITALIC;
            }
            if f.name.starts_with("Caladea") {
                flags |= FontFlags::SERIF;
            }
            if f.name == "Mono" {
                flags |= FontFlags::FIXED_PITCH;
            }
            let mut d = self.pdf.font_descriptor(desc);
            d.name(Name(base.as_bytes()))
                .flags(flags)
                .bbox(PRect::new(bb.x_min as f32 * k, bb.y_min as f32 * k, bb.x_max as f32 * k, bb.y_max as f32 * k))
                .italic_angle(f.face.italic_angle())
                .ascent(f.face.ascender() as f32 * k)
                .descent(f.face.descender() as f32 * k)
                .cap_height(f.face.capital_height().unwrap_or(f.face.ascender()) as f32 * k)
                .stem_v(if f.name.contains("Bold") { 140.0 } else { 80.0 });
            if cff {
                d.font_file3(file);
            } else {
                d.font_file2(file);
            }
            d.finish();
            let z = deflate(&sub);
            let mut st = self.pdf.stream(file, &z);
            st.filter(Filter::FlateDecode);
            if cff {
                st.pair(Name(b"Subtype"), Name(b"OpenType"));
            }
            st.finish();
            let mut cm = UnicodeCmap::new(Name(b"Custom"), info);
            for (g, (ch, _)) in &f.glyphs {
                cm.pair(*g, *ch);
            }
            let data = cm.finish();
            self.pdf.cmap(cmap, &data);
        }
        self.fonts = fonts;
        refs
    }

    fn write_images(&mut self) {
        let images = std::mem::take(&mut self.images);
        for (r, bytes) in &images {
            let Ok(img) = image::load_from_memory(bytes) else {
                // keep the reference valid with a 1x1 white pixel
                let mut x = self.pdf.image_xobject(*r, &[255, 255, 255]);
                x.width(1).height(1).color_space().device_rgb();
                x.bits_per_component(8);
                continue;
            };
            let img = if img.width() > 4000 || img.height() > 4000 { img.thumbnail(4000, 4000) } else { img };
            let (w, h) = (img.width() as i32, img.height() as i32);
            let is_jpeg = bytes.starts_with(&[0xFF, 0xD8]) && (w, h) == (img.width() as i32, img.height() as i32);
            let gray = matches!(img.color(), image::ColorType::L8);
            if is_jpeg && matches!(img.color(), image::ColorType::Rgb8 | image::ColorType::L8) {
                let mut x = self.pdf.image_xobject(*r, bytes);
                x.filter(Filter::DctDecode);
                x.width(w).height(h).bits_per_component(8);
                if gray {
                    x.color_space().device_gray();
                } else {
                    x.color_space().device_rgb();
                }
                continue;
            }
            let rgba = img.to_rgba8();
            let rgb: Vec<u8> = rgba.pixels().flat_map(|p| [p[0], p[1], p[2]]).collect();
            let has_alpha = rgba.pixels().any(|p| p[3] < 255);
            let mask = if has_alpha {
                let m = self.alloc();
                let a: Vec<u8> = rgba.pixels().map(|p| p[3]).collect();
                let z = deflate(&a);
                let mut x = self.pdf.image_xobject(m, &z);
                x.filter(Filter::FlateDecode);
                x.width(w).height(h).bits_per_component(8);
                x.color_space().device_gray();
                Some(m)
            } else {
                None
            };
            let z = deflate(&rgb);
            let mut x = self.pdf.image_xobject(*r, &z);
            x.filter(Filter::FlateDecode);
            x.width(w).height(h).bits_per_component(8);
            x.color_space().device_rgb();
            if let Some(m) = mask {
                x.s_mask(m);
            }
        }
        self.images = images;
    }
}

fn paint_op(c: &mut Content, fill: bool, stroke: bool) {
    match (fill, stroke) {
        (true, true) => {
            c.fill_nonzero_and_stroke();
        }
        (true, false) => {
            c.fill_nonzero();
        }
        (false, true) => {
            c.stroke();
        }
        _ => {
            c.end_path();
        }
    }
}

const KAPPA: f32 = 0.552_284_8;

fn ellipse_path(c: &mut Content, o: Pos2, r: Vec2) {
    let (kx, ky) = (r.x * KAPPA, r.y * KAPPA);
    c.move_to(o.x + r.x, o.y);
    c.cubic_to(o.x + r.x, o.y + ky, o.x + kx, o.y + r.y, o.x, o.y + r.y);
    c.cubic_to(o.x - kx, o.y + r.y, o.x - r.x, o.y + ky, o.x - r.x, o.y);
    c.cubic_to(o.x - r.x, o.y - ky, o.x - kx, o.y - r.y, o.x, o.y - r.y);
    c.cubic_to(o.x + kx, o.y - r.y, o.x + r.x, o.y - ky, o.x + r.x, o.y);
    c.close_path();
}

fn rect_path(c: &mut Content, r: Rect, rad: f32) {
    let rad = rad.min(r.width() / 2.0).min(r.height() / 2.0);
    if rad < 0.5 {
        c.rect(r.min.x, r.min.y, r.width(), r.height());
        return;
    }
    let k = rad * (1.0 - KAPPA);
    let (l, t, rt, b) = (r.min.x, r.min.y, r.max.x, r.max.y);
    c.move_to(l + rad, t);
    c.line_to(rt - rad, t);
    c.cubic_to(rt - k, t, rt, t + k, rt, t + rad);
    c.line_to(rt, b - rad);
    c.cubic_to(rt, b - k, rt - k, b, rt - rad, b);
    c.line_to(l + rad, b);
    c.cubic_to(l + k, b, l, b - k, l, b - rad);
    c.line_to(l, t + rad);
    c.cubic_to(l, t + k, l + k, t, l + rad, t);
    c.close_path();
}

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(data);
    e.finish().unwrap_or_default()
}

/// Writes the pages as a PDF file.
pub fn write(pages: &[Page], cache: &ImageCache, title: &str) -> Vec<u8> {
    let mut w = Writer { pdf: Pdf::new(), next: 0, fonts: Vec::new(), font_ix: HashMap::new(), alphas: BTreeSet::new(), images: Vec::new(), cache };
    let catalog = w.alloc();
    let tree = w.alloc();
    let info = w.alloc();
    let mut contents = Vec::new();
    for page in pages {
        let mut c = Content::new();
        let s = page.size.x / page.area.width().max(1.0);
        c.transform([s, 0.0, 0.0, -s, -page.area.min.x * s, page.size.y + page.area.min.y * s]);
        for cs in &page.shapes {
            if matches!(cs.shape, Shape::Noop) {
                continue;
            }
            let clip = cs.clip_rect.intersect(page.area.expand(2.0));
            if !clip.is_positive() || !cs.shape.visual_bounding_rect().intersects(clip) {
                continue;
            }
            c.save_state();
            c.rect(clip.min.x, clip.min.y, clip.width(), clip.height());
            c.clip_nonzero();
            c.end_path();
            w.shape(&mut c, &cs.shape);
            c.restore_state();
        }
        contents.push(c.finish());
    }
    let font_refs = w.write_fonts();
    w.write_images();
    let gs: Vec<((bool, u8), Ref)> = w.alphas.clone().into_iter().map(|k| (k, w.alloc())).collect();
    for ((stroke, a), r) in &gs {
        let mut g = w.pdf.ext_graphics(*r);
        if *stroke {
            g.stroking_alpha(*a as f32 / 255.0);
        } else {
            g.non_stroking_alpha(*a as f32 / 255.0);
        }
    }
    let images: Vec<Ref> = w.images.iter().map(|(r, _)| *r).collect();
    let mut page_refs = Vec::new();
    for (page, data) in pages.iter().zip(contents) {
        let pr = w.alloc();
        let cr = w.alloc();
        page_refs.push(pr);
        let z = deflate(&data);
        w.pdf.stream(cr, &z).filter(Filter::FlateDecode);
        let mut p = w.pdf.page(pr);
        p.media_box(PRect::new(0.0, 0.0, page.size.x, page.size.y)).parent(tree).contents(cr);
        let mut res = p.resources();
        {
            let mut f = res.fonts();
            for (i, r) in font_refs.iter().enumerate() {
                f.pair(Name(format!("F{i}").as_bytes()), *r);
            }
        }
        {
            let mut x = res.x_objects();
            for (i, r) in images.iter().enumerate() {
                x.pair(Name(format!("Im{i}").as_bytes()), *r);
            }
        }
        {
            let mut g = res.ext_g_states();
            for ((stroke, a), r) in &gs {
                g.pair(Name(format!("{}{a}", if *stroke { 'S' } else { 'F' }).as_bytes()), *r);
            }
        }
    }
    let n = page_refs.len() as i32;
    w.pdf.pages(tree).kids(page_refs).count(n);
    w.pdf.catalog(catalog).pages(tree);
    w.pdf.document_info(info).title(pdf_writer::TextStr(title)).creator(pdf_writer::TextStr("Affice"));
    w.pdf.finish()
}

/// Paper sizes in points.
pub const LETTER: Vec2 = Vec2::new(612.0, 792.0);
pub const A4: Vec2 = Vec2::new(595.0, 842.0);

/// Printers known to the system print service (CUPS on Linux and macOS). Empty elsewhere.
pub fn printers() -> Vec<String> {
    if cfg!(windows) {
        return Vec::new();
    }
    let Ok(out) = std::process::Command::new("lpstat").arg("-e").output() else { return Vec::new() };
    String::from_utf8_lossy(&out.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

/// Sends a PDF to a printer through the system print service.
pub fn send_to_printer(path: &std::path::Path, printer: &str, copies: u32, range: Option<(usize, usize)>) -> Result<(), String> {
    let mut cmd = std::process::Command::new("lp");
    cmd.arg("-d").arg(printer).arg("-n").arg(copies.max(1).to_string());
    if let Some((a, b)) = range {
        cmd.arg("-P").arg(format!("{a}-{b}"));
    }
    let out = cmd.arg(path).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Opens a file with the program the system uses for it.
pub fn open_with_system(path: &std::path::Path) -> Result<(), String> {
    let r = if cfg!(windows) {
        std::process::Command::new("cmd").args(["/C", "start", ""]).arg(path).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(path).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(path).spawn()
    };
    r.map(|_| ()).map_err(|e| e.to_string())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Paper {
    Letter,
    A4,
}

impl Paper {
    pub fn size(self, landscape: bool) -> Vec2 {
        let s = match self {
            Paper::Letter => LETTER,
            Paper::A4 => A4,
        };
        if landscape {
            Vec2::new(s.y, s.x)
        } else {
            s
        }
    }
}

/// What part of a workbook to print.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SheetScope {
    Active,
    Workbook,
    Selection,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fit {
    None,
    Sheet,
    Columns,
    Rows,
}

/// How slides are put on paper.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlideLayout {
    Full,
    Notes,
    Handouts(usize),
}

/// The choices on the Print page.
#[derive(Clone, PartialEq, Debug)]
pub struct PrintOptions {
    pub copies: u32,
    pub printer: usize,
    /// Pages to print, 1-based and inclusive; `None` prints them all.
    pub range: Option<(usize, usize)>,
    pub paper: Paper,
    pub landscape: bool,
    pub scope: SheetScope,
    pub fit: Fit,
    pub gridlines: bool,
    pub headings: bool,
    pub slides: SlideLayout,
}

impl Default for PrintOptions {
    fn default() -> Self {
        PrintOptions {
            copies: 1,
            printer: 0,
            range: None,
            paper: Paper::Letter,
            landscape: false,
            scope: SheetScope::Active,
            fit: Fit::None,
            gridlines: false,
            headings: false,
            slides: SlideLayout::Full,
        }
    }
}
