//! What each poll means for a printer's open job.

use super::*;

fn poll(state: Option<&str>, name: &str, id: Option<&str>) -> PrinterStatus {
    PrinterStatus {
        state: "connected".to_string(),
        errors: Vec::new(),
        job_state: state.map(str::to_string),
        job_name: Some(name.to_string()),
        job_id: id.map(str::to_string),
        job_progress: None,
        print_duration: None,
        filament_flowed: false,
        remaining_seconds: None,
        readings: None,
    }
}

fn open(name: &str, id: Option<&str>, paused: bool) -> Open {
    Open {
        id: Uuid::nil(),
        printer_job_id: id.map(str::to_string),
        awaiting_flow: false,
        name: Some(name.to_string()),
        paused,
    }
}

#[test]
fn printing_with_nothing_open_starts_a_job_and_idle_does_not() {
    assert_eq!(
        step(None, &poll(Some("printing"), "benchy.gcode", None)),
        Step::Start
    );
    assert_eq!(
        step(None, &poll(Some("paused"), "benchy.gcode", None)),
        Step::Start
    );
    assert_eq!(
        step(None, &poll(Some("standby"), "benchy.gcode", None)),
        Step::Nothing
    );
    assert_eq!(step(None, &poll(None, "benchy.gcode", None)), Step::Nothing);
}

#[test]
fn pausing_and_resuming_the_same_job_are_events() {
    let printing = open("benchy.gcode", None, false);
    let paused = open("benchy.gcode", None, true);
    assert_eq!(
        step(Some(&printing), &poll(Some("paused"), "benchy.gcode", None)),
        Step::Pause
    );
    assert_eq!(
        step(Some(&paused), &poll(Some("printing"), "benchy.gcode", None)),
        Step::Resume
    );
    assert_eq!(
        step(
            Some(&printing),
            &poll(Some("printing"), "benchy.gcode", None)
        ),
        Step::Nothing
    );
    assert_eq!(
        step(Some(&paused), &poll(Some("paused"), "benchy.gcode", None)),
        Step::Nothing
    );
}

#[test]
fn each_end_is_recorded_as_how_the_printer_said_it_ended() {
    let job = open("benchy.gcode", None, false);
    for (state, end) in [
        ("complete", End::Finished),
        ("cancelled", End::Stopped),
        ("error", End::Failed),
    ] {
        assert_eq!(
            step(Some(&job), &poll(Some(state), "benchy.gcode", None)),
            Step::End(end)
        );
    }
    assert_eq!(
        step(None, &poll(Some("complete"), "benchy.gcode", None)),
        Step::Nothing
    );
}

#[test]
fn an_unreachable_printer_neither_ends_nor_starts_a_job() {
    let job = open("benchy.gcode", None, false);
    let mut gone = poll(None, "benchy.gcode", None);
    gone.state = "unavailable".to_string();
    gone.job_name = None;
    assert_eq!(step(Some(&job), &gone), Step::Nothing);
    assert_eq!(step(None, &gone), Step::Nothing);
}

#[test]
fn the_printers_own_id_tells_a_reprint_of_the_same_file_apart() {
    let first = open("benchy.gcode", Some("41"), false);
    assert_eq!(
        step(
            Some(&first),
            &poll(Some("printing"), "benchy.gcode", Some("42"))
        ),
        Step::Replace
    );
    assert_eq!(
        step(
            Some(&first),
            &poll(Some("printing"), "benchy.gcode", Some("41"))
        ),
        Step::Nothing
    );
    // The end of a job that is not the open one says nothing about how the open one ended.
    assert_eq!(
        step(
            Some(&first),
            &poll(Some("complete"), "benchy.gcode", Some("42"))
        ),
        Step::Close
    );
}

#[test]
fn without_an_id_the_name_tells_jobs_apart() {
    let job = open("benchy.gcode", None, false);
    assert_eq!(
        step(Some(&job), &poll(Some("printing"), "lid.gcode", None)),
        Step::Replace
    );
    // An id the printer gives only after the start still matches by name.
    assert_eq!(
        step(
            Some(&job),
            &poll(Some("printing"), "benchy.gcode", Some("7"))
        ),
        Step::Nothing
    );
}

#[test]
fn a_job_the_printer_went_idle_after_closes_without_an_ending() {
    let job = open("benchy.gcode", None, false);
    assert_eq!(
        step(Some(&job), &poll(Some("standby"), "", None)),
        Step::Close
    );
}

#[test]
fn an_end_that_names_no_job_is_the_open_jobs_end() {
    let job = open("benchy.gcode", Some("420"), false);
    let mut stopped = poll(Some("cancelled"), "", None);
    stopped.job_name = None;
    assert_eq!(step(Some(&job), &stopped), Step::End(End::Stopped));
}
