//! The slicer's plate image for each printer's current job (#7, Figma Event workflows). The
//! printer's session fetches it once per job, retrying a few times, holds it in memory while the
//! job is current, and serves it to the card. Keeping it with the job's record waits for object
//! storage (#15).

use axum::Router;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::response::Response;
use axum::routing::get;
use uuid::Uuid;

use super::pictures;
use super::pictures::Pictures;
use super::status::PrinterStatus;
use crate::app::AppState;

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
    /// Retire the old image as soon as a poll shows another job or none.
    /// An unreachable printer keeps its last job and image.
    pub(super) fn observe(&mut self, images: &Pictures, printer: Uuid, update: &PrinterStatus) {
        if update.state == "unavailable" {
            return;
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
            return;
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
    }

    /// Only a saved, reachable poll can spend a fetch attempt.
    pub(super) fn start(&mut self, update: &PrinterStatus) -> Option<String> {
        if update.state == "unavailable" || self.tries >= TRIES {
            return None;
        }
        let job = self.job.as_ref()?;
        self.tries += 1;
        Some(job.name.clone())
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

/// The plate image the address names, or 404 when the printer no longer has that image.
async fn plate_image(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(query): Query<pictures::Wanted>,
) -> Response {
    pictures::served(state.sessions.plate_images(), id, query)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;

    use crate::printers::pictures::Image;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n rest";

    fn status(state: Option<&str>, name: Option<&str>) -> PrinterStatus {
        PrinterStatus {
            state: "connected".to_string(),
            errors: Vec::new(),
            job_state: state.map(str::to_string),
            job_name: name.map(str::to_string),
            job_id: None,
            job_progress: None,
            print_duration: None,
            filament_flowed: false,
            remaining_seconds: None,
            readings: None,
        }
    }

    fn png() -> Image {
        Image::new(Bytes::from_static(PNG)).unwrap()
    }

    impl Fetched {
        fn wanted(
            &mut self,
            images: &Pictures,
            printer: Uuid,
            update: &PrinterStatus,
        ) -> Option<String> {
            self.observe(images, printer, update);
            self.start(update)
        }
    }

    #[test]
    fn a_job_is_fetched_until_its_image_arrives_and_an_idle_printer_has_none() {
        let images = Pictures::default();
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
    fn unsaved_and_unreachable_polls_preserve_the_fetch_budget() {
        let images = Pictures::default();
        let printer = Uuid::nil();
        let mut fetched = Fetched::default();
        let printing = status(Some("printing"), Some("bracket.gcode"));
        for _ in 0..TRIES {
            fetched.observe(&images, printer, &printing);
            assert_eq!(
                fetched.wanted(&images, printer, &PrinterStatus::unavailable()),
                None
            );
        }
        for _ in 0..TRIES {
            assert_eq!(
                fetched.wanted(&images, printer, &printing).as_deref(),
                Some("bracket.gcode")
            );
        }
        assert_eq!(fetched.wanted(&images, printer, &printing), None);
    }

    #[test]
    fn a_fetch_cut_short_by_a_control_is_not_a_try() {
        let images = Pictures::default();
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
        let images = Pictures::default();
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
        let images = Pictures::default();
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
        let images = Pictures::default();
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
