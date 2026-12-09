//! Opening and saving documents.

pub mod docx;
pub mod html;
pub mod markdown;
pub mod odt;
pub mod rtf;
pub mod text;

use crate::model::Document;
use affice_core::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocFormat {
    Native,
    Docx,
    Odt,
    Rtf,
    Html,
    Markdown,
    Text,
}

impl DocFormat {
    pub fn from_ext(ext: &str) -> Option<DocFormat> {
        Some(match ext.to_ascii_lowercase().as_str() {
            "afdoc" => DocFormat::Native,
            "docx" | "docm" | "dotx" => DocFormat::Docx,
            "odt" | "ott" | "fodt" => DocFormat::Odt,
            "rtf" => DocFormat::Rtf,
            "html" | "htm" | "xhtml" => DocFormat::Html,
            "md" | "markdown" => DocFormat::Markdown,
            "txt" | "text" | "log" => DocFormat::Text,
            _ => return None,
        })
    }
}

pub fn open(bytes: &[u8], ext: &str) -> Result<Document> {
    let fmt = DocFormat::from_ext(ext).unwrap_or(if bytes.starts_with(b"PK") {
        DocFormat::Docx
    } else if bytes.starts_with(b"{\\rtf") {
        DocFormat::Rtf
    } else {
        DocFormat::Text
    });
    let mut d = match fmt {
        DocFormat::Native => affice_core::native::read::<Document>("document", bytes)?,
        DocFormat::Docx => docx::read(bytes)?,
        DocFormat::Odt => odt::read(bytes)?,
        DocFormat::Rtf => rtf::read(&String::from_utf8_lossy(bytes)),
        DocFormat::Html => html::read(&text::decode(bytes)),
        DocFormat::Markdown => markdown::read(&text::decode(bytes)),
        DocFormat::Text => text::read(bytes),
    };
    d.ensure_editable();
    Ok(d)
}

pub fn save(doc: &Document, fmt: DocFormat) -> Result<Vec<u8>> {
    Ok(match fmt {
        DocFormat::Native => affice_core::native::write("document", doc)?,
        DocFormat::Docx => docx::write(doc)?,
        DocFormat::Odt => odt::write(doc)?,
        DocFormat::Rtf => rtf::write(doc).into_bytes(),
        DocFormat::Html => html::write(doc).into_bytes(),
        DocFormat::Markdown => markdown::write(doc).into_bytes(),
        DocFormat::Text => text::write(doc),
    })
}
