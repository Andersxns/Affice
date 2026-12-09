use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// An sRGB colour. Serialised as `#rrggbb` or `#rrggbbaa`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Color = Color::rgb(0, 0, 0);
    pub const WHITE: Color = Color::rgb(255, 255, 255);
    pub const TRANSPARENT: Color = Color { r: 0, g: 0, b: 0, a: 0 };

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Color { r, g, b, a: 255 }
    }
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Color { r, g, b, a }
    }

    /// Parses `#rgb`, `#rrggbb`, `#rrggbbaa`, `rrggbb`, Excel's `AARRGGBB` (8 digits without '#')
    /// and a few CSS colour names.
    pub fn parse(s: &str) -> Option<Color> {
        let t = s.trim();
        if let Some(c) = named(t) {
            return Some(c);
        }
        let hash = t.starts_with('#');
        let h = t.trim_start_matches('#');
        if !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        match h.len() {
            3 => {
                let d = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|v| v * 17);
                Some(Color::rgb(d(0)?, d(1)?, d(2)?))
            }
            6 => Some(Color::rgb(byte(0)?, byte(2)?, byte(4)?)),
            8 if hash => Some(Color::rgba(byte(0)?, byte(2)?, byte(4)?, byte(6)?)),
            // OOXML ARGB
            8 => {
                let a = byte(0)?;
                Some(Color::rgba(byte(2)?, byte(4)?, byte(6)?, if a == 0 { 255 } else { a }))
            }
            _ => None,
        }
    }

    pub fn hex(&self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }
    /// `#rrggbb` ignoring alpha, as CSS and ODF want it.
    pub fn css(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
    /// `RRGGBB` without '#', upper case, as OOXML wants it.
    pub fn hex6(&self) -> String {
        format!("{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
    /// `FFRRGGBB` as SpreadsheetML wants it.
    pub fn argb(&self) -> String {
        format!("{:02X}{:02X}{:02X}{:02X}", self.a, self.r, self.g, self.b)
    }

    pub fn with_alpha(self, a: u8) -> Color {
        Color { a, ..self }
    }

    /// Mixes towards white (`t > 0`) or black (`t < 0`), `t` in -1..1.
    pub fn tint(self, t: f32) -> Color {
        let f = |c: u8| -> u8 {
            let c = c as f32;
            let v = if t >= 0.0 { c + (255.0 - c) * t } else { c * (1.0 + t) };
            v.round().clamp(0.0, 255.0) as u8
        };
        Color { r: f(self.r), g: f(self.g), b: f(self.b), a: self.a }
    }

    pub fn lerp(self, o: Color, t: f32) -> Color {
        let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8;
        Color { r: f(self.r, o.r), g: f(self.g, o.g), b: f(self.b, o.b), a: f(self.a, o.a) }
    }

    /// Relative luminance (0 = black, 1 = white).
    pub fn luminance(&self) -> f32 {
        let l = |c: u8| {
            let c = c as f32 / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * l(self.r) + 0.7152 * l(self.g) + 0.0722 * l(self.b)
    }
    pub fn is_dark(&self) -> bool {
        self.luminance() < 0.35
    }
}

impl Default for Color {
    fn default() -> Self {
        Color::BLACK
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.hex())
    }
}
impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Color::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("bad colour {s}")))
    }
}

fn named(s: &str) -> Option<Color> {
    Some(match s.to_ascii_lowercase().as_str() {
        "black" => Color::BLACK,
        "white" => Color::WHITE,
        "red" => Color::rgb(255, 0, 0),
        "green" => Color::rgb(0, 128, 0),
        "blue" => Color::rgb(0, 0, 255),
        "yellow" => Color::rgb(255, 255, 0),
        "cyan" => Color::rgb(0, 255, 255),
        "magenta" => Color::rgb(255, 0, 255),
        "gray" | "grey" => Color::rgb(128, 128, 128),
        "darkred" => Color::rgb(139, 0, 0),
        "darkblue" => Color::rgb(0, 0, 139),
        "darkgreen" => Color::rgb(0, 100, 0),
        "darkyellow" => Color::rgb(128, 128, 0),
        "darkcyan" => Color::rgb(0, 139, 139),
        "darkmagenta" => Color::rgb(139, 0, 139),
        "darkgray" => Color::rgb(169, 169, 169),
        "lightgray" => Color::rgb(211, 211, 211),
        "orange" => Color::rgb(255, 165, 0),
        "transparent" => Color::TRANSPARENT,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_forms() {
        assert_eq!(Color::parse("#fff"), Some(Color::WHITE));
        assert_eq!(Color::parse("FF0000FF"), Some(Color::rgb(0, 0, 255)));
        assert_eq!(Color::parse("#00ff0080").unwrap().a, 0x80);
        assert_eq!(Color::rgb(18, 52, 86).hex(), "#123456");
    }
}
