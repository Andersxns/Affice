//! Fonts and the visual style: Office-like light greys, hairlines and one accent colour per app
//! (blue for Documents, green for Sheets, red-orange for Slides).

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals};
use std::sync::atomic::{AtomicU32, Ordering};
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
    /// Fill of pressed and checked ribbon buttons.
    pub pressed: Color32,
}

pub const LIGHT: Palette = Palette {
    window: Color32::from_rgb(0xf3, 0xf3, 0xf3),
    panel: Color32::from_rgb(0xff, 0xff, 0xff),
    field: Color32::WHITE,
    hairline: Color32::from_rgb(0xd4, 0xd4, 0xd4),
    strong_line: Color32::from_rgb(0xab, 0xab, 0xab),
    text: Color32::from_rgb(0x26, 0x26, 0x26),
    muted: Color32::from_rgb(0x60, 0x60, 0x60),
    accent: Color32::from_rgb(0x2b, 0x57, 0x9a),
    accent_soft: Color32::from_rgb(0xd5, 0xe1, 0xf2),
    hover: Color32::from_rgb(0xe1, 0xe1, 0xe1),
    desk: Color32::from_rgb(0xe6, 0xe6, 0xe6),
    header: Color32::from_rgb(0xf3, 0xf3, 0xf3),
    header_active: Color32::from_rgb(0xd2, 0xd2, 0xd2),
    grid: Color32::from_rgb(0xe1, 0xe1, 0xe1),
    pressed: Color32::from_rgb(0xc8, 0xc8, 0xc8),
};

pub const DARK: Palette = Palette {
    window: Color32::from_rgb(0x26, 0x26, 0x26),
    panel: Color32::from_rgb(0x30, 0x30, 0x30),
    field: Color32::from_rgb(0x1e, 0x1e, 0x1e),
    hairline: Color32::from_rgb(0x44, 0x44, 0x44),
    strong_line: Color32::from_rgb(0x60, 0x60, 0x60),
    text: Color32::from_rgb(0xe6, 0xe6, 0xe6),
    muted: Color32::from_rgb(0xa6, 0xa6, 0xa6),
    accent: Color32::from_rgb(0x7f, 0xa6, 0xdc),
    accent_soft: Color32::from_rgb(0x2f, 0x3d, 0x4b),
    hover: Color32::from_rgb(0x3e, 0x3e, 0x3e),
    desk: Color32::from_rgb(0x1e, 0x1e, 0x1e),
    header: Color32::from_rgb(0x2c, 0x2c, 0x2c),
    header_active: Color32::from_rgb(0x44, 0x44, 0x44),
    grid: Color32::from_rgb(0x3a, 0x3a, 0x3a),
    pressed: Color32::from_rgb(0x50, 0x50, 0x50),
};

/// The accent of the app in the active tab; 0 means the default.
static ACCENT: AtomicU32 = AtomicU32::new(0);

/// Accent colours of the three apps and of the start screen, as shown on the title band.
pub const DOC_ACCENT: Color32 = Color32::from_rgb(0x2b, 0x57, 0x9a);
pub const SHEET_ACCENT: Color32 = Color32::from_rgb(0x21, 0x73, 0x46);
pub const SLIDE_ACCENT: Color32 = Color32::from_rgb(0xb7, 0x47, 0x2a);
pub const HOME_ACCENT: Color32 = Color32::from_rgb(0x3b, 0x4a, 0x5e);

/// The colour of the title band: the app accent, unchanged in dark mode.
pub fn band() -> Color32 {
    match ACCENT.load(Ordering::Relaxed) {
        0 => DOC_ACCENT,
        v => {
            let [r, g, b, _] = v.to_be_bytes();
            Color32::from_rgb(r, g, b)
        }
    }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

fn palette(dark: bool) -> Palette {
    let mut p = if dark { DARK } else { LIGHT };
    let a = band();
    if dark {
        p.accent = mix(a, Color32::WHITE, 0.45);
        p.accent_soft = mix(p.panel, a, 0.35);
    } else {
        p.accent = a;
        p.accent_soft = mix(Color32::WHITE, a, 0.18);
    }
    p
}

/// Switches the accent to that of another app; restyles only when it changed.
pub fn set_accent(ctx: &egui::Context, c: Color32, dark: bool) {
    let v = u32::from_be_bytes([c.r(), c.g(), c.b(), 1]);
    if ACCENT.swap(v, Ordering::Relaxed) != v {
        apply_style(ctx, dark);
    }
}

pub fn pal(ctx: &egui::Context) -> Palette {
    palette(ctx.style().visuals.dark_mode)
}

macro_rules! font {
    ($f:literal) => {
        include_bytes!(concat!("../../../assets/fonts/", $f))
    };
}

/// The bundled font files, by family name.
pub const FONT_FILES: &[(&str, &[u8])] = &[
    ("Inter", font!("Inter-Regular.otf")),
    ("Inter Bold", font!("Inter-SemiBold.otf")),
    ("Carlito", font!("Carlito-Regular.ttf")),
    ("Carlito Bold", font!("Carlito-Bold.ttf")),
    ("Carlito Italic", font!("Carlito-Italic.ttf")),
    ("Carlito Bold Italic", font!("Carlito-BoldItalic.ttf")),
    ("Caladea", font!("Caladea-Regular.ttf")),
    ("Caladea Bold", font!("Caladea-Bold.ttf")),
    ("Caladea Italic", font!("Caladea-Italic.ttf")),
    ("Caladea Bold Italic", font!("Caladea-BoldItalic.ttf")),
    ("Mono", font!("LiberationMono-Regular.ttf")),
    ("DejaVu", font!("DejaVuSans.ttf")),
];

/// Font families available to documents. Bold and italic faces are separate families.
pub fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        defs.font_data.insert(name.to_string(), Arc::new(FontData::from_static(bytes)));
    };
    for (name, bytes) in FONT_FILES {
        add(name, bytes);
    }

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
    let p = palette(dark);
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    let r = CornerRadius::same(1);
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

    w.active.bg_fill = p.pressed;
    w.active.weak_bg_fill = p.pressed;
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
