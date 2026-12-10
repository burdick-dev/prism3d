//! The slicer's plate image for each printer's current job (#7, Figma Event workflows). It is
//! fetched once per job by the printer's session, held in memory while the job is current, and
//! served to the card. Keeping it with the job's record waits for object storage (#15).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;

use axum::Router;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use bytes::Bytes;
use uuid::Uuid;

use super::status::PrinterStatus;
use crate::app::AppState;

/// The most a plate image may be. A slicer's thumbnail is a few tens of kilobytes.
pub(crate) const MAX_BYTES: usize = 2 * 1024 * 1024;

/// A PNG or JPEG, checked by its first bytes rather than by what the printer said it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Image {
    bytes: Bytes,
    content_type: &'static str,
}

impl Image {
    /// `None` unless `bytes` is a PNG or a JPEG no larger than `MAX_BYTES`.
    pub(crate) fn new(bytes: Bytes) -> Option<Self> {
        if bytes.len() > MAX_BYTES {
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

/// Each printer's plate image, by printer, with the job it belongs to.
#[derive(Clone, Default)]
pub(crate) struct PlateImages(Arc<Mutex<HashMap<Uuid, (String, Image)>>>);

impl PlateImages {
    /// The job the printer's image belongs to, which the card puts in the image's address.
    pub(crate) fn job(&self, printer: Uuid) -> Option<String> {
        let images = self.0.lock().expect("plate images");
        images.get(&printer).map(|(job, _)| job.clone())
    }

    fn image(&self, printer: Uuid) -> Option<Image> {
        let images = self.0.lock().expect("plate images");
        images.get(&printer).map(|(_, image)| image.clone())
    }

    fn keep(&self, printer: Uuid, job: String, image: Option<Image>) {
        let mut images = self.0.lock().expect("plate images");
        match image {
            Some(image) => images.insert(printer, (job, image)),
            None => images.remove(&printer),
        };
    }

    pub(crate) fn forget(&self, printer: Uuid) {
        self.0.lock().expect("plate images").remove(&printer);
    }
}

/// One session's part: which job it last fetched an image for, so each job is asked about once.
#[derive(Default)]
pub(super) struct Fetched(Option<String>);

impl Fetched {
    /// The job whose image `update` calls for, when it is not the one already fetched. A printer
    /// with no job, or no job name, has no image; one that cannot be reached keeps the last.
    pub(super) fn wanted(
        &mut self,
        images: &PlateImages,
        printer: Uuid,
        update: &PrinterStatus,
    ) -> Option<String> {
        if update.state == "unavailable" {
            return None;
        }
        let job = update
            .job_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .filter(|_| !matches!(update.job_state.as_deref(), None | Some("standby")));
        let Some(job) = job else {
            self.0 = None;
            images.forget(printer);
            return None;
        };
        if self.0.as_deref() == Some(job) {
            return None;
        }
        self.0 = Some(job.to_string());
        Some(job.to_string())
    }

    pub(super) fn keep(images: &PlateImages, printer: Uuid, job: String, image: Option<Image>) {
        images.keep(printer, job, image);
    }
}

pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/api/printers/{id}/plate-image", get(plate_image))
}

/// The current job's plate image, or 404 when the printer has none. Its address carries the job,
/// so a cached image is never another job's.
async fn plate_image(State(state): State<AppState>, Path(id): Path<Uuid>) -> Response {
    let Some(image) = state.sessions.plate_images().image(id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, image.content_type),
            (header::CACHE_CONTROL, "private, max-age=3600"),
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

    fn status(state: Option<&str>, name: Option<&str>) -> PrinterStatus {
        PrinterStatus {
            state: "connected".to_string(),
            job_state: state.map(str::to_string),
            job_name: name.map(str::to_string),
            job_id: None,
            job_progress: None,
            print_duration: None,
            remaining_seconds: None,
            readings: None,
        }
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
    fn each_job_is_fetched_once_and_an_idle_printer_has_no_image() {
        let images = PlateImages::default();
        let printer = Uuid::nil();
        let mut fetched = Fetched::default();
        let printing = status(Some("printing"), Some("bracket.gcode"));
        assert_eq!(
            fetched.wanted(&images, printer, &printing).as_deref(),
            Some("bracket.gcode")
        );
        Fetched::keep(
            &images,
            printer,
            "bracket.gcode".to_string(),
            Image::new(Bytes::from_static(PNG)),
        );
        assert_eq!(fetched.wanted(&images, printer, &printing), None);
        let ended = status(Some("complete"), Some("bracket.gcode"));
        assert_eq!(fetched.wanted(&images, printer, &ended), None);
        assert_eq!(images.job(printer).as_deref(), Some("bracket.gcode"));

        let mut gone = status(None, None);
        gone.state = "unavailable".to_string();
        assert_eq!(fetched.wanted(&images, printer, &gone), None);
        assert!(images.job(printer).is_some());

        assert_eq!(
            fetched.wanted(&images, printer, &status(Some("standby"), Some(""))),
            None
        );
        assert_eq!(images.job(printer), None);
        let next = status(Some("printing"), Some("lid.gcode"));
        assert_eq!(
            fetched.wanted(&images, printer, &next).as_deref(),
            Some("lid.gcode")
        );
    }
}
