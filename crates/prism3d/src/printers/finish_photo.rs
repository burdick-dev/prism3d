//! The finish photo (#7): a photo of a print that finished, from the printer's camera. While a
//! print is in its last stretch, its session takes a snapshot every so often, opening the camera
//! only then, and keeps the newest. If the print finishes, that one is the job's finish photo. A
//! stopped or failed print gets none. Prism3D does not move the bed for it.

use std::time::Duration;

use axum::Router;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::response::Response;
use axum::routing::get;
use tokio::time::Instant;
use uuid::Uuid;

use super::pictures;
use super::pictures::Image;
use super::pictures::Pictures;
use super::status::PrinterStatus;
use crate::app::AppState;

/// How often a photo is taken in a print's last stretch.
const EVERY: Duration = Duration::from_secs(15);
/// The last stretch, for a printer that says how long is left but not which layer it is on.
const LAST_SECONDS: f64 = 180.0;
/// The last stretch, for a printer that says neither.
const LAST_PROGRESS: f64 = 0.97;
/// Past this, the end G-code is likely running, and may already be moving the bed away.
const DONE_PROGRESS: f64 = 0.995;

/// One session's part: the newest photo of the job's last stretch, and when it was taken.
#[derive(Default)]
pub(super) struct Finish {
    taken: Option<(String, Image)>,
    last: Option<Instant>,
}

impl Finish {
    /// Settles the photos after a poll. A finished job's newest photo is given back, to be kept as
    /// its finish photo; a stopped or failed job's is dropped. A new job, or none, drops the last
    /// job's finish photo. A printer that cannot be reached changes nothing.
    pub(super) fn settle(
        &mut self,
        photos: &Pictures,
        printer: Uuid,
        update: &PrinterStatus,
    ) -> Option<(String, Image)> {
        if update.state == "unavailable" {
            return None;
        }
        let name = job_name(update);
        match update.job_state.as_deref() {
            Some("complete") => self
                .taken
                .take()
                .filter(|(job, _)| Some(job.as_str()) == name),
            Some("printing" | "paused") => {
                photos.forget(printer);
                if self
                    .taken
                    .as_ref()
                    .is_some_and(|(job, _)| Some(job.as_str()) != name)
                {
                    self.taken = None;
                }
                None
            }
            Some("cancelled" | "error") => {
                self.taken = None;
                None
            }
            _ => {
                self.taken = None;
                photos.forget(printer);
                None
            }
        }
    }

    /// The job to photograph now: one printing in its last stretch, at most every `EVERY`.
    pub(super) fn due(&mut self, update: &PrinterStatus, now: Instant) -> Option<String> {
        if update.job_state.as_deref() != Some("printing") || !last_stretch(update) {
            return None;
        }
        let name = job_name(update)?;
        if self
            .last
            .is_some_and(|last| now.duration_since(last) < EVERY)
        {
            return None;
        }
        self.last = Some(now);
        Some(name.to_string())
    }

    /// Keeps `image` as the newest photo of `job`'s last stretch.
    pub(super) fn taken(&mut self, job: String, image: Image) {
        self.taken = Some((job, image));
    }
}

fn job_name(update: &PrinterStatus) -> Option<&str> {
    update
        .job_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

/// Whether the print is in its last stretch: its last layer, else its last few minutes, else
/// nearly all of it done, by whatever the printer says. Not once it is all but done, when the end
/// G-code may be moving the bed.
fn last_stretch(update: &PrinterStatus) -> bool {
    if update
        .job_progress
        .is_some_and(|done| done >= DONE_PROGRESS)
    {
        return false;
    }
    let details = update.readings.as_ref().map(|readings| &readings.details);
    if let Some((layer, total)) =
        details.and_then(|details| Some((details.layer?, details.total_layers?)))
    {
        return layer >= total;
    }
    if let Some(left) = update.remaining_seconds {
        return left <= LAST_SECONDS;
    }
    update
        .job_progress
        .is_some_and(|done| done >= LAST_PROGRESS)
}

pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/api/printers/{id}/finish-photo", get(finish_photo))
}

/// The finish photo the address names, or 404 when the printer no longer has that photo.
async fn finish_photo(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(query): Query<pictures::Wanted>,
) -> Response {
    pictures::served(state.sessions.finish_photos(), id, query)
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;

    use super::*;
    use crate::printers::status::Readings;

    fn status(state: &str, name: &str) -> PrinterStatus {
        PrinterStatus {
            state: "connected".to_string(),
            job_state: Some(state.to_string()),
            job_name: Some(name.to_string()),
            job_id: None,
            job_progress: None,
            print_duration: None,
            remaining_seconds: None,
            readings: None,
        }
    }

    fn on_layer(layer: u32, total: u32) -> PrinterStatus {
        let mut update = status("printing", "lid");
        let mut readings = Readings::default();
        readings.details.layer = Some(layer);
        readings.details.total_layers = Some(total);
        update.readings = Some(readings);
        update
    }

    fn photo() -> Image {
        Image::photo(Bytes::from_static(b"\xff\xd8\xff photo")).unwrap()
    }

    #[test]
    fn the_last_stretch_is_the_last_layer_else_the_last_minutes_else_nearly_done() {
        assert!(!last_stretch(&on_layer(239, 240)));
        assert!(last_stretch(&on_layer(240, 240)));
        let mut update = status("printing", "lid");
        update.remaining_seconds = Some(200.0);
        assert!(!last_stretch(&update));
        update.remaining_seconds = Some(120.0);
        assert!(last_stretch(&update));
        let mut update = status("printing", "lid");
        update.job_progress = Some(0.5);
        assert!(!last_stretch(&update));
        update.job_progress = Some(0.98);
        assert!(last_stretch(&update));
        update.job_progress = Some(0.999);
        assert!(
            !last_stretch(&update),
            "the end G-code may be moving the bed"
        );
    }

    #[test]
    fn photos_are_taken_every_so_often_in_the_last_stretch_only() {
        let mut finish = Finish::default();
        let start = Instant::now();
        assert_eq!(finish.due(&on_layer(10, 240), start), None);
        assert_eq!(
            finish.due(&on_layer(240, 240), start).as_deref(),
            Some("lid")
        );
        assert_eq!(finish.due(&on_layer(240, 240), start + EVERY / 2), None);
        assert!(finish.due(&on_layer(240, 240), start + EVERY).is_some());
        let mut paused = on_layer(240, 240);
        paused.job_state = Some("paused".to_string());
        assert_eq!(finish.due(&paused, start + EVERY * 3), None);
    }

    #[test]
    fn only_a_finished_job_keeps_its_newest_photo() {
        let photos = Pictures::default();
        let printer = Uuid::nil();
        let mut finish = Finish::default();
        finish.taken("lid".to_string(), photo());
        assert_eq!(
            finish.settle(&photos, printer, &status("complete", "lid")),
            Some(("lid".to_string(), photo()))
        );
        assert_eq!(
            finish.settle(&photos, printer, &status("complete", "lid")),
            None
        );

        for ended in ["cancelled", "error"] {
            finish.taken("lid".to_string(), photo());
            assert_eq!(finish.settle(&photos, printer, &status(ended, "lid")), None);
            assert_eq!(
                finish.settle(&photos, printer, &status("complete", "lid")),
                None
            );
        }

        finish.taken("lid".to_string(), photo());
        let next = status("printing", "box");
        assert_eq!(finish.settle(&photos, printer, &next), None);
        assert_eq!(
            finish.settle(&photos, printer, &status("complete", "box")),
            None
        );
    }

    #[test]
    fn a_finish_photo_stays_until_another_job_or_none() {
        let photos = Pictures::default();
        let printer = Uuid::nil();
        let mut finish = Finish::default();
        photos.keep(printer, "lid".to_string(), photo());
        let mut gone = status("complete", "lid");
        gone.state = "unavailable".to_string();
        finish.settle(&photos, printer, &gone);
        finish.settle(&photos, printer, &status("complete", "lid"));
        assert!(photos.shown(printer, Some("lid")).is_some());
        finish.settle(&photos, printer, &status("printing", "box"));
        assert_eq!(photos.shown(printer, Some("lid")), None);
        photos.keep(printer, "lid".to_string(), photo());
        let mut idle = status("standby", "");
        idle.job_name = None;
        finish.settle(&photos, printer, &idle);
        assert_eq!(photos.shown(printer, Some("lid")), None);
    }
}
