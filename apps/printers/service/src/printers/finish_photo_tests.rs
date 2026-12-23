//! When finish photos are taken, and which job keeps one.

use bytes::Bytes;

use super::*;
use crate::printers::status::Readings;

fn status(state: &str, name: &str) -> PrinterStatus {
    PrinterStatus {
        state: "connected".to_string(),
        errors: Vec::new(),
        job_state: Some(state.to_string()),
        job_name: Some(name.to_string()),
        job_id: None,
        job_progress: None,
        print_duration: None,
        filament_flowed: false,
        remaining_seconds: None,
        readings: None,
    }
}

fn with_id(mut update: PrinterStatus, id: &str) -> PrinterStatus {
    update.job_id = Some(id.to_string());
    update
}

fn on_layer(layer: u32, total: u32) -> PrinterStatus {
    let mut update = status("printing", "lid");
    let mut readings = Readings::default();
    readings.details.layer = Some(layer);
    readings.details.total_layers = Some(total);
    update.readings = Some(readings);
    update
}

fn photo() -> Candidate {
    Candidate {
        revision: Uuid::nil(),
        image: Image::photo(Bytes::from_static(b"\xff\xd8\xff photo")).unwrap(),
    }
}

/// A session's part with `job`'s newest photo taken.
fn taken(job: &PrinterStatus) -> Finish {
    let mut finish = Finish::new(EVERY);
    finish.taken = Some((Job::of(job), photo()));
    finish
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
fn photos_are_asked_for_every_so_often_in_the_last_stretch_only() {
    let mut finish = Finish::new(EVERY);
    let start = Instant::now();
    assert_eq!(finish.due(&on_layer(10, 240), start), None);
    assert!(finish.due(&on_layer(240, 240), start).is_some());
    assert_eq!(finish.due(&on_layer(240, 240), start + EVERY / 2), None);
    assert!(finish.due(&on_layer(240, 240), start + EVERY).is_some());
    let mut paused = on_layer(240, 240);
    paused.job_state = Some("paused".to_string());
    assert_eq!(finish.due(&paused, start + EVERY * 3), None);
}

#[tokio::test]
async fn a_photo_is_taken_on_its_own_task_and_one_at_a_time() {
    let mut finish = Finish::new(Duration::ZERO);
    let (send, receive) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(async move { receive.await.ok() });
    finish.taking = Some(Taking {
        job: Job::of(&on_layer(240, 240)),
        task,
    });
    assert_eq!(finish.due(&on_layer(240, 240), Instant::now()), None);
    finish.collect();
    assert!(finish.taken.is_none() && finish.taking.is_some());
    send.send(photo()).unwrap();
    while !finish.taking.as_ref().unwrap().task.is_finished() {
        tokio::task::yield_now().await;
    }
    finish.collect();
    assert_eq!(
        finish.taken.as_ref().map(|(_, image)| image),
        Some(&photo())
    );
    assert!(finish.due(&on_layer(240, 240), Instant::now()).is_some());
}

#[test]
fn only_a_finished_job_keeps_its_newest_photo() {
    let photos = Pictures::default();
    let printer = Uuid::nil();
    let lid = status("complete", "lid");
    let mut finish = taken(&lid);
    assert_eq!(
        finish.settle(&photos, printer, &lid),
        Some(("lid".to_string(), photo()))
    );
    assert_eq!(finish.settle(&photos, printer, &lid), None);
    for ended in ["cancelled", "error"] {
        let mut finish = taken(&lid);
        assert_eq!(finish.settle(&photos, printer, &status(ended, "lid")), None);
        assert_eq!(finish.settle(&photos, printer, &lid), None);
    }
    let mut finish = taken(&lid);
    assert_eq!(
        finish.settle(&photos, printer, &status("printing", "box")),
        None
    );
    assert_eq!(
        finish.settle(&photos, printer, &status("complete", "box")),
        None
    );
}

#[test]
fn a_finished_jobs_photo_waits_again_when_its_poll_is_not_saved() {
    let photos = Pictures::default();
    let printer = Uuid::nil();
    let lid = status("complete", "lid");
    let mut finish = taken(&lid);
    let (_, image) = finish.settle(&photos, printer, &lid).unwrap();
    finish.unsaved(Some(image));
    assert_eq!(
        finish.settle(&photos, printer, &lid),
        Some(("lid".to_string(), photo()))
    );
}

#[test]
fn a_finished_job_whose_name_is_not_known_yet_keeps_its_photo_waiting() {
    let photos = Pictures::default();
    let printer = Uuid::nil();
    let lid = status("complete", "lid");
    let mut finish = taken(&lid);
    let mut nameless = lid.clone();
    nameless.job_name = None;
    assert_eq!(finish.settle(&photos, printer, &nameless), None);
    assert_eq!(
        finish.settle(&photos, printer, &lid),
        Some(("lid".to_string(), photo()))
    );
}

#[test]
fn a_reprint_with_its_own_id_never_gets_the_last_ones_photo() {
    let photos = Pictures::default();
    let printer = Uuid::nil();
    let first = with_id(status("complete", "lid"), "420");
    let mut finish = taken(&first);
    let (name, candidate) = finish.settle(&photos, printer, &first).unwrap();
    photos.keep(printer, name, candidate.image);
    // The reprint printed and finished while the printer could not be reached.
    let reprint = with_id(status("complete", "lid"), "421");
    assert_eq!(finish.settle(&photos, printer, &reprint), None);
    assert_eq!(photos.shown(printer, Some("lid")), None);

    // A photo of 420 waiting across an outage is not 421's.
    let mut finish = taken(&with_id(status("printing", "lid"), "420"));
    let printing = with_id(status("printing", "lid"), "421");
    assert_eq!(finish.settle(&photos, printer, &printing), None);
    assert_eq!(finish.settle(&photos, printer, &reprint), None);
}

#[test]
fn a_finish_photo_stays_until_another_job_or_none() {
    let photos = Pictures::default();
    let printer = Uuid::nil();
    let mut finish = Finish::new(EVERY);
    photos.keep(printer, "lid".to_string(), photo().image);
    let mut gone = status("complete", "lid");
    gone.state = "unavailable".to_string();
    finish.settle(&photos, printer, &gone);
    finish.settle(&photos, printer, &status("complete", "lid"));
    assert!(photos.shown(printer, Some("lid")).is_some());
    finish.settle(&photos, printer, &status("printing", "box"));
    assert_eq!(photos.shown(printer, Some("lid")), None);
    photos.keep(printer, "lid".to_string(), photo().image);
    let mut idle = status("standby", "");
    idle.job_name = None;
    finish.settle(&photos, printer, &idle);
    assert_eq!(photos.shown(printer, Some("lid")), None);
}
