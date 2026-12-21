//! Decode camera uploads within a pixel budget and return only a fresh
//! encoding of their pixels. Call on a blocking thread, never a relay task.

use std::io::Cursor;

use image::{ImageFormat, ImageReader, Limits, codecs::jpeg::JpegEncoder};

pub(crate) const MAX_SIDE: u32 = 4096;

pub(crate) fn decode(bytes: &[u8]) -> Option<image::DynamicImage> {
    // Decoders can tolerate a truncated scan. Require a complete frame.
    if !bytes.starts_with(b"\xff\xd8") || !bytes.ends_with(b"\xff\xd9") {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(64 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Jpeg);
    reader.limits(limits);
    reader.decode().ok()
}

pub(crate) fn sanitize(bytes: Vec<u8>) -> Option<Vec<u8>> {
    let pixels = decode(&bytes)?;
    let mut jpeg = Vec::new();
    pixels
        .write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, 85))
        .ok()?;
    Some(jpeg)
}
