//! Pages for printing and PDF export.

use super::layout::{self, page_top, PX_PER_PT};
use super::DocTab;
use crate::images::ImageCache;
use crate::pdf;
use crate::theme::c32;
use affice_docs::model::Block;
use eframe::egui::{self, pos2, vec2, Color32, Rect};

impl DocTab {
    /// Lays the document out at actual size and records each page.
    pub fn print_pages(&self, ctx: &egui::Context, images: &mut ImageCache) -> Vec<pdf::Page> {
        let k = PX_PER_PT;
        let l = ctx.fonts_mut(|f| layout::layout(&self.doc, k, f));
        let page_fill = self.doc.settings.page_color.map(c32).unwrap_or(Color32::WHITE);
        let mut out = Vec::new();
        for pg in 0..l.pages {
            let r = Rect::from_min_size(pos2(0.0, page_top(&l, pg)), vec2(l.page_w, l.page_h));
            let shapes = pdf::record(ctx, r, |painter| {
                if page_fill != Color32::WHITE {
                    painter.rect_filled(r, 0.0, page_fill);
                }
                if !self.doc.settings.watermark.is_empty() {
                    let g = painter.layout_no_wrap(
                        self.doc.settings.watermark.clone(),
                        egui::FontId::new(72.0 * k, crate::theme::family("Carlito", true, false).0),
                        Color32::from_black_alpha(22),
                    );
                    let angle = -0.6f32;
                    let rot = egui::emath::Rot2::from_angle(angle);
                    let pos = r.center() - rot * (g.size() / 2.0);
                    painter.add(egui::epaint::TextShape::new(pos, g, Color32::BLACK).with_angle(angle));
                }
                for d in &l.decos {
                    match d {
                        layout::Deco::Fill(dr, c) if dr.intersects(r) => {
                            painter.rect_filled(*dr, 0.0, *c);
                        }
                        layout::Deco::Line(a, b, s) if r.contains(*a) || r.contains(*b) => {
                            painter.line_segment([*a, *b], *s);
                        }
                        layout::Deco::Image(bi, ir) if ir.intersects(r) => {
                            if let Some(Block::Image(img)) = self.doc.blocks.get(*bi) {
                                if let Some(tex) = images.get(ctx, &img.data) {
                                    painter.image(tex.id(), *ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                }
                            }
                        }
                        layout::Deco::Galley(pos, g) if r.contains(*pos) => {
                            painter.galley(*pos, g.clone(), Color32::BLACK);
                        }
                        _ => {}
                    }
                }
                for pb in l.paras.iter().filter(|pb| pb.frags.iter().any(|f| f.page == pg)) {
                    layout::paint_para(painter, vec2(0.0, 0.0), pb, k);
                }
            });
            out.push(pdf::Page { size: vec2(l.page_w, l.page_h) / k, area: r, shapes });
        }
        out
    }
}
