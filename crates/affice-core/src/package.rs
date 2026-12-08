//! Zip packages (OOXML, ODF, EPUB).

use crate::{Error, Result};
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;

/// An opened zip package with every entry read into memory.
pub struct Package {
    pub entries: BTreeMap<String, Vec<u8>>,
}

impl Package {
    pub fn open(bytes: &[u8]) -> Result<Package> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
        let mut entries = BTreeMap::new();
        for i in 0..zip.len() {
            let mut f = zip.by_index(i)?;
            if f.is_dir() {
                continue;
            }
            let mut buf = Vec::with_capacity(f.size() as usize);
            f.read_to_end(&mut buf)?;
            entries.insert(f.name().trim_start_matches('/').to_string(), buf);
        }
        Ok(Package { entries })
    }

    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.entries.get(name.trim_start_matches('/')).map(|v| v.as_slice())
    }

    pub fn text(&self, name: &str) -> Option<String> {
        self.get(name).map(|b| String::from_utf8_lossy(b).into_owned())
    }

    pub fn xml(&self, name: &str) -> Result<crate::xml::Element> {
        let t = self.text(name).ok_or_else(|| Error::Format(format!("missing part {name}")))?;
        crate::xml::parse(&t)
    }

    pub fn has(&self, name: &str) -> bool {
        self.entries.contains_key(name.trim_start_matches('/'))
    }

    /// Relationships of a part, keyed by id: (type, target resolved against the part's folder).
    pub fn rels(&self, part: &str) -> BTreeMap<String, (String, String)> {
        let (dir, file) = match part.rfind('/') {
            Some(i) => (&part[..i], &part[i + 1..]),
            None => ("", part),
        };
        let rels_name = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") };
        let mut out = BTreeMap::new();
        if let Ok(x) = self.xml(&rels_name) {
            for r in x.children_named("Relationship") {
                let target = r.attr("Target").unwrap_or_default();
                let resolved = if r.attr("TargetMode") == Some("External") { target.to_string() } else { resolve(dir, target) };
                out.insert(
                    r.attr("Id").unwrap_or_default().to_string(),
                    (r.attr("Type").unwrap_or_default().to_string(), resolved),
                );
            }
        }
        out
    }
}

/// Resolves a relative path ("../media/a.png") against a folder ("ppt/slides").
pub fn resolve(dir: &str, target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return abs.to_string();
    }
    let mut parts: Vec<&str> = if dir.is_empty() { vec![] } else { dir.split('/').collect() };
    for seg in target.split('/') {
        match seg {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// Builds a zip package in memory.
pub struct PackageWriter {
    zip: zip::ZipWriter<Cursor<Vec<u8>>>,
}

impl Default for PackageWriter {
    fn default() -> Self {
        Self::new()
    }
}

impl PackageWriter {
    pub fn new() -> Self {
        PackageWriter { zip: zip::ZipWriter::new(Cursor::new(Vec::new())) }
    }
    pub fn add(&mut self, name: &str, data: &[u8]) -> Result<()> {
        self.zip.start_file(name, SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated))?;
        self.zip.write_all(data)?;
        Ok(())
    }
    /// Adds an uncompressed entry (ODF's `mimetype` must be first and stored).
    pub fn add_stored(&mut self, name: &str, data: &[u8]) -> Result<()> {
        self.zip.start_file(name, SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored))?;
        self.zip.write_all(data)?;
        Ok(())
    }
    pub fn finish(self) -> Result<Vec<u8>> {
        Ok(self.zip.finish()?.into_inner())
    }
}

/// Guesses an image's MIME type from its first bytes.
pub fn sniff_image(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else if bytes.len() > 12 && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else if bytes.starts_with(b"BM") {
        "image/bmp"
    } else if bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") {
        "image/svg+xml"
    } else {
        "application/octet-stream"
    }
}

pub fn image_ext(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/jpeg" => "jpeg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        "image/svg+xml" => "svg",
        _ => "bin",
    }
}
