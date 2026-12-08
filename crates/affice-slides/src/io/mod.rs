//! Opening and saving presentations.

pub mod odp;
pub mod pptx;

use crate::model::Presentation;
use affice_core::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlidesFormat {
    Native,
    Pptx,
    Odp,
    Outline,
}

impl SlidesFormat {
    pub fn from_ext(ext: &str) -> Option<SlidesFormat> {
        Some(match ext.to_ascii_lowercase().as_str() {
            "afslides" => SlidesFormat::Native,
            "pptx" | "pptm" | "potx" | "ppsx" => SlidesFormat::Pptx,
            "odp" | "otp" | "fodp" => SlidesFormat::Odp,
            "txt" | "md" => SlidesFormat::Outline,
            _ => return None,
        })
    }
}

pub fn open(bytes: &[u8], ext: &str) -> Result<Presentation> {
    let fmt = SlidesFormat::from_ext(ext).unwrap_or(SlidesFormat::Pptx);
    let mut p = match fmt {
        SlidesFormat::Native => affice_core::native::read::<Presentation>("presentation", bytes)?,
        SlidesFormat::Pptx => pptx::read(bytes)?,
        SlidesFormat::Odp => odp::read(bytes)?,
        SlidesFormat::Outline => outline(&String::from_utf8_lossy(bytes)),
    };
    p.fix_ids();
    Ok(p)
}

pub fn save(p: &Presentation, fmt: SlidesFormat) -> Result<Vec<u8>> {
    Ok(match fmt {
        SlidesFormat::Native => affice_core::native::write("presentation", p)?,
        SlidesFormat::Pptx => pptx::write(p)?,
        SlidesFormat::Outline => p.outline().into_bytes(),
        SlidesFormat::Odp => odp::write(p)?,
    })
}

/// Builds a deck from a text outline: each unindented line starts a slide, indented lines become bullets.
pub fn outline(src: &str) -> Presentation {
    use crate::model::*;
    let mut p = Presentation { slides: vec![], ..Default::default() };
    let mut cur: Option<Slide> = None;
    for line in src.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let text = line.trim().trim_start_matches(['-', '*', '#']).trim();
        let text = text.strip_prefix("Slide ").and_then(|r| r.split_once(':').map(|x| x.1.trim())).unwrap_or(text);
        if indent == 0 {
            if let Some(s) = cur.take() {
                p.slides.push(s);
            }
            let mut s = p.new_slide(if p.slides.is_empty() { Layout::Title } else { Layout::TitleAndContent });
            if let Some(t) = s.elements[0].text_mut() {
                t.paras[0].runs = vec![TextRun::plain(text)];
            }
            cur = Some(s);
        } else if let Some(s) = cur.as_mut() {
            if text.starts_with("Notes:") {
                s.notes = text.trim_start_matches("Notes:").trim().to_string();
                continue;
            }
            if let Some(t) = s.elements.get_mut(1).and_then(|e| e.text_mut()) {
                let level = ((indent.saturating_sub(2)) / 2).min(4) as u8;
                let para = TextPara { level, bullet: Some(Bullet::Char("•".into())), ..TextPara::new(text) };
                if t.paras.len() == 1 && t.paras[0].is_empty() {
                    t.paras[0] = para;
                } else {
                    t.paras.push(para);
                }
            }
        }
    }
    if let Some(s) = cur {
        p.slides.push(s);
    }
    if p.slides.is_empty() {
        let s = p.new_slide(Layout::Title);
        p.slides.push(s);
    }
    p
}
