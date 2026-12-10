//! The history store: what it keeps, for how long, and what a graph gets back.

use super::*;
use crate::printers::status::Details;
use crate::printers::status::Fan;
use crate::printers::status::Toolhead;

const START: i64 = 1_000_000;

fn status(job: Option<&str>, printed: Option<f64>, nozzle: f64) -> PrinterStatus {
    PrinterStatus {
        state: "ready".to_string(),
        errors: Vec::new(),
        job_state: job.map(str::to_string),
        job_name: job.map(|_| "benchy.gcode".to_string()),
        job_id: None,
        job_progress: None,
        print_duration: printed,
        remaining_seconds: None,
        readings: Some(Readings {
            bed: Some(60.0),
            toolheads: vec![Toolhead {
                label: "Left".to_string(),
                temperature: Some(nozzle),
                target: Some(220.0),
                active: true,
                nozzle: None,
            }],
            details: Details {
                fans: vec![Fan {
                    label: "Part".to_string(),
                    percent: 80.0,
                    id: None,
                }],
                ..Details::default()
            },
            ..Readings::default()
        }),
    }
}

#[test]
fn a_reading_is_kept_every_minute_while_idle_and_every_ten_seconds_while_printing() {
    let history = History::new(START);
    let id = Uuid::new_v4();
    for second in (0..120).step_by(2) {
        history.note(id, &status(None, None, 25.0), START + second);
    }
    let idle = history.series(id, "Left", Range::Day, START + 120);
    assert_eq!(
        idle.points.iter().map(|p| p.at - START).collect::<Vec<_>>(),
        [0, 60]
    );

    for second in (120..160).step_by(2) {
        history.note(
            id,
            &status(Some("printing"), Some(0.0), 200.0),
            START + second,
        );
    }
    let printing = history.series(id, "Left", Range::Day, START + 160);
    assert_eq!(
        printing
            .points
            .iter()
            .map(|p| p.at - START)
            .collect::<Vec<_>>(),
        [0, 60, 120, 130, 140, 150]
    );
    assert_eq!(printing.points[3].value, Some(200.0));
    assert_eq!(printing.points[3].target, Some(220.0));
}

#[test]
fn this_print_starts_when_the_job_did_and_ends_with_it() {
    let history = History::new(START);
    let id = Uuid::new_v4();
    history.note(id, &status(None, None, 25.0), START);
    history.note(
        id,
        &status(Some("printing"), Some(300.0), 220.0),
        START + 600,
    );
    history.note(id, &status(Some("paused"), Some(320.0), 220.0), START + 620);

    let print = history.series(id, "Left", Range::Print, START + 620);
    assert_eq!(print.job_started, Some(START + 300));
    assert_eq!(print.from, START + 300);
    assert_eq!(print.points.len(), 2, "the idle reading is before the job");

    history.note(
        id,
        &status(Some("complete"), Some(330.0), 30.0),
        START + 700,
    );
    let after = history.series(id, "Left", Range::Print, START + 700);
    assert_eq!(after.job_started, None);
    assert_eq!(
        after.from,
        START + 700 - KEPT,
        "with no job, the last day is shown"
    );
}

#[test]
fn readings_older_than_a_day_are_dropped() {
    let history = History::new(START);
    let id = Uuid::new_v4();
    history.note(id, &status(None, None, 25.0), START);
    history.note(id, &status(None, None, 26.0), START + KEPT + 60);
    let view = history.series(id, "Left", Range::Day, START + KEPT + 60);
    assert_eq!(view.points.len(), 1);
    assert_eq!(view.started, START);
}

#[test]
fn a_printer_that_stopped_answering_leaves_a_gap() {
    let history = History::new(START);
    let id = Uuid::new_v4();
    history.note(id, &status(None, None, 25.0), START);
    let mut gone = status(None, None, 0.0);
    gone.state = "unavailable".to_string();
    history.note(id, &gone, START + 60);
    history.note(id, &status(None, None, 27.0), START + 120);
    let values: Vec<_> = history
        .series(id, "Left", Range::Day, START + 120)
        .points
        .iter()
        .map(|p| p.value)
        .collect();
    assert_eq!(values, [Some(25.0), None, Some(27.0)]);
}

#[test]
fn readings_far_apart_are_not_joined() {
    let history = History::new(START);
    let id = Uuid::new_v4();
    history.note(id, &status(None, None, 25.0), START);
    history.note(id, &status(None, None, 27.0), START + 3600);
    let values: Vec<_> = history
        .series(id, "Left", Range::Day, START + 3600)
        .points
        .iter()
        .map(|p| p.value)
        .collect();
    assert_eq!(values, [Some(25.0), None, Some(27.0)]);
}

#[test]
fn stats_cover_every_reading_and_a_long_range_is_averaged_down() {
    let history = History::new(START);
    let id = Uuid::new_v4();
    for step in 0..1000 {
        let nozzle = if step == 500 { 300.0 } else { 200.0 };
        history.note(
            id,
            &status(Some("printing"), Some(0.0), nozzle),
            START + step * 10,
        );
    }
    let view = history.series(id, "Left", Range::Print, START + 9990);
    assert!(view.points.len() <= MOST_POINTS);
    assert!(
        view.points.iter().all(|p| p.value.is_some()),
        "averaging is not a gap"
    );
    let stats = view.stats.expect("stats");
    assert_eq!((stats.now, stats.min, stats.max), (200.0, 200.0, 300.0));
    assert!((stats.avg - 200.1).abs() < 1e-9);
}

#[test]
fn bed_chamber_and_fans_are_series_too_and_an_unknown_one_is_empty() {
    let history = History::new(START);
    let id = Uuid::new_v4();
    history.note(id, &status(None, None, 25.0), START);
    let bed = history.series(id, "bed", Range::Day, START);
    assert_eq!(bed.points[0].value, Some(60.0));
    assert_eq!(bed.points[0].target, None);
    let fan = history.series(id, "fan:Part", Range::Day, START);
    assert_eq!(fan.stats.map(|s| s.now), Some(80.0));
    assert_eq!(history.series(id, "chamber", Range::Day, START).stats, None);
    assert!(
        history
            .series(Uuid::new_v4(), "bed", Range::Day, START)
            .points
            .is_empty()
    );

    history.forget(id);
    assert!(
        history
            .series(id, "bed", Range::Day, START)
            .points
            .is_empty()
    );
}

fn unavailable() -> PrinterStatus {
    PrinterStatus {
        state: "unavailable".to_string(),
        errors: Vec::new(),
        job_state: None,
        job_name: None,
        job_id: None,
        job_progress: None,
        print_duration: None,
        remaining_seconds: None,
        readings: Some(Readings::default()),
    }
}

fn values(view: &View) -> Vec<Option<f64>> {
    view.points.iter().map(|p| p.value).collect()
}

#[test]
fn a_job_ends_even_on_a_poll_that_did_not_read_the_heaters() {
    let history = History::new(START);
    let id = Uuid::new_v4();
    history.note(id, &status(Some("printing"), Some(0.0), 220.0), START);
    let mut done = status(Some("complete"), Some(100.0), 220.0);
    done.readings = None;
    history.note(id, &done, START + 100);
    assert_eq!(
        history
            .series(id, "Left", Range::Print, START + 100)
            .job_started,
        None
    );
}

#[test]
fn a_print_is_still_current_while_the_printer_does_not_answer() {
    let history = History::new(START);
    let id = Uuid::new_v4();
    history.note(id, &status(Some("printing"), Some(0.0), 220.0), START);
    history.note(id, &unavailable(), START + 2);
    let view = history.series(id, "Left", Range::Print, START + 2);
    assert_eq!(view.job_started, Some(START));
    assert_eq!(
        values(&view),
        [Some(220.0), None],
        "the outage is kept at once, not at the next 10 seconds"
    );

    history.note(id, &status(Some("printing"), Some(4.0), 221.0), START + 4);
    let view = history.series(id, "Left", Range::Print, START + 4);
    assert_eq!(view.job_started, Some(START));
    assert_eq!(values(&view), [Some(220.0), None, Some(221.0)]);
}

#[test]
fn readings_a_few_minutes_apart_are_not_joined_on_the_day_graph() {
    let history = History::new(START);
    let id = Uuid::new_v4();
    history.note(id, &status(None, None, 25.0), START);
    history.note(id, &status(None, None, 27.0), START + 200);
    let view = history.series(id, "Left", Range::Day, START + 200);
    assert_eq!(values(&view), [Some(25.0), None, Some(27.0)]);
}

#[test]
fn averaging_a_long_range_keeps_its_gaps() {
    let history = History::new(START);
    let id = Uuid::new_v4();
    for step in 0..1000 {
        let at = START + step * 10;
        if step == 500 {
            history.note(id, &unavailable(), at);
        } else {
            history.note(id, &status(Some("printing"), Some(0.0), 200.0), at);
        }
    }
    let view = history.series(id, "Left", Range::Print, START + 9990);
    assert_eq!(view.points.iter().filter(|p| p.value.is_none()).count(), 1);
    assert!(view.points.len() <= MOST_POINTS + 1);
}

#[test]
fn this_print_shows_at_most_the_last_day() {
    let history = History::new(START);
    let id = Uuid::new_v4();
    let printed = (KEPT * 2) as f64;
    history.note(id, &status(Some("printing"), Some(printed), 220.0), START);
    let view = history.series(id, "Left", Range::Print, START);
    assert_eq!(view.job_started, Some(START - KEPT * 2));
    assert_eq!(view.from, START - KEPT);
}
