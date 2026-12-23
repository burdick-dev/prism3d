//! Select and validate raster images without rendering or fetching dependencies.

use std::io::Cursor;

use image::{
    ImageDecoder, ImageFormat, Limits,
    codecs::{jpeg::JpegDecoder, png::PngDecoder, webp::WebPDecoder},
};

use super::{COVER_LIMIT, Manifest, Part, find_part, push_new};

const MODEL_PICTURES: &str = "auxiliaries/model pictures/";
const PREFERRED_MODEL_COVER: &str = "auxiliaries/model pictures/title_4_3.webp";
const MAX_MODEL_PHOTOS: usize = 4;
const THUMBNAIL_PATHS: &[&str] = &[
    "Auxiliaries/.thumbnails/thumbnail_3mf.png",
    "Metadata/thumbnail.png",
    "Metadata/plate_1.png",
];
const MAX_DIMENSION: u32 = 4096;
const MAX_PIXELS: u32 = 8 * 1024 * 1024;
const MAX_RASTER_ALLOC: u64 = 64 * 1024 * 1024;

pub(super) fn candidates<'a>(manifest: &'a Manifest, linked: Vec<&'a Part>) -> Vec<&'a Part> {
    let mut model_photos: Vec<_> = manifest
        .parts()
        .iter()
        .filter(|part| {
            let lower = part.path().to_ascii_lowercase();
            lower
                .strip_prefix(MODEL_PICTURES)
                .is_some_and(|file| !file.contains('/'))
                && eligible(part)
        })
        .collect();
    // The DesignerCover name can point to a CDN-only asset. Only actual model
    // picture entries are candidates here; profile photos are a different role.
    model_photos.sort_unstable_by_key(|part| {
        (
            !part.path().eq_ignore_ascii_case(PREFERRED_MODEL_COVER),
            part.path(),
        )
    });
    model_photos.truncate(MAX_MODEL_PHOTOS);
    for part in linked.into_iter().chain(
        THUMBNAIL_PATHS
            .iter()
            .filter_map(|path| find_part(manifest, path).filter(|part| eligible(part))),
    ) {
        push_new(&mut model_photos, part);
    }
    model_photos
}

pub(super) fn eligible(part: &Part) -> bool {
    super::eligible(part, COVER_LIMIT) && format(part.path()).is_some()
}

fn format(path: &str) -> Option<ImageFormat> {
    let (_, extension) = path.rsplit_once('.')?;
    match extension.to_ascii_lowercase().as_str() {
        "png" => Some(ImageFormat::Png),
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "webp" => Some(ImageFormat::WebP),
        _ => None,
    }
}

pub(super) fn content_type(path: &str, bytes: &[u8]) -> Option<&'static str> {
    let expected = format(path)?;
    if image::guess_format(bytes).ok()? != expected {
        return None;
    }
    let input = Cursor::new(bytes);
    match expected {
        ImageFormat::Png => {
            let png = PngDecoder::with_limits(input, limits()).ok()?;
            (!png.is_apng().ok()? && decodes(png)).then_some("image/png")
        }
        ImageFormat::Jpeg => decodes(JpegDecoder::new(input).ok()?).then_some("image/jpeg"),
        ImageFormat::WebP => {
            let webp = WebPDecoder::new(input).ok()?;
            (!webp.has_animation() && decodes(webp)).then_some("image/webp")
        }
        _ => None,
    }
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_RASTER_ALLOC);
    limits
}

fn decodes(mut decoder: impl ImageDecoder) -> bool {
    if !valid_pixel_count(decoder.dimensions()) || decoder.set_limits(limits()).is_err() {
        return false;
    }
    let size = decoder.total_bytes();
    size <= MAX_RASTER_ALLOC
        && usize::try_from(size).is_ok_and(|bytes| decoder.read_image(&mut vec![0; bytes]).is_ok())
}

fn valid_pixel_count((width, height): (u32, u32)) -> bool {
    width != 0 && height != 0 && width.saturating_mul(height) <= MAX_PIXELS
}
