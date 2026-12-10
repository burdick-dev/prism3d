//! The slicer's plate image for each printer's current job (#7, Figma Event workflows). The
//! printer's session fetches it once per job, retrying a few times, holds it in memory while the
//! job is current, and serves it to the card. Keeping it with the job's record waits for object
//! storage (#15).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;

use axum::Router;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use bytes::Bytes;
use serde::Deserialize;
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

/// A printer's plate image, the job it was fetched for, and a key of its own that the card puts
/// in the image's address.
struct Kept {
    job: String,
    key: String,
    image: Image,
}

/// Each printer's plate image, by printer.
#[derive(Clone, Default)]
pub(crate) struct PlateImages(Arc<Mutex<HashMap<Uuid, Kept>>>);

impl PlateImages {
    /// The image's key, when the printer has an image for `job`, the job the card shows.
    pub(crate) fn shown(&self, printer: Uuid, job: Option<&str>) -> Option<String> {
        let job = job.map(str::trim)?;
        let images = self.0.lock().expect("plate images");
        images
            .get(&printer)
            .filter(|kept| kept.job == job)
            .map(|kept| kept.key.clone())
    }

    /// The image whose key is `key`, so an address never gets a later image than its own.
    fn image(&self, printer: Uuid, key: &str) -> Option<Image> {
        let images = self.0.lock().expect("plate images");
        images
            .get(&printer)
            .filter(|kept| kept.key == key)
            .map(|kept| kept.image.clone())
    }

    /// Keeps `job`'s image under a new key, so a reprint's image never shares an address.
    pub(super) fn keep(&self, printer: Uuid, job: String, image: Image) {
        let key = Uuid::new_v4().simple().to_string();
        let kept = Kept { job, key, image };
        self.0.lock().expect("plate images").insert(printer, kept);
    }

    pub(crate) fn forget(&self, printer: Uuid) {
        self.0.lock().expect("plate images").remove(&printer);
    }
}

/// How many times a session asks for one job's image before it gives up on that job.
const TRIES: u8 = 3;

/// One session's part: the job it is fetching an image for, and how many times it has asked.
#[derive(Default)]
pub(super) struct Fetched {
    job: Option<Job>,
    tries: u8,
}

/// A job as far as its image goes: its name, told apart by the printer's job id where it has one,
/// and by the plate, since one project can print its plates one after another under one name.
#[derive(Clone, PartialEq, Eq)]
struct Job {
    id: Option<String>,
    plate: Option<u32>,
    name: String,
}

impl Fetched {
    /// The job whose image `update` calls for, until it is fetched or asked for `TRIES` times. A
    /// printer with no job, or no job name, has no image; one that cannot be reached keeps the
    /// last. A new job drops the last job's image.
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
            self.job = None;
            images.forget(printer);
            return None;
        };
        let seen = Job {
            id: update.job_id.clone(),
            plate: update
                .readings
                .as_ref()
                .and_then(|readings| readings.details.plate),
            name: job.to_string(),
        };
        match &mut self.job {
            Some(known) if *known == seen => {}
            // Moonraker can learn the job's id a poll after its name.
            Some(known)
                if known.id.is_none()
                    && Job {
                        id: None,
                        ..seen.clone()
                    } == *known =>
            {
                known.id = seen.id;
            }
            _ => {
                self.job = Some(seen);
                self.tries = 0;
                images.forget(printer);
            }
        }
        if self.tries >= TRIES {
            return None;
        }
        self.tries += 1;
        Some(job.to_string())
    }

    /// The image arrived, so the job is not asked about again.
    pub(super) fn done(&mut self) {
        self.tries = TRIES;
    }

    /// A control cut the fetch short. The printer did not refuse it, so it is not a try.
    pub(super) fn interrupted(&mut self) {
        self.tries = self.tries.saturating_sub(1);
    }
}

pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/api/printers/{id}/plate-image", get(plate_image))
}

#[derive(Deserialize)]
struct ImageQuery {
    image: Option<String>,
}

/// The plate image the address names, or 404 when the printer no longer has that image.
async fn plate_image(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(query): Query<ImageQuery>,
) -> Response {
    let image = query
        .image
        .and_then(|key| state.sessions.plate_images().image(id, &key));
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

    fn png() -> Image {
        Image::new(Bytes::from_static(PNG)).unwrap()
    }

    #[test]
    fn a_job_is_fetched_until_its_image_arrives_and_an_idle_printer_has_none() {
        let images = PlateImages::default();
        let printer = Uuid::nil();
        let mut fetched = Fetched::default();
        let printing = status(Some("printing"), Some("bracket.gcode"));
        for _ in 0..TRIES {
            assert_eq!(
                fetched.wanted(&images, printer, &printing).as_deref(),
                Some("bracket.gcode")
            );
        }
        assert_eq!(fetched.wanted(&images, printer, &printing), None);

        let mut fetched = Fetched::default();
        assert!(fetched.wanted(&images, printer, &printing).is_some());
        images.keep(printer, "bracket.gcode".to_string(), png());
        fetched.done();
        assert_eq!(fetched.wanted(&images, printer, &printing), None);
        let ended = status(Some("complete"), Some("bracket.gcode"));
        assert_eq!(fetched.wanted(&images, printer, &ended), None);
        assert!(images.shown(printer, Some("bracket.gcode")).is_some());

        let mut gone = status(None, None);
        gone.state = "unavailable".to_string();
        assert_eq!(fetched.wanted(&images, printer, &gone), None);
        assert!(images.shown(printer, Some("bracket.gcode")).is_some());

        assert_eq!(
            fetched.wanted(&images, printer, &status(Some("standby"), Some(""))),
            None
        );
        assert_eq!(images.shown(printer, Some("bracket.gcode")), None);
        let next = status(Some("printing"), Some("lid.gcode"));
        assert_eq!(
            fetched.wanted(&images, printer, &next).as_deref(),
            Some("lid.gcode")
        );
    }

    #[test]
    fn a_fetch_cut_short_by_a_control_is_not_a_try() {
        let images = PlateImages::default();
        let printer = Uuid::nil();
        let mut fetched = Fetched::default();
        let printing = status(Some("printing"), Some("bracket.gcode"));
        for _ in 0..TRIES * 2 {
            assert!(fetched.wanted(&images, printer, &printing).is_some());
            fetched.interrupted();
        }
        for _ in 0..TRIES {
            assert!(fetched.wanted(&images, printer, &printing).is_some());
        }
        assert_eq!(fetched.wanted(&images, printer, &printing), None);
    }

    #[test]
    fn a_reprint_of_the_same_file_is_fetched_again_but_a_late_id_is_not_a_reprint() {
        let images = PlateImages::default();
        let printer = Uuid::nil();
        let mut fetched = Fetched::default();
        let mut first = status(Some("printing"), Some("bracket.gcode"));
        assert!(fetched.wanted(&images, printer, &first).is_some());
        images.keep(printer, "bracket.gcode".to_string(), png());
        fetched.done();
        first.job_id = Some("41".to_string());
        assert_eq!(fetched.wanted(&images, printer, &first), None);
        assert!(images.shown(printer, Some("bracket.gcode")).is_some());

        let mut reprint = first.clone();
        reprint.job_id = Some("42".to_string());
        assert_eq!(
            fetched.wanted(&images, printer, &reprint).as_deref(),
            Some("bracket.gcode")
        );
        assert_eq!(images.shown(printer, Some("bracket.gcode")), None);
    }

    #[test]
    fn the_next_plate_of_the_same_project_is_fetched_again() {
        let images = PlateImages::default();
        let printer = Uuid::nil();
        let mut fetched = Fetched::default();
        let on_plate = |plate| {
            let mut update = status(Some("printing"), Some("tray"));
            let mut readings = crate::printers::status::Readings::default();
            readings.details.plate = Some(plate);
            update.readings = Some(readings);
            update
        };
        assert!(fetched.wanted(&images, printer, &on_plate(1)).is_some());
        images.keep(printer, "tray".to_string(), png());
        fetched.done();
        assert_eq!(fetched.wanted(&images, printer, &on_plate(1)), None);
        assert_eq!(
            fetched.wanted(&images, printer, &on_plate(2)).as_deref(),
            Some("tray")
        );
        assert_eq!(images.shown(printer, Some("tray")), None);
    }

    #[test]
    fn an_image_is_shown_and_served_only_for_its_own_job_and_key() {
        let images = PlateImages::default();
        let printer = Uuid::nil();
        images.keep(printer, "bracket.gcode".to_string(), png());
        assert_eq!(images.shown(printer, Some("lid.gcode")), None);
        assert_eq!(images.shown(printer, None), None);
        let key = images.shown(printer, Some(" bracket.gcode ")).unwrap();
        assert_eq!(images.image(printer, &key), Some(png()));

        images.keep(printer, "bracket.gcode".to_string(), png());
        assert_eq!(images.image(printer, &key), None);
    }
}
