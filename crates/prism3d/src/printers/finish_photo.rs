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
use futures::FutureExt;
use sqlx::PgPool;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use uuid::Uuid;

use super::camera;
use super::camera::Cameras;
use super::pictures;
use super::pictures::Image;
use super::pictures::Pictures;
use super::status::PrinterStatus;
use crate::app::AppState;

/// How often a photo is taken in a print's last stretch.
pub const EVERY: Duration = Duration::from_secs(15);
/// The last stretch, for a printer that says how long is left but not which layer it is on.
const LAST_SECONDS: f64 = 180.0;
/// The last stretch, for a printer that says neither.
const LAST_PROGRESS: f64 = 0.97;
/// Past this, the end G-code is likely running, and may already be moving the bed away.
const DONE_PROGRESS: f64 = 0.995;

/// A job as far as its photos go: the printer's id for it where it gives one, and its name.
#[derive(Clone, Debug, PartialEq)]
struct Job {
    id: Option<String>,
    name: Option<String>,
}

impl Job {
    fn of(update: &PrinterStatus) -> Self {
        Self {
            id: update.job_id.clone(),
            name: job_name(update).map(str::to_string),
        }
    }

    /// Whether `other` is this job: by id when both have one, else by name. `None` when neither
    /// says, as when a printer's name lookup failed once. A printer that gives no id, as a Bambu
    /// printer printing over the LAN does, cannot tell a reprint of the same file apart.
    fn same(&self, other: &Job) -> Option<bool> {
        match (&self.id, &other.id, &self.name, &other.name) {
            (Some(one), Some(two), _, _) => Some(one == two),
            (_, _, Some(one), Some(two)) => Some(one == two),
            _ => None,
        }
    }
}

/// A snapshot being taken on its own task, so a slow camera never holds up the printer's polls.
struct Taking {
    job: Job,
    task: JoinHandle<Option<Image>>,
}

impl Drop for Taking {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// One session's part: the photo being taken, the newest one taken of the job's last stretch,
/// the job whose finish photo is kept, and when the last photo was asked for.
pub(super) struct Finish {
    every: Duration,
    taking: Option<Taking>,
    taken: Option<(Job, Image)>,
    kept: Option<Job>,
    last: Option<Instant>,
}

impl Finish {
    pub(super) fn new(every: Duration) -> Self {
        Self {
            every,
            taking: None,
            taken: None,
            kept: None,
            last: None,
        }
    }

    /// After a saved poll: settles the photos, and in a print's last stretch, starts another.
    /// Gives back a finished job's name and newest photo, to be kept as its finish photo.
    pub(super) fn after_poll(
        &mut self,
        photos: &Pictures,
        printer: Uuid,
        update: &PrinterStatus,
        camera: Option<(&PgPool, &Cameras)>,
    ) -> Option<(String, Image)> {
        let finished = self.settle(photos, printer, update);
        if let (Some(job), Some((pool, cameras))) = (self.due(update, Instant::now()), camera) {
            let (pool, cameras) = (pool.clone(), cameras.clone());
            let task = tokio::spawn(async move {
                let source = camera::of_printer(&pool, &cameras, printer, camera::Purpose::Still)
                    .await
                    .ok()??;
                (!source.discovered()).then_some(())?;
                let bytes = cameras.snapshot(&source).await.ok()?;
                let current = camera::of_printer(&pool, &cameras, printer, camera::Purpose::Still)
                    .await
                    .ok()??;
                let salt = Uuid::new_v4();
                (source.key(salt) == current.key(salt)).then_some(())?;
                Image::photo(bytes)
            });
            self.taking = Some(Taking { job, task });
        }
        finished
    }

    /// A finished job's newest photo is given back, and a stopped or failed job's dropped. A new
    /// job, or none, drops the last finish photo. A printer that cannot be reached changes nothing.
    fn settle(
        &mut self,
        photos: &Pictures,
        printer: Uuid,
        update: &PrinterStatus,
    ) -> Option<(String, Image)> {
        if update.state == "unavailable" {
            return None;
        }
        self.collect();
        let seen = Job::of(update);
        let differs = |job: &Job| job.same(&seen) == Some(false);
        if self.taken.as_ref().is_some_and(|(job, _)| differs(job)) {
            self.taken = None;
        }
        match update.job_state.as_deref() {
            Some("complete") => {
                if self.kept.as_ref().is_some_and(differs) {
                    self.kept = None;
                    photos.forget(printer);
                }
                // Until the poll says which job finished, the photo waits.
                let name = seen.name.clone()?;
                self.taken.as_ref()?.0.same(&seen)?;
                let (_, image) = self.taken.take()?;
                self.kept = Some(seen);
                Some((name, image))
            }
            Some("printing" | "paused") => {
                self.kept = None;
                photos.forget(printer);
                None
            }
            Some("cancelled" | "error") => {
                (self.taking, self.taken) = (None, None);
                None
            }
            _ => {
                (self.taking, self.taken, self.kept) = (None, None, None);
                photos.forget(printer);
                None
            }
        }
    }

    /// The poll that finished a job was not saved, so its photo was not kept: it waits again for
    /// the next poll that is.
    pub(super) fn unsaved(&mut self, image: Option<Image>) {
        if let (Some(image), Some(job)) = (image, self.kept.take()) {
            self.taken = Some((job, image));
        }
    }

    /// Takes the photo the camera has given, if it has.
    fn collect(&mut self) {
        if !self
            .taking
            .as_ref()
            .is_some_and(|taking| taking.task.is_finished())
        {
            return;
        }
        let Some(mut taking) = self.taking.take() else {
            return;
        };
        if let Some(Ok(Some(image))) = (&mut taking.task).now_or_never() {
            self.taken = Some((taking.job.clone(), image));
        }
    }

    /// The job to photograph now: one printing in its last stretch, at most every `every`, and
    /// not while a photo is still being taken.
    fn due(&mut self, update: &PrinterStatus, now: Instant) -> Option<Job> {
        if update.job_state.as_deref() != Some("printing")
            || !last_stretch(update)
            || self.taking.is_some()
        {
            return None;
        }
        job_name(update)?;
        if self
            .last
            .is_some_and(|last| now.duration_since(last) < self.every)
        {
            return None;
        }
        self.last = Some(now);
        Some(Job::of(update))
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
#[path = "finish_photo_tests.rs"]
mod tests;
