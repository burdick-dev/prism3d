//! A photo as a model is sent it. A large one is turned upright, scaled to [`LONGEST_SIDE`] and
//! sent as a JPEG: receipt text stays readable, every provider takes it, and less of the photo
//! leaves the server. One that cannot be decoded here, such as HEIC, is sent as it is.

use std::io::Cursor;

use image::DynamicImage;
use image::ImageDecoder;
use image::ImageReader;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;

use super::Content;

/// The longest side a sent photo has, in pixels.
pub const LONGEST_SIDE: u32 = 2000;

/// The most bytes a photo is sent as without shrinking it.
pub const MOST_BYTES: usize = 4 * 1024 * 1024;

const JPEG_QUALITY: u8 = 85;

/// `file`, a photo, as it is sent.
pub fn sent(file: &[u8]) -> Content {
    let media_type = media_type(file);
    let as_is = || Content::Image {
        media_type,
        data: file.to_vec(),
    };
    let Some(photo) = decoded(file) else {
        return as_is();
    };
    if longest(&photo) <= LONGEST_SIDE && file.len() <= MOST_BYTES {
        return as_is();
    }
    shrunk(photo).map_or_else(as_is, |data| Content::Image {
        media_type: "image/jpeg",
        data,
    })
}

/// The photo, turned as its camera recorded, or none when it cannot be decoded here.
fn decoded(file: &[u8]) -> Option<DynamicImage> {
    let reader = ImageReader::new(Cursor::new(file))
        .with_guessed_format()
        .ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut photo = DynamicImage::from_decoder(decoder).ok()?;
    photo.apply_orientation(orientation);
    Some(photo)
}

fn longest(photo: &DynamicImage) -> u32 {
    photo.width().max(photo.height())
}

/// The photo as a JPEG, scaled down to fit [`LONGEST_SIDE`] when it is larger.
fn shrunk(photo: DynamicImage) -> Option<Vec<u8>> {
    let scaled = match longest(&photo) > LONGEST_SIDE {
        true => photo.resize(LONGEST_SIDE, LONGEST_SIDE, FilterType::Triangle),
        false => photo,
    };
    let mut data = Vec::new();
    let encoder = JpegEncoder::new_with_quality(&mut data, JPEG_QUALITY);
    scaled.to_rgb8().write_with_encoder(encoder).ok()?;
    Some(data)
}

/// The photo's media type, by its first bytes, as [`super::super::document::is_image`] knows
/// them; anything else it takes is HEIC.
fn media_type(file: &[u8]) -> &'static str {
    const KINDS: [(&[u8], &str); 4] = [
        (b"\x89PNG", "image/png"),
        (b"\xFF\xD8\xFF", "image/jpeg"),
        (b"GIF8", "image/gif"),
        (b"RIFF", "image/webp"),
    ];
    KINDS
        .iter()
        .find(|(start, _)| file.starts_with(start))
        .map_or("image/heic", |(_, media_type)| media_type)
}
