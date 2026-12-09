//! A small chart painter shared by spreadsheets and presentations.

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Column,
    Bar,
    Line,
    Area,
    Pie,
    Scatter,
}

pub struct Chart<'a> {
    pub kind: Kind,
    pub title: &'a str,
    pub categories: &'a [String],
    pub series: &'a [(String, Vec<f64>)],
    pub legend: bool,
    pub colors: &'a [Color32],
    pub text: Color32,
    pub grid: Color32,
    pub background: Option<Color32>,
}

pub const DEFAULT_COLORS: [Color32; 6] = [
    Color32::from_rgb(0x2f, 0x5d, 0x8a),
    Color32::from_rgb(0xc0, 0x63, 0x2b),
    Color32::from_rgb(0x4b, 0x7f, 0x3a),
    Color32::from_rgb(0x7a, 0x5a, 0x9e),
    Color32::from_rgb(0x2b, 0x8a, 0x8a),
    Color32::from_rgb(0xa3, 0x3b, 0x3b),
];

fn nice_step(range: f64, ticks: f64) -> f64 {
    if range <= 0.0 || !range.is_finite() {
        return 1.0;
    }
    let raw = range / ticks;
    let mag = 10f64.powf(raw.log10().floor());
    let n = raw / mag;
    let f = if n < 1.5 {
        1.0
    } else if n < 3.0 {
        2.0
    } else if n < 7.0 {
        5.0
    } else {
        10.0
    };
    f * mag
}

fn fmt_num(v: f64) -> String {
    let a = v.abs();
    if a >= 1e9 {
        format!("{:.1}B", v / 1e9)
    } else if a >= 1e6 {
        format!("{:.1}M", v / 1e6)
    } else if a >= 1e4 {
        format!("{:.0}k", v / 1e3)
    } else if v.fract().abs() < 1e-9 {
        format!("{v:.0}")
    } else {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

pub fn paint(p: &Painter, rect: Rect, c: &Chart, scale: f32) {
    let fs = (11.0 * scale).max(4.0);
    let font = FontId::proportional(fs);
    if let Some(bg) = c.background {
        p.rect_filled(rect, 0.0, bg);
    }
    let color = |i: usize| c.colors.get(i % c.colors.len().max(1)).copied().unwrap_or(DEFAULT_COLORS[i % 6]);
    let mut area = rect.shrink(8.0 * scale);
    if !c.title.is_empty() {
        p.text(pos2(area.center().x, area.top()), Align2::CENTER_TOP, c.title, FontId::proportional(fs * 1.25), c.text);
        area.min.y += fs * 1.25 + 8.0 * scale;
    }
    let legend_items: Vec<(String, Color32)> = if c.kind == Kind::Pie {
        c.categories.iter().enumerate().map(|(i, s)| (s.clone(), color(i))).collect()
    } else {
        c.series.iter().enumerate().map(|(i, s)| (s.0.clone(), color(i))).collect()
    };
    if c.legend && !legend_items.is_empty() {
        let h = fs + 6.0 * scale;
        let mut x = area.left();
        let y = area.bottom() - h / 2.0;
        let total: f32 = legend_items.iter().map(|(s, _)| s.chars().count() as f32 * fs * 0.55 + fs * 2.2).sum();
        if total < area.width() {
            x = area.center().x - total / 2.0;
        }
        for (name, col) in &legend_items {
            p.rect_filled(Rect::from_center_size(pos2(x + fs * 0.4, y), vec2(fs * 0.7, fs * 0.7)), 1.0, *col);
            let r = p.text(pos2(x + fs * 1.1, y), Align2::LEFT_CENTER, name, font.clone(), c.text);
            x = r.right() + fs * 1.1;
        }
        area.max.y -= h + 4.0 * scale;
    }
    if area.width() < 10.0 || area.height() < 10.0 {
        return;
    }
    if c.kind == Kind::Pie {
        let vals: Vec<f64> = c.series.first().map(|s| s.1.iter().map(|v| v.max(0.0)).collect()).unwrap_or_default();
        let total: f64 = vals.iter().sum();
        if total <= 0.0 {
            return;
        }
        let r = area.width().min(area.height()) / 2.0 - 2.0;
        let center = area.center();
        let mut a0 = -std::f64::consts::FRAC_PI_2;
        for (i, v) in vals.iter().enumerate() {
            let a1 = a0 + v / total * std::f64::consts::TAU;
            let steps = ((a1 - a0) * 40.0).ceil().max(2.0) as usize;
            let mut pts = vec![center];
            for k in 0..=steps {
                let a = a0 + (a1 - a0) * k as f64 / steps as f64;
                pts.push(center + vec2(a.cos() as f32, a.sin() as f32) * r);
            }
            p.add(Shape::convex_polygon(pts, color(i), crate::theme::stroke(1.0, c.background.unwrap_or(Color32::WHITE))));
            a0 = a1;
        }
        return;
    }
    // value range
    let mut lo = 0f64;
    let mut hi = 0f64;
    for (_, vs) in c.series {
        for v in vs {
            if v.is_finite() {
                lo = lo.min(*v);
                hi = hi.max(*v);
            }
        }
    }
    if hi == lo {
        hi = lo + 1.0;
    }
    let step = nice_step(hi - lo, 5.0);
    let lo = (lo / step).floor() * step;
    let hi = (hi / step).ceil() * step;
    let horizontal = c.kind == Kind::Bar;
    let label_w = fmt_num(hi).len().max(fmt_num(lo).len()) as f32 * fs * 0.6 + 6.0 * scale;
    let plot = if horizontal {
        let cat_w = c.categories.iter().map(|s| s.chars().count()).max().unwrap_or(1).min(14) as f32 * fs * 0.55 + 6.0 * scale;
        Rect::from_min_max(pos2(area.left() + cat_w, area.top()), pos2(area.right() - 4.0, area.bottom() - fs - 4.0 * scale))
    } else {
        Rect::from_min_max(pos2(area.left() + label_w, area.top() + fs * 0.5), pos2(area.right() - 4.0, area.bottom() - fs - 6.0 * scale))
    };
    if plot.width() < 4.0 || plot.height() < 4.0 {
        return;
    }
    let vpos = |v: f64| -> f32 {
        let t = ((v - lo) / (hi - lo)) as f32;
        if horizontal {
            plot.left() + t * plot.width()
        } else {
            plot.bottom() - t * plot.height()
        }
    };
    let mut v = lo;
    while v <= hi + step * 0.5 {
        let q = vpos(v);
        if horizontal {
            p.vline(q, plot.y_range(), crate::theme::stroke(1.0, c.grid));
            p.text(pos2(q, plot.bottom() + 3.0 * scale), Align2::CENTER_TOP, fmt_num(v), font.clone(), c.text);
        } else {
            p.hline(plot.x_range(), q, crate::theme::stroke(1.0, c.grid));
            p.text(pos2(plot.left() - 4.0 * scale, q), Align2::RIGHT_CENTER, fmt_num(v), font.clone(), c.text);
        }
        v += step;
    }
    let n = c.categories.len().max(c.series.iter().map(|s| s.1.len()).max().unwrap_or(0)).max(1);
    let span = if horizontal { plot.height() } else { plot.width() };
    let band = span / n as f32;
    let cat_pos = |i: usize| -> f32 {
        if horizontal {
            plot.top() + band * (i as f32 + 0.5)
        } else {
            plot.left() + band * (i as f32 + 0.5)
        }
    };
    let skip = ((n as f32 * fs * 3.0) / span).ceil().max(1.0) as usize;
    for (i, cat) in c.categories.iter().enumerate() {
        if i % skip != 0 {
            continue;
        }
        let q = cat_pos(i);
        let label: String = cat.chars().take(14).collect();
        if horizontal {
            p.text(pos2(plot.left() - 4.0 * scale, q), Align2::RIGHT_CENTER, label, font.clone(), c.text);
        } else {
            p.text(pos2(q, plot.bottom() + 3.0 * scale), Align2::CENTER_TOP, label, font.clone(), c.text);
        }
    }
    let zero = vpos(0f64.clamp(lo, hi));
    let ns = c.series.len().max(1);
    match c.kind {
        Kind::Column | Kind::Bar => {
            let group = band * 0.75;
            let bw = group / ns as f32;
            for (si, (_, vs)) in c.series.iter().enumerate() {
                for (i, v) in vs.iter().enumerate() {
                    if !v.is_finite() {
                        continue;
                    }
                    let start = cat_pos(i) - group / 2.0 + bw * si as f32;
                    let q = vpos(*v);
                    let r = if horizontal {
                        Rect::from_min_max(pos2(zero.min(q), start), pos2(zero.max(q), start + bw - 1.0))
                    } else {
                        Rect::from_min_max(pos2(start, zero.min(q)), pos2(start + bw - 1.0, zero.max(q)))
                    };
                    p.rect_filled(r, 0.0, color(si));
                }
            }
        }
        Kind::Line | Kind::Area | Kind::Scatter => {
            for (si, (_, vs)) in c.series.iter().enumerate() {
                let pts: Vec<Pos2> = vs.iter().enumerate().filter(|(_, v)| v.is_finite()).map(|(i, v)| pos2(cat_pos(i), vpos(*v))).collect();
                if pts.is_empty() {
                    continue;
                }
                let col = color(si);
                if c.kind == Kind::Area && pts.len() > 1 {
                    let fill = col.gamma_multiply(0.35);
                    for w in pts.windows(2) {
                        let quad = vec![w[0], w[1], pos2(w[1].x, zero), pos2(w[0].x, zero)];
                        p.add(Shape::convex_polygon(quad, fill, Stroke::NONE));
                    }
                }
                if c.kind != Kind::Scatter {
                    p.add(Shape::line(pts.clone(), crate::theme::stroke(2.0 * scale.max(0.5), col)));
                }
                if c.kind != Kind::Area {
                    for q in &pts {
                        p.circle_filled(*q, 2.5 * scale.max(0.6), col);
                    }
                }
            }
        }
        Kind::Pie => {}
    }
    if horizontal {
        p.vline(zero, plot.y_range(), crate::theme::stroke(1.0, c.text.gamma_multiply(0.5)));
    } else {
        p.hline(plot.x_range(), zero, crate::theme::stroke(1.0, c.text.gamma_multiply(0.5)));
    }
    let _ = egui::Id::NULL;
}
