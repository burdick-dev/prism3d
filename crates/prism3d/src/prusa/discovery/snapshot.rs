//! Only pixels and capture timing may leave a private camera_snapshot reply.

use std::io::Cursor;

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader, Limits, codecs::jpeg::JpegEncoder};
use serde::{Deserialize, Deserializer};
use serde_json::{Number, Value};
use sqlx::types::chrono::DateTime;

use super::failed;
use super::printers::{Key, identifier};

const MAX_JPEG_BYTES: usize = 4 * 1024 * 1024;
const MAX_DIMENSION: u32 = 4096;
const MAX_METADATA_BYTES: usize = 16 * 1024;

pub(in crate::prusa) struct Snapshot {
    pub jpeg: Vec<u8>,
    pub captured_at: String,
    pub age_seconds: u64,
}

pub(super) fn parse(reply: &Value, key: &Key) -> Option<Snapshot> {
    // There is no advertised structured schema. Never choose between two
    // possible representations of the metadata or two possible images.
    if failed(reply) || reply.get("structuredContent").is_some() || !key.valid() {
        return None;
    }
    let [first, second] = reply["content"].as_array()?.as_slice() else {
        return None;
    };
    let (image, text) = match (first["type"].as_str()?, second["type"].as_str()?) {
        ("image", "text") => (first, second),
        ("text", "image") => (second, first),
        _ => return None,
    };
    if failed(image) || failed(text) || image["mimeType"] != "image/jpeg" {
        return None;
    }
    let (captured_at, age_seconds) = metadata(text["text"].as_str()?, key)?;
    Some(Snapshot {
        jpeg: clean_jpeg(image["data"].as_str()?)?,
        captured_at,
        age_seconds,
    })
}

// Deserialize the text directly so duplicate identity and timing fields
// fail instead of silently taking the last value.
#[derive(Deserialize)]
struct Metadata {
    printer_id: Value,
    camera_id: Value,
    #[serde(default, deserialize_with = "present")]
    organization_id: Option<Value>,
    captured_at: String,
    age_seconds: Number,
    #[serde(default, rename = "isError")]
    is_error: bool,
    #[serde(flatten)]
    extra: Value,
}

// An explicit null asserts a personal printer; an omitted field makes
// no assertion beyond the organization sent in the verified request.
fn present<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(input).map(Some)
}

fn verify_source(info: &Metadata, key: &Key) -> Option<()> {
    if identifier(&info.printer_id)? != key.id {
        return None;
    }
    if let Some(org) = &info.organization_id {
        let reported = if org.is_null() {
            None
        } else {
            Some(identifier(org)?)
        };
        if reported != key.organization_id {
            return None;
        }
    }
    identifier(&info.camera_id)?;
    Some(())
}

fn metadata(text: &str, key: &Key) -> Option<(String, u64)> {
    if text.len() > MAX_METADATA_BYTES {
        return None;
    }
    let info: Metadata = serde_json::from_str(text).ok()?;
    if info.is_error || info.extra.get("error").is_some() || info.extra.get("result").is_some() {
        return None;
    }
    verify_source(&info, key)?;
    Some((timestamp(&info.captured_at)?, seconds(&info.age_seconds)?))
}

fn timestamp(stamp: &str) -> Option<String> {
    // Chrono also accepts a space separator and a Unicode minus sign.
    if stamp.len() > 64
        || !stamp.is_ascii()
        || !matches!(stamp.as_bytes().get(10), Some(b'T' | b't'))
    {
        return None;
    }
    let datetime = DateTime::parse_from_rfc3339(stamp).ok()?;
    Some(datetime.to_rfc3339())
}

fn seconds(number: &Number) -> Option<u64> {
    // Accept 4.0 as well as 4, without rounding integers through a float.
    // u64::MAX rounds up to 2^64 as f64, so the upper bound is exclusive.
    number.as_u64().or_else(|| {
        let n = number.as_f64()?;
        ((0.0..u64::MAX as f64).contains(&n) && n.fract() == 0.0).then_some(n as u64)
    })
}

fn clean_jpeg(data: &str) -> Option<Vec<u8>> {
    if data.len() > base64::encoded_len(MAX_JPEG_BYTES, true)? {
        return None;
    }
    let bytes = STANDARD.decode(data).ok()?;
    // Padded base64 lengths round up. JPEG decoders can also tolerate a
    // truncated scan, so require the end-of-image marker explicitly.
    if bytes.len() > MAX_JPEG_BYTES || !bytes.ends_with(&[0xff, 0xd9]) {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(64 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Jpeg);
    reader.limits(limits);
    let pixels = reader.decode().ok()?;
    let mut jpeg = Vec::new();
    pixels
        .write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, 85))
        .ok()?;
    Some(jpeg)
}

#[cfg(test)]
mod tests;
