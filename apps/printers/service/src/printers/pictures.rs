//! Pictures of each printer's current job, held in memory while the job is current: the slicer's
//! plate image and the finish photo (#7). Each is served under a key of its own, so an address
//! never gets a later picture. Keeping them with the job's record waits for object storage (#15).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;

use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;
use bytes::Bytes;
use serde::Deserialize;
use tokio::sync::broadcast;
use uuid::Uuid;

/// The most a plate image may be. A slicer's thumbnail is a few tens of kilobytes.
pub(crate) const MAX_BYTES: usize = 2 * 1024 * 1024;
/// The most a camera's photo may be: its largest JPEG frame.
const MAX_PHOTO_BYTES: usize = 8 * 1024 * 1024;

/// A PNG or JPEG, checked by its first bytes rather than by what the printer said it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Image {
    bytes: Bytes,
    content_type: &'static str,
}

impl Image {
    /// `None` unless `bytes` is a PNG or a JPEG no larger than `MAX_BYTES`.
    pub(crate) fn new(bytes: Bytes) -> Option<Self> {
        Self::within(bytes, MAX_BYTES)
    }

    /// A camera's photo, which may be larger than a slicer's thumbnail.
    pub(crate) fn photo(bytes: Bytes) -> Option<Self> {
        Self::within(bytes, MAX_PHOTO_BYTES)
    }

    fn within(bytes: Bytes, most: usize) -> Option<Self> {
        if bytes.len() > most {
            return None;
        }
        let content_type = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if bytes.starts_with(b"\xff\xd8\xff") {
            "image/jpeg"
        } else {
            return None;
        };
        Some(Self {
            bytes,
            content_type,
        })
    }
}

/// Reads a printer's answer as a plate image, stopping as soon as it is larger than `MAX_BYTES`,
/// whether or not the printer said how long it is.
pub(crate) async fn read(mut response: reqwest::Response) -> Option<Image> {
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|length| length > MAX_BYTES as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > MAX_BYTES {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Image::new(Bytes::from(bytes))
}

/// A printer's picture, the job it belongs to, and a key of its own that the card puts in the
/// picture's address.
struct Kept {
    job: String,
    key: String,
    image: Image,
}

/// One picture per printer, such as its job's plate image or finish photo. A picture kept or
/// forgotten is announced on `nudges`, since the card shows it and no table holds it (ADR 0020).
#[derive(Clone)]
pub(crate) struct Pictures {
    kept: Arc<Mutex<HashMap<Uuid, Kept>>>,
    nudges: broadcast::Sender<Uuid>,
}

impl Default for Pictures {
    /// Pictures that announce to no one.
    fn default() -> Self {
        Self::announcing(broadcast::channel(1).0)
    }
}

impl Pictures {
    pub(crate) fn announcing(nudges: broadcast::Sender<Uuid>) -> Self {
        Self {
            kept: Arc::default(),
            nudges,
        }
    }

    fn nudge(&self, printer: Uuid) {
        // No one listening is not a failure.
        let _ = self.nudges.send(printer);
    }

    /// The image's key, when the printer has an image for `job`, the job the card shows.
    pub(crate) fn shown(&self, printer: Uuid, job: Option<&str>) -> Option<String> {
        let job = job.map(str::trim)?;
        let images = self.kept.lock().expect("pictures");
        images
            .get(&printer)
            .filter(|kept| kept.job == job)
            .map(|kept| kept.key.clone())
    }

    /// The image whose key is `key`, so an address never gets a later image than its own.
    pub(super) fn image(&self, printer: Uuid, key: &str) -> Option<Image> {
        let images = self.kept.lock().expect("pictures");
        images
            .get(&printer)
            .filter(|kept| kept.key == key)
            .map(|kept| kept.image.clone())
    }

    /// Keeps `job`'s image under a new key, so a reprint's image never shares an address.
    pub(super) fn keep(&self, printer: Uuid, job: String, image: Image) {
        let key = Uuid::new_v4().simple().to_string();
        let kept = Kept { job, key, image };
        self.kept.lock().expect("pictures").insert(printer, kept);
        self.nudge(printer);
    }

    pub(crate) fn forget(&self, printer: Uuid) {
        if self
            .kept
            .lock()
            .expect("pictures")
            .remove(&printer)
            .is_some()
        {
            self.nudge(printer);
        }
    }
}

/// The key a picture's address names.
#[derive(Deserialize)]
pub(super) struct Wanted {
    image: Option<String>,
}

/// The picture the address names, or 404 when the printer no longer has that picture.
pub(super) fn served(pictures: &Pictures, printer: Uuid, wanted: Wanted) -> Response {
    let image = wanted.image.and_then(|key| pictures.image(printer, &key));
    let Some(image) = image else {
        return StatusCode::NOT_FOUND.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, image.content_type),
            // Like the camera's frames: nothing of the workshop stays in the browser after
            // signing out.
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        image.bytes,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n rest";

    #[test]
    fn a_picture_kept_or_forgotten_is_announced_by_its_printer() {
        let (nudges, mut heard) = broadcast::channel(4);
        let pictures = Pictures::announcing(nudges);
        let printer = Uuid::from_u128(7);
        let image = Image::new(Bytes::from_static(PNG)).unwrap();

        pictures.keep(printer, "bracket".to_string(), image);
        assert_eq!(heard.try_recv(), Ok(printer));
        pictures.forget(printer);
        assert_eq!(heard.try_recv(), Ok(printer));
        // Forgetting what was never kept changes nothing the card shows.
        pictures.forget(printer);
        assert!(heard.try_recv().is_err());
    }

    #[test]
    fn only_a_png_or_jpeg_of_a_sensible_size_is_an_image() {
        assert_eq!(
            Image::new(Bytes::from_static(PNG)).unwrap().content_type,
            "image/png"
        );
        let jpeg = Bytes::from_static(b"\xff\xd8\xff\xe0 rest");
        assert_eq!(Image::new(jpeg).unwrap().content_type, "image/jpeg");
        assert_eq!(
            Image::new(Bytes::from_static(b"<svg onload=alert(1)>")),
            None
        );
        let mut big = PNG.to_vec();
        big.resize(MAX_BYTES + 1, 0);
        assert_eq!(Image::new(Bytes::from(big)), None);
    }

    #[test]
    fn a_photo_may_be_larger_than_a_thumbnail_but_is_still_a_jpeg() {
        let mut photo = b"\xff\xd8\xff".to_vec();
        photo.resize(MAX_BYTES + 1, 0);
        assert_eq!(Image::new(Bytes::from(photo.clone())), None);
        assert!(Image::photo(Bytes::from(photo.clone())).is_some());
        photo.resize(MAX_PHOTO_BYTES + 1, 0);
        assert_eq!(Image::photo(Bytes::from(photo)), None);
    }
}
