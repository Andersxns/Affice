//! Plain text in and out, plus the text decoding shared by the text-based formats.

use crate::model::*;

/// Decodes bytes using the BOM when present, else UTF-8, falling back to Windows-1252.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(b) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(b).into_owned();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let le = bytes[0] == 0xFF;
        let units: Vec<u16> =
            bytes[2..].chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        return String::from_utf16_lossy(&units);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| cp1252(b)).collect(),
    }
}

pub fn cp1252(b: u8) -> char {
    const HI: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™',
        'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    if (0x80..0xA0).contains(&b) {
        HI[(b - 0x80) as usize]
    } else {
        b as char
    }
}

pub fn read(bytes: &[u8]) -> Document {
    let text = decode(bytes).replace("\r\n", "\n").replace('\r', "\n");
    let mut blocks = Vec::new();
    for line in text.split('\n') {
        for (i, page) in line.split('\u{c}').enumerate() {
            if i > 0 {
                blocks.push(Block::PageBreak);
            }
            blocks.push(Block::Para(Paragraph::new(&page.replace('\t', "    "))));
        }
    }
    if text.ends_with('\n') && blocks.len() > 1 {
        blocks.pop();
    }
    let mut d = Document { blocks, ..Default::default() };
    d.ensure_editable();
    d
}

pub fn write(doc: &Document) -> Vec<u8> {
    let t = doc.plain_text();
    let mut s = t.replace('\n', if cfg!(windows) { "\r\n" } else { "\n" });
    s.push_str(if cfg!(windows) { "\r\n" } else { "\n" });
    s.into_bytes()
}
