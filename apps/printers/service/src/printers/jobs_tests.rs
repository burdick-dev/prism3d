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
        retired_binding: None,
        awaiting_flow: false,
        capture_layers: false,
        preparation: None,
        name: Some(name.to_string()),
        paused,
    }
}

#[tokio::test]
async fn a_late_preparation_step_can_trigger_once_but_never_after_a_layer_or_restart() {
    let db = test_support::postgres().await;
    crate::migrate(&db.pool).await.unwrap();
    let printer: Uuid = sqlx::query_scalar(
        "insert into printers(id,name,protocol,plate_check_area,pre_print_enabled)
         values(gen_random_uuid(),'Atlas','bambu','[[0,0],[1,0],[1,1],[0,1]]',true) returning id",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let mut jobs = Jobs::new(printer);
    let report = |id, layer, step| {
        crate::printers::bambu::parse_report(&serde_json::json!({
            "print":{"gcode_state":"RUNNING","subtask_name":"same","subtask_id":id,"layer_num":layer,"stg_cur":step}
        }))
    };
    for (id, layer, step, trigger) in [
        (1, 0, 0, false),
        (1, 0, 2, true),
        (1, 0, 3, false),
        (2, 1, 2, false),
        (2, 0, 2, false),
        (3, 0, 0, false),
    ] {
        jobs.observe(&db.pool, &report(id, layer, step))
            .await
            .unwrap();
        assert_eq!(jobs.take_preparation().is_some(), trigger);
    }
    let mut resumed = Jobs::new(printer);
    resumed.observe(&db.pool, &report(3, 0, 2)).await.unwrap();
    assert!(resumed.take_preparation().is_none());
}

#[tokio::test]
async fn late_reports_cannot_contribute_layers_to_a_reprint_without_an_id() {
    let db = test_support::postgres().await;
    crate::migrate(&db.pool).await.unwrap();
    let printer:Uuid=sqlx::query_scalar(
        "insert into printers(id,name,timelapse_mode) values(gen_random_uuid(),'Atlas','layers') returning id"
    ).fetch_one(&db.pool).await.unwrap();
    let mut jobs = Jobs::new(printer);
    let old = poll(Some("printing"), "same.3mf", Some("old"));
    let ended = poll(Some("complete"), "same.3mf", Some("old"));
    let new = poll(Some("printing"), "same.3mf", None);
    let first = jobs.observe(&db.pool, &old).await.unwrap().unwrap();
    jobs.observe(&db.pool, &ended).await.unwrap();
    let second = jobs.observe(&db.pool, &new).await.unwrap().unwrap();
    assert_ne!(first, second);
    assert_eq!(jobs.observe(&db.pool, &old).await.unwrap(), None);
    assert_eq!(jobs.observe(&db.pool, &new).await.unwrap(), Some(second));
}

#[tokio::test]
async fn only_an_uninterrupted_matching_native_end_can_confirm_a_bambu_import() {
    let db = test_support::postgres().await;
    crate::migrate(&db.pool).await.unwrap();
    let printer:Uuid=sqlx::query_scalar(
        "insert into printers(id,name,protocol,timelapse_mode) values(gen_random_uuid(),'Atlas','bambu','bambu') returning id"
    ).fetch_one(&db.pool).await.unwrap();
    let mut jobs = Jobs::new(printer);
    for (id, gap) in [("first", true), ("second", false)] {
        let start = poll(Some("printing"), "same.3mf", Some(id));
        jobs.observe(&db.pool, &start).await.unwrap();
        if gap {
            jobs.observe(&db.pool, &PrinterStatus::unavailable())
                .await
                .unwrap();
        }
        jobs.observe(&db.pool, &poll(Some("complete"), "same.3mf", Some(id)))
            .await
            .unwrap();
        let confirmed:bool=sqlx::query_scalar("select confirmed_end from timelapses t join jobs j on j.id=t.job_id where j.printer_job_id=$1")
            .bind(id).fetch_one(&db.pool).await.unwrap();
        assert_eq!(confirmed, !gap);
    }
}

#[tokio::test]
async fn recording_waits_for_flow_of_the_current_print_and_does_not_retimestamp_it() {
    let db = test_support::postgres().await;
    crate::migrate(&db.pool).await.unwrap();
    sqlx::query("update print_recording_policy set threshold = 'first_flow'")
        .execute(&db.pool)
        .await
        .unwrap();
    let printer: Uuid = sqlx::query_scalar(
        "insert into printers (id,name) values (gen_random_uuid(),'Fixture') returning id",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let mut jobs = Jobs::new(printer);
    let mut report = poll(Some("printing"), "fixture.gcode", Some("42"));
    jobs.observe(&db.pool, &report).await.unwrap();
    let recorded = "select recorded_at from jobs where printer_id = $1 and printer_job_id = '42'";
    let before: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar(recorded)
        .bind(printer)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(before, None);

    report.filament_flowed = true;
    jobs.observe(&db.pool, &report).await.unwrap();
    let recorded_at: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(recorded)
        .bind(printer)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    let at_or_after_start: bool = sqlx::query_scalar(
        "select recorded_at >= started_at from jobs where printer_id = $1 and printer_job_id = '42'",
    ).bind(printer).fetch_one(&db.pool).await.unwrap();
    assert!(at_or_after_start);
    jobs.observe(&db.pool, &report).await.unwrap();
    let after: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(recorded)
        .bind(printer)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(after, recorded_at);
}

#[tokio::test]
async fn replaying_an_error_after_a_session_restart_keeps_one_job_error() {
    use crate::printers::{errors, job_records};

    let db = test_support::postgres().await;
    crate::migrate(&db.pool).await.unwrap();
    let printer: Uuid = sqlx::query_scalar(
        "insert into printers (id,name) values (gen_random_uuid(),'Fixture') returning id",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let mut report = poll(Some("printing"), "fixture.gcode", Some("42"));
    let mut door = errors::Raised::new(errors::DOOR_OPEN);
    door.code = Some("fixture-code".into());
    report.errors.push(door);
    Jobs::new(printer).observe(&db.pool, &report).await.unwrap();
    Jobs::new(printer).observe(&db.pool, &report).await.unwrap();
    let job = job_records::open_job(&db.pool, printer)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        job_records::noted(&db.pool, job.id).await.unwrap(),
        vec![(
            "enclosure.door_open".to_owned(),
            Some("fixture-code".to_owned()),
            None
        )],
    );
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
