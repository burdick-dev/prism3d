//! What a job's reports write to `job_usage`, against a disposable Postgres, through the session's
//! jobs as a poll records them.

use serde_json::Value;
use serde_json::json;

use super::*;
use crate::printers::jobs::Jobs;
use crate::printers::status::Feed;

const TAG_A: &str = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
const TAG_B: &str = "0718293A4B5C6D7E8F90A1B2C3D4E5F6";

/// A Bambu report of a job in `state`, with a tagged spool at `remain` percent in AMS 0 position
/// 1, a tagged spool at 50% in position 2 the job does not use, and an untagged one in position 3.
fn report(state: &str, percent: f64, remain: i32, tag: &str) -> Value {
    json!({"print": {
        "gcode_state": state, "subtask_name": "Bracket", "mc_percent": percent,
        "ams": {"ams": [{"id": "0", "sn": "19C06A510600123", "tray": [
            {"id": "0", "tray_type": "PLA", "remain": remain, "tray_uuid": tag},
            {"id": "1", "tray_type": "PETG", "remain": 50, "tray_uuid": TAG_B},
            {"id": "2", "tray_type": "PLA", "remain": -1, "tray_uuid": "00000000000000000000000000000000"}
        ]}]}
    }})
}

fn poll(report: &Value, feeds: &[(&str, i32, f64)]) -> PrinterStatus {
    let mut status = crate::printers::bambu::parse_report(report);
    if let Some(readings) = status.readings.as_mut() {
        readings.feeds = feeds
            .iter()
            .map(|(holder, position, grams)| Feed {
                holder: (*holder).to_string(),
                position: *position,
                grams: *grams,
            })
            .collect();
    }
    status
}

#[derive(Debug, PartialEq, sqlx::FromRow)]
struct Used {
    position: i32,
    unit_serial: Option<String>,
    tag: Option<String>,
    percent_at_start: Option<f64>,
    percent_now: Option<f64>,
    fed: bool,
    slicer_grams: Option<f64>,
    progress: Option<f64>,
}

fn used(position: i32, percents: Option<(f64, f64)>, fed: bool) -> Used {
    Used {
        position,
        unit_serial: Some("19C06A510600123".to_string()),
        tag: match position {
            1 if percents.is_some() => Some(TAG_A.to_string()),
            2 => Some(TAG_B.to_string()),
            _ => None,
        },
        percent_at_start: percents.map(|p| p.0),
        percent_now: percents.map(|p| p.1),
        fed,
        slicer_grams: None,
        progress: None,
    }
}

async fn usage(pool: &PgPool) -> Vec<Used> {
    sqlx::query_as(
        "select position, unit_serial, tag, percent_at_start, percent_now, fed, slicer_grams, \
         progress from job_usage order by position",
    )
    .fetch_all(pool)
    .await
    .expect("usage")
}

async fn database() -> (test_support::Postgres, Uuid) {
    let postgres = test_support::postgres().await;
    crate::migrate(&postgres.pool).await.expect("migrate");
    let printer = Uuid::new_v4();
    sqlx::query("insert into printers (id, name, model) values ($1, 'H2D Workshop', 'H2D')")
        .bind(printer)
        .execute(&postgres.pool)
        .await
        .expect("printer");
    (postgres, printer)
}

async fn observe(jobs: &mut Jobs, pool: &PgPool, report: Value) {
    jobs.observe(pool, &poll(&report, &[]))
        .await
        .expect("observe");
}

#[tokio::test]
async fn a_tagged_spool_records_its_percent_at_the_start_and_at_the_end_of_the_job() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut jobs = Jobs::new(printer);
    observe(&mut jobs, pool, report("RUNNING", 1.0, 80, TAG_A)).await;
    let start = |position, percent| Used {
        progress: Some(0.01),
        ..used(position, Some((percent, percent)), false)
    };
    assert_eq!(
        usage(pool).await,
        [start(1, 80.0), start(2, 50.0)],
        "each tagged spool's percent at the start; no use yet, and the untagged spool has none"
    );
    observe(&mut jobs, pool, report("RUNNING", 30.0, 76, TAG_A)).await;
    // A restarted session carries on with the percent the job started with.
    let mut restarted = Jobs::new(printer);
    observe(&mut restarted, pool, report("RUNNING", 35.0, 75, TAG_A)).await;
    observe(&mut restarted, pool, report("FAILED", 40.0, 74, TAG_A)).await;
    let rows = usage(pool).await;
    assert_eq!(
        (rows[0].fed, rows[0].percent_at_start, rows[0].percent_now),
        (true, Some(80.0), Some(74.0)),
        "its percent dropped: the job used it"
    );
    assert_eq!(rows[0].progress, Some(0.4), "how far the job got");
    assert!(
        !rows[1].fed,
        "a spool whose percent did not drop was not used"
    );
}

#[tokio::test]
async fn another_spool_put_in_the_position_mid_job_is_not_counted() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut jobs = Jobs::new(printer);
    observe(&mut jobs, pool, report("RUNNING", 1.0, 80, TAG_A)).await;
    let other = "11112222333344445555666677778888";
    observe(&mut jobs, pool, report("RUNNING", 10.0, 20, other)).await;
    let rows = usage(pool).await;
    assert_eq!(
        (rows[0].fed, rows[0].percent_now),
        (false, Some(80.0)),
        "the new spool's percent is not the started one's"
    );
}

#[tokio::test]
async fn the_spots_feeding_the_job_record_the_slicers_grams_even_once_it_ended() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut jobs = Jobs::new(printer);
    jobs.observe(pool, &poll(&report("RUNNING", 1.0, 80, TAG_A), &[]))
        .await
        .expect("start");
    // The 3MF was read only after the job finished; the printer still reports that job.
    let finished = poll(&report("FINISH", 100.0, 80, TAG_A), &[("ams:0", 3, 41.5)]);
    jobs.observe(pool, &finished).await.expect("finish");
    let untagged = usage(pool).await.into_iter().find(|row| row.position == 3);
    assert_eq!(
        untagged,
        Some(Used {
            slicer_grams: Some(41.5),
            progress: Some(1.0),
            ..used(3, None, true)
        })
    );
    // A later job is a new record; the printer going idle records nothing.
    jobs.observe(
        pool,
        &poll(&report("IDLE", 0.0, 80, TAG_A), &[("ams:0", 2, 9.0)]),
    )
    .await
    .expect("idle");
    let fed: Vec<i32> = usage(pool)
        .await
        .into_iter()
        .filter(|row| row.fed)
        .map(|row| row.position)
        .collect();
    assert_eq!(fed, [3]);
}

/// Makes every write to `job_usage` fail until `restore` is called, as a database refusing writes.
async fn refuse_usage(pool: &PgPool) {
    sqlx::raw_sql(
        "create function refuse_usage() returns trigger language plpgsql as \
         $$ begin raise exception 'usage refused'; end $$; \
         create trigger refuse_usage before insert or update on job_usage \
         for each row execute function refuse_usage();",
    )
    .execute(pool)
    .await
    .expect("refuse");
}

async fn restore(pool: &PgPool) {
    sqlx::raw_sql("drop trigger refuse_usage on job_usage")
        .execute(pool)
        .await
        .expect("restore");
}

async fn ended(pool: &PgPool) -> Vec<bool> {
    sqlx::query_scalar("select ended_at is not null from jobs order by started_at")
        .fetch_all(pool)
        .await
        .expect("jobs")
}

#[tokio::test]
async fn a_job_ends_only_once_its_final_usage_is_written() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut jobs = Jobs::new(printer);
    observe(&mut jobs, pool, report("RUNNING", 1.0, 80, TAG_A)).await;
    refuse_usage(pool).await;
    let finished = poll(&report("FINISH", 100.0, 70, TAG_A), &[]);
    assert!(jobs.observe(pool, &finished).await.is_err());
    assert_eq!(ended(pool).await, [false], "not ended on the older percent");
    restore(pool).await;
    observe(&mut jobs, pool, report("FINISH", 100.0, 70, TAG_A)).await;
    assert_eq!(ended(pool).await, [true]);
    assert_eq!(usage(pool).await[0].percent_now, Some(70.0));
}

#[tokio::test]
async fn usage_not_written_is_kept_with_its_job_until_it_is() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut jobs = Jobs::new(printer);
    observe(&mut jobs, pool, report("RUNNING", 1.0, 80, TAG_A)).await;
    refuse_usage(pool).await;
    observe(&mut jobs, pool, report("RUNNING", 20.0, 76, TAG_A)).await;
    // The printer goes idle while writes fail, then the next job starts once they work again.
    let idle = poll(&report("IDLE", 0.0, 76, TAG_A), &[]);
    let _ = jobs.observe(pool, &idle).await;
    restore(pool).await;
    let mut next = report("RUNNING", 1.0, 76, TAG_A);
    next["print"]["subtask_name"] = json!("Benchy");
    observe(&mut jobs, pool, next).await;
    let first: Vec<(Option<f64>, bool)> = sqlx::query_as(
        "select u.percent_now, u.fed from job_usage u join jobs j on j.id = u.job_id \
         where j.name = 'Bracket' and u.position = 1",
    )
    .fetch_all(pool)
    .await
    .expect("first job");
    assert_eq!(
        first,
        [(Some(76.0), true)],
        "the first job's drop is not lost"
    );
}

#[tokio::test]
async fn another_jobs_end_is_not_recorded_against_the_job_it_closes() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut jobs = Jobs::new(printer);
    observe(&mut jobs, pool, report("RUNNING", 1.0, 80, TAG_A)).await;
    // Back from a dropped connection, the printer reports another job finished on the same spool.
    let mut other = report("FINISH", 100.0, 60, TAG_A);
    other["print"]["subtask_name"] = json!("Benchy");
    observe(&mut jobs, pool, other.clone()).await;
    observe(&mut jobs, pool, other).await;
    let rows = usage(pool).await;
    assert_eq!(
        (rows[0].percent_now, rows[0].fed),
        (Some(80.0), false),
        "Benchy's use is not Bracket's"
    );
}

#[tokio::test]
async fn a_spot_feeding_the_job_keeps_its_rfid_tag_without_a_percent() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut jobs = Jobs::new(printer);
    let running = poll(&report("RUNNING", 1.0, -1, TAG_A), &[("ams:0", 1, 12.0)]);
    jobs.observe(pool, &running).await.expect("observe");
    let row = usage(pool).await.into_iter().find(|row| row.position == 1);
    assert_eq!(
        row,
        Some(Used {
            slicer_grams: Some(12.0),
            progress: Some(0.01),
            tag: Some(TAG_A.to_string()),
            ..used(1, None, true)
        })
    );
}

#[tokio::test]
async fn a_restarted_session_records_late_slicer_grams_for_the_job_the_printer_reports_ended() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut jobs = Jobs::new(printer);
    observe(&mut jobs, pool, report("RUNNING", 1.0, 80, TAG_A)).await;
    observe(&mut jobs, pool, report("FINISH", 100.0, 80, TAG_A)).await;
    let mut restarted = Jobs::new(printer);
    let mut other = report("FINISH", 100.0, 80, TAG_A);
    other["print"]["subtask_name"] = json!("Benchy");
    let late = |report: &Value| poll(report, &[("ams:0", 3, 41.5)]);
    restarted.observe(pool, &late(&other)).await.expect("other");
    let grams = async || {
        let rows = usage(pool).await;
        rows.into_iter()
            .find(|row| row.position == 3)
            .and_then(|row| row.slicer_grams)
    };
    assert_eq!(
        grams().await,
        None,
        "another job's report is not this job's"
    );
    let finished = report("FINISH", 100.0, 80, TAG_A);
    restarted
        .observe(pool, &late(&finished))
        .await
        .expect("same");
    assert_eq!(grams().await, Some(41.5));
}
