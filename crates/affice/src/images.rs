//! Decoded image textures, keyed by a cheap fingerprint of the encoded bytes.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[derive(Default)]
pub struct ImageCache {
    map: HashMap<u64, (Option<TextureHandle>, u64, Arc<[u8]>)>,
    frame: u64,
}

fn fingerprint(data: &[u8]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    data.len().hash(&mut h);
    let n = data.len();
    data[..n.min(4096)].hash(&mut h);
    if n > 4096 {
        data[n - 4096..].hash(&mut h);
        data[n / 2..(n / 2 + 1024).min(n)].hash(&mut h);
    }
    h.finish()
}

pub fn decode(data: &[u8]) -> Option<ColorImage> {
    let img = image::load_from_memory(data).ok()?;
    let img = if img.width() > 2400 || img.height() > 2400 { img.thumbnail(2400, 2400) } else { img };
    let rgba = img.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}

impl ImageCache {
    /// Drops textures that were not drawn for a while. Call once per frame.
    pub fn tick(&mut self) {
        self.frame += 1;
        let f = self.frame;
        self.map.retain(|_, (_, last, _)| f - *last < 600);
    }

    pub fn get(&mut self, ctx: &egui::Context, data: &[u8]) -> Option<TextureHandle> {
        if data.is_empty() {
            return None;
        }
        let key = fingerprint(data);
        let frame = self.frame;
        let entry = self.map.entry(key).or_insert_with(|| {
            let tex = decode(data).map(|img| ctx.load_texture(format!("img-{key:x}"), img, TextureOptions::LINEAR));
            (tex, frame, Arc::from(data))
        });
        entry.1 = frame;
        entry.0.clone()
    }
}

impl ImageCache {
    /// The encoded bytes behind a texture this cache made (used when exporting to PDF).
    pub fn bytes_of(&self, id: egui::TextureId) -> Option<Arc<[u8]>> {
        self.map.values().find(|(t, _, _)| t.as_ref().is_some_and(|t| t.id() == id)).map(|(_, _, b)| b.clone())
    }
}
