//! Shared building blocks for the Affice engines.
//!
//! * [`Color`]: an sRGB colour with optional alpha, parsed from and written as hex.
//! * [`xml`]: a small DOM on top of quick-xml, plus an escaping writer, used by every OOXML and ODF importer/exporter.
//! * [`package`]: reading and writing zip containers (OOXML, ODF, EPUB).
//! * [`native`]: Affice's own `.afdoc` / `.afsheet` / `.afslides` container (gzip-compressed JSON).

pub mod color;
pub mod native;
pub mod package;
pub mod xml;

pub use color::Color;

/// Errors raised while reading or writing files.
#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Zip(String),
    Xml(String),
    Json(String),
    Format(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Zip(e) => write!(f, "the file is not a valid package: {e}"),
            Error::Xml(e) => write!(f, "the file contains malformed XML: {e}"),
            Error::Json(e) => write!(f, "the file could not be decoded: {e}"),
            Error::Format(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        Error::Zip(e.to_string())
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Json(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Points per inch and the CSS pixel conversions shared by all three editors.
pub mod units {
    pub const PX_PER_PT: f32 = 96.0 / 72.0;
    pub const EMU_PER_PX: f64 = 9525.0;
    pub const EMU_PER_PT: f64 = 12700.0;
    pub const TWIPS_PER_PT: f32 = 20.0;

    pub fn emu_to_px(emu: f64) -> f32 {
        (emu / EMU_PER_PX) as f32
    }
    pub fn px_to_emu(px: f32) -> i64 {
        (px as f64 * EMU_PER_PX).round() as i64
    }
    /// Parses an ODF/CSS length ("2.5cm", "12pt", "1in", "10mm", "96px") into CSS pixels.
    pub fn parse_length_px(s: &str) -> Option<f32> {
        let s = s.trim();
        let split = s.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(s.len());
        let n: f32 = s[..split].trim().parse().ok()?;
        let unit = &s[split..];
        Some(match unit {
            "" | "px" => n,
            "pt" => n * PX_PER_PT,
            "in" => n * 96.0,
            "cm" => n * 96.0 / 2.54,
            "mm" => n * 96.0 / 25.4,
            "pc" => n * 16.0,
            "em" => n * 16.0,
            _ => return None,
        })
    }
    pub fn px_to_cm(px: f32) -> String {
        format!("{:.3}cm", px * 2.54 / 96.0)
    }
}
