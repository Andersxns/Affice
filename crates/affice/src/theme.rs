//! Fonts and the visual style: neutral greys, 1px hairlines, small radii and one muted accent.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals};
use std::sync::Arc;

/// Colours used by the hand-painted parts of the interface (grid, pages, canvas, start screen).
#[derive(Clone, Copy)]
pub struct Palette {
    pub window: Color32,
    pub panel: Color32,
    pub field: Color32,
    pub hairline: Color32,
    pub strong_line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub hover: Color32,
    pub desk: Color32,
    pub header: Color32,
    pub header_active: Color32,
    pub grid: Color32,
}

pub const LIGHT: Palette = Palette {
    window: Color32::from_rgb(0xf3, 0xf3, 0xf2),
    panel: Color32::from_rgb(0xfa, 0xfa, 0xf9),
    field: Color32::WHITE,
    hairline: Color32::from_rgb(0xd6, 0xd6, 0xd3),
    strong_line: Color32::from_rgb(0xb4, 0xb4, 0xb0),
    text: Color32::from_rgb(0x1f, 0x1f, 0x1e),
    muted: Color32::from_rgb(0x6b, 0x6b, 0x68),
    accent: Color32::from_rgb(0x2f, 0x5d, 0x8a),
    accent_soft: Color32::from_rgb(0xdc, 0xe6, 0xf0),
    hover: Color32::from_rgb(0xe8, 0xe8, 0xe6),
    desk: Color32::from_rgb(0xe4, 0xe4, 0xe1),
    header: Color32::from_rgb(0xf1, 0xf1, 0xef),
    header_active: Color32::from_rgb(0xdd, 0xe3, 0xea),
    grid: Color32::from_rgb(0xe2, 0xe2, 0xdf),
};

pub const DARK: Palette = Palette {
    window: Color32::from_rgb(0x23, 0x23, 0x23),
    panel: Color32::from_rgb(0x2a, 0x2a, 0x2a),
    field: Color32::from_rgb(0x1c, 0x1c, 0x1c),
    hairline: Color32::from_rgb(0x3c, 0x3c, 0x3c),
    strong_line: Color32::from_rgb(0x55, 0x55, 0x55),
    text: Color32::from_rgb(0xe2, 0xe2, 0xe0),
    muted: Color32::from_rgb(0x9a, 0x9a, 0x96),
    accent: Color32::from_rgb(0x7f, 0xa6, 0xcc),
    accent_soft: Color32::from_rgb(0x2f, 0x3d, 0x4b),
    hover: Color32::from_rgb(0x34, 0x34, 0x34),
    desk: Color32::from_rgb(0x1a, 0x1a, 0x1a),
    header: Color32::from_rgb(0x2c, 0x2c, 0x2c),
    header_active: Color32::from_rgb(0x36, 0x40, 0x4a),
    grid: Color32::from_rgb(0x38, 0x38, 0x38),
};

pub fn pal(ctx: &egui::Context) -> Palette {
    if ctx.style().visuals.dark_mode {
        DARK
    } else {
        LIGHT
    }
}

macro_rules! font {
    ($f:literal) => {
        include_bytes!(concat!("../../../assets/fonts/", $f))
    };
}

/// Font families available to documents. Bold and italic faces are separate families.
pub fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        defs.font_data.insert(name.to_string(), Arc::new(FontData::from_static(bytes)));
    };
    add("Inter", font!("Inter-Regular.otf"));
    add("Inter Bold", font!("Inter-SemiBold.otf"));
    add("Carlito", font!("Carlito-Regular.ttf"));
    add("Carlito Bold", font!("Carlito-Bold.ttf"));
    add("Carlito Italic", font!("Carlito-Italic.ttf"));
    add("Carlito Bold Italic", font!("Carlito-BoldItalic.ttf"));
    add("Caladea", font!("Caladea-Regular.ttf"));
    add("Caladea Bold", font!("Caladea-Bold.ttf"));
    add("Caladea Italic", font!("Caladea-Italic.ttf"));
    add("Caladea Bold Italic", font!("Caladea-BoldItalic.ttf"));
    add("Mono", font!("LiberationMono-Regular.ttf"));
    add("DejaVu", font!("DejaVuSans.ttf"));

    let fallback = ["DejaVu", "emoji-icon-font", "NotoEmoji-Regular"];
    let fam = |first: &str| -> Vec<String> { std::iter::once(first.to_string()).chain(fallback.iter().map(|s| s.to_string())).collect() };
    defs.families.insert(FontFamily::Proportional, fam("Inter"));
    defs.families.insert(FontFamily::Monospace, fam("Mono"));
    for name in [
        "Inter",
        "Inter Bold",
        "Carlito",
        "Carlito Bold",
        "Carlito Italic",
        "Carlito Bold Italic",
        "Caladea",
        "Caladea Bold",
        "Caladea Italic",
        "Caladea Bold Italic",
        "Mono",
    ] {
        defs.families.insert(FontFamily::Name(name.into()), fam(name));
    }
    defs.families.insert(FontFamily::Name("UI Bold".into()), fam("Inter Bold"));
    ctx.set_fonts(defs);
}

/// Fonts offered in font pickers.
pub const FONT_CHOICES: &[&str] = &["Carlito", "Caladea", "Inter", "Liberation Mono"];

/// Resolves a document font name and style to a loaded family; the flag asks for slanted rendering
/// when the family has no italic face.
pub fn family(name: &str, bold: bool, italic: bool) -> (FontFamily, bool) {
    let n = name.to_ascii_lowercase();
    let base = if n.contains("mono") || n.contains("courier") || n.contains("consolas") || n.contains("code") {
        "Mono"
    } else if n.contains("caladea")
        || n.contains("cambria")
        || n.contains("times")
        || n.contains("georgia")
        || n.contains("garamond")
        || n.contains("serif") && !n.contains("sans")
        || n.contains("book")
        || n.contains("palatino")
    {
        "Caladea"
    } else if n.contains("inter")
        || n.contains("arial")
        || n.contains("helvetica")
        || n.contains("segoe")
        || n.contains("roboto")
        || n.contains("dejavu")
        || n.contains("verdana")
        || n.contains("open sans")
        || n.contains("liberation sans")
    {
        "Inter"
    } else {
        "Carlito"
    };
    match base {
        "Mono" => (FontFamily::Name("Mono".into()), italic),
        "Inter" => (FontFamily::Name(if bold { "Inter Bold" } else { "Inter" }.into()), italic),
        b => {
            let suffix = match (bold, italic) {
                (true, true) => " Bold Italic",
                (true, false) => " Bold",
                (false, true) => " Italic",
                _ => "",
            };
            (FontFamily::Name(format!("{b}{suffix}").into()), false)
        }
    }
}

pub fn ui_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("UI Bold".into()))
}

pub fn apply_style(ctx: &egui::Context, dark: bool) {
    let p = if dark { DARK } else { LIGHT };
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    let r = CornerRadius::same(2);
    v.window_fill = p.panel;
    v.panel_fill = p.window;
    v.faint_bg_color = p.panel;
    v.extreme_bg_color = p.field;
    v.code_bg_color = p.hover;
    v.window_corner_radius = CornerRadius::same(3);
    v.menu_corner_radius = CornerRadius::same(2);
    v.window_stroke = stroke(1.0, p.strong_line);
    v.window_shadow = egui::epaint::Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(if dark { 90 } else { 28 }) };
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 2], blur: 6, spread: 0, color: Color32::from_black_alpha(if dark { 90 } else { 24 }) };
    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = stroke(1.0, p.accent);
    v.hyperlink_color = p.accent;
    v.override_text_color = None;
    v.striped = true;
    v.button_frame = true;
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = true;
    v.resize_corner_size = 10.0;
    v.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.6 };

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.panel;
    w.noninteractive.weak_bg_fill = p.panel;
    w.noninteractive.bg_stroke = stroke(1.0, p.hairline);
    w.noninteractive.fg_stroke = stroke(1.0, p.text);
    w.noninteractive.corner_radius = r;

    w.inactive.bg_fill = p.field;
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    w.inactive.bg_stroke = stroke(1.0, p.strong_line);
    w.inactive.fg_stroke = stroke(1.0, p.text);
    w.inactive.corner_radius = r;
    w.inactive.expansion = 0.0;

    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = stroke(1.0, p.hairline);
    w.hovered.fg_stroke = stroke(1.0, p.text);
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = p.accent_soft;
    w.active.weak_bg_fill = p.accent_soft;
    w.active.bg_stroke = stroke(1.0, p.strong_line);
    w.active.fg_stroke = stroke(1.0, p.text);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;

    w.open.bg_fill = p.hover;
    w.open.weak_bg_fill = p.hover;
    w.open.bg_stroke = stroke(1.0, p.hairline);
    w.open.fg_stroke = stroke(1.0, p.text);
    w.open.corner_radius = r;

    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Body, FontId::proportional(13.0)),
            (TextStyle::Button, FontId::proportional(13.0)),
            (TextStyle::Heading, ui_bold(15.0)),
            (TextStyle::Monospace, FontId::monospace(12.5)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(6.0, 4.0);
        s.spacing.button_padding = egui::vec2(6.0, 2.0);
        s.spacing.menu_margin = egui::Margin::same(4);
        s.spacing.window_margin = egui::Margin::same(10);
        s.spacing.interact_size = egui::vec2(24.0, 20.0);
        s.spacing.combo_height = 300.0;
        s.spacing.scroll = egui::style::ScrollStyle::solid();
        s.spacing.scroll.bar_width = 10.0;
        s.interaction.tooltip_delay = 0.4;
        s.animation_time = 0.08;
    });
}

pub fn c32(c: affice_core::Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

pub fn from32(c: Color32) -> affice_core::Color {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    affice_core::Color { r, g, b, a }
}

/// A stroke with an `f32` width (avoids float-literal inference warnings with `Stroke::new`).
pub fn stroke(w: f32, c: impl Into<Color32>) -> Stroke {
    Stroke { width: w, color: c.into() }
}
