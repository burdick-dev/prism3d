//! Only the exact frame a person inspected can become a reference. Unconfirmed
//! photos stay in memory for at most five minutes and never enter the database.
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use image::codecs::jpeg::JpegEncoder;
use serde::Serialize;
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

pub(super) fn prepare(bytes: &[u8], rotation: i16) -> Option<Vec<u8>> {
    let mut image = crate::jpeg::decode(bytes)?;
    if image.width().min(image.height()) < 100 {
        return None;
    }
    if image.width().max(image.height()) > 960 {
        image = image.thumbnail(960, 960);
    }
    let image = match rotation {
        90 => image.rotate90(),
        180 => image.rotate180(),
        270 => image.rotate270(),
        _ => image,
    };
    let mut jpeg = Vec::new();
    image
        .write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, 85))
        .ok()?;
    (jpeg.len() <= 1024 * 1024).then_some(jpeg)
}

#[derive(Serialize)]
pub(super) struct Preview {
    token: Uuid,
    #[serde(serialize_with = "super::image_url")]
    image: Vec<u8>,
}

struct Pending {
    printer: Uuid,
    revision: Uuid,
    token: Uuid,
    expires: Instant,
    image: Vec<u8>,
}

#[derive(Clone)]
pub(in crate::printers) struct Previews {
    photos: Arc<Mutex<VecDeque<Pending>>>,
    captures: Arc<Semaphore>,
}

impl Default for Previews {
    fn default() -> Self {
        Self {
            photos: Arc::default(),
            captures: Arc::new(Semaphore::new(2)),
        }
    }
}

impl Previews {
    pub(super) fn permit(&self) -> ApiResult<OwnedSemaphorePermit> {
        self.captures
            .clone()
            .try_acquire_owned()
            .map_err(|_no_permit| ApiError::Unavailable("camera_busy"))
    }

    pub(super) async fn hold(
        &self,
        printer: Uuid,
        revision: Uuid,
        started: Instant,
        image: Vec<u8>,
    ) -> ApiResult<Preview> {
        let token = Uuid::new_v4();
        let mut photos = self.photos.lock().await;
        let start_timer = photos.is_empty();
        let expires = started + Duration::from_secs(300);
        if expires <= Instant::now()
            || photos
                .iter()
                .any(|p| p.printer == printer && p.expires > expires)
        {
            return Err(ApiError::Conflict("preview_expired"));
        }
        photos.retain(|p| p.printer != printer);
        if photos.len() >= 16 {
            photos.pop_front();
        }
        photos.push_back(Pending {
            printer,
            revision,
            token,
            expires,
            image: image.clone(),
        });
        if start_timer {
            tokio::spawn(self.clone().expire(expires));
        }
        Ok(Preview { token, image })
    }

    async fn expire(self, mut next: Instant) {
        loop {
            tokio::time::sleep_until(next).await;
            let mut photos = self.photos.lock().await;
            photos.retain(|p| p.expires > Instant::now());
            let Some(earliest) = photos.iter().map(|p| p.expires).min() else {
                break;
            };
            next = earliest;
        }
    }

    pub(super) async fn photo(
        &self,
        printer: Uuid,
        revision: Uuid,
        token: Uuid,
    ) -> ApiResult<Vec<u8>> {
        self.photos
            .lock()
            .await
            .iter()
            .find(|p| {
                p.printer == printer
                    && p.revision == revision
                    && p.token == token
                    && p.expires > Instant::now()
            })
            .map(|p| p.image.clone())
            .ok_or(ApiError::Conflict("preview_expired"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_the_saved_frame_and_applies_rotation_before_comparison() {
        for (width, height, rotation, expected) in [
            (1920, 1080, 180, Some((960, 540))),
            (1080, 1920, 270, Some((960, 540))),
            (96, 96, 0, None),
        ] {
            let mut bytes = vec![];
            JpegEncoder::new(&mut bytes)
                .encode_image(&image::RgbImage::new(width, height))
                .unwrap();
            let actual = prepare(&bytes, rotation).map(|jpeg| {
                let saved = crate::jpeg::decode(&jpeg).unwrap();
                (saved.width(), saved.height())
            });
            assert_eq!(actual, expected);
        }
    }

    #[tokio::test]
    async fn preview_storage_and_work_are_bounded_across_printers() {
        let queue = Previews::default();
        let _first = queue.permit().unwrap();
        let _second = queue.permit().unwrap();
        assert!(queue.permit().is_err());
        for _ in 0..17 {
            queue
                .hold(Uuid::new_v4(), Uuid::new_v4(), Instant::now(), vec![1])
                .await
                .unwrap();
        }
        assert_eq!(queue.photos.lock().await.len(), 16);
    }

    #[tokio::test(start_paused = true)]
    async fn only_the_latest_preview_is_available_until_expiry() {
        let queue = Previews::default();
        let printer = Uuid::new_v4();
        let revision = Uuid::new_v4();
        let started = Instant::now();
        let first = queue
            .hold(printer, revision, started, vec![1])
            .await
            .unwrap();
        tokio::time::advance(Duration::from_secs(150)).await;
        let latest = queue
            .hold(printer, revision, Instant::now(), vec![2])
            .await
            .unwrap();
        assert!(
            queue
                .hold(printer, revision, started, vec![3])
                .await
                .is_err()
        );
        assert!(queue.photo(printer, revision, first.token).await.is_err());
        tokio::time::advance(Duration::from_secs(151)).await;
        tokio::task::yield_now().await;
        assert_eq!(
            queue.photo(printer, revision, latest.token).await.unwrap(),
            vec![2]
        );
        tokio::time::advance(Duration::from_secs(150)).await;
        tokio::task::yield_now().await;
        assert!(queue.photo(printer, revision, latest.token).await.is_err());
        assert!(queue.photos.lock().await.is_empty());
    }
}
