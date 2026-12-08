//! Affice's own file container: a short magic header followed by gzip-compressed JSON.

use crate::{Error, Result};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use serde::{de::DeserializeOwned, Serialize};
use std::io::{Read, Write};

const MAGIC: &[u8] = b"AFFICE2\n";

pub fn write<T: Serialize>(kind: &str, value: &T) -> Result<Vec<u8>> {
    let json = serde_json::to_vec(&serde_json::json!({ "kind": kind, "version": 2, "body": value }))?;
    let mut out = MAGIC.to_vec();
    let mut enc = GzEncoder::new(&mut out, Compression::default());
    enc.write_all(&json)?;
    enc.finish()?;
    Ok(out)
}

pub fn read<T: DeserializeOwned>(kind: &str, bytes: &[u8]) -> Result<T> {
    let body = bytes
        .strip_prefix(MAGIC)
        .ok_or_else(|| Error::Format("this is not an Affice 2 file (files saved by Affice 1 can be opened from their .docx/.xlsx/.pptx copies)".into()))?;
    let mut json = Vec::new();
    GzDecoder::new(body).read_to_end(&mut json)?;
    let mut v: serde_json::Value = serde_json::from_slice(&json)?;
    if v.get("kind").and_then(|k| k.as_str()) != Some(kind) {
        return Err(Error::Format(format!("expected an Affice {kind} file")));
    }
    Ok(serde_json::from_value(v["body"].take())?)
}
