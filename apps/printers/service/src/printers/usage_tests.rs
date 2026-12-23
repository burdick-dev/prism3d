//! Run real job reconciliation and read its committed facts through v1. No
//! Filament tables, listener or printer commands participate in replay.

#[path = "usage_replay_tests.rs"]
mod replay;

use prism3d_contracts::machines::JobId;
use prism3d_contracts::machines::materials_v1::JobState;
use prism3d_contracts::machines::usage_v1::{
    ChangePage, Cursor, FilamentUsageGrant, UsageOutcome, UsageReader, UsageRevision,
    bind_filament_usage,
};
use serde_json::json;

use super::*;
use crate::printers::{job_records, jobs::Jobs, status::Feed};

const TAG_A: &str = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
const TAG_B: &str = "0718293A4B5C6D7E8F90A1B2C3D4E5F6";

fn status(state: &str, percent: i32, tag: &str) -> PrinterStatus {
    crate::printers::bambu::parse_report(&json!({"print": {
        "gcode_state": state, "subtask_name": "Bracket", "subtask_id": "142",
        "mc_percent": if state == "FINISH" { 100 } else { 40 },
        "ams": {"ams": [{"id": "0", "sn": "19C06A510600123", "tray": [
            {"id": "0", "tray_type": "PLA", "remain": percent, "tray_uuid": tag},
            {"id": "1", "tray_type": "PETG", "remain": 50, "tray_uuid": TAG_B}
        ]}]}
    }}))
}

fn planned(status: &mut PrinterStatus, grams: f64) {
    status.readings.as_mut().unwrap().feeds = vec![Feed {
        holder: "ams:0".into(),
        position: 1,
        grams,
    }];
}

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(seconds, 0).unwrap()
}

struct Workshop {
    db: test_support::Postgres,
    printer: Uuid,
    reader: UsageFeed,
    grant: FilamentUsageGrant,
}

impl Workshop {
    async fn new() -> Self {
        let db = test_support::postgres().await;
        crate::migrate(&db.pool).await.expect("migrate");
        let (grant, access) = bind_filament_usage();
        let reader = UsageFeed::new(db.pool.clone(), access);
        let printer = Uuid::new_v4();
        sqlx::query(
            "insert into printers (id, name, model, address) values ($1, 'Workshop H2D', 'H2D', 'fixture')",
        )
        .bind(printer)
        .execute(&db.pool)
        .await
        .expect("printer");
        Self {
            db,
            printer,
            reader,
            grant,
        }
    }

    async fn observe(&self, jobs: &mut Jobs, update: &PrinterStatus, time: i64) {
        jobs.observe_with_occupancy(&self.db.pool, update, &stamps(update, time))
            .await
            .expect("observe");
    }

    async fn page(&self, after: Option<Cursor>) -> ChangePage {
        self.reader
            .read_changes(&self.grant, after)
            .await
            .expect("read")
    }

    async fn ended(&self) -> Vec<bool> {
        sqlx::query_scalar("select ended_at is not null from jobs order by started_at")
            .fetch_all(&self.db.pool)
            .await
            .expect("jobs")
    }
}

fn stamps(update: &PrinterStatus, time: i64) -> OccupancyStamps {
    update
        .readings
        .as_ref()
        .and_then(|readings| readings.positions.as_deref())
        .unwrap_or_default()
        .iter()
        .map(|p| {
            (
                (p.holder.clone(), p.unit_serial.clone(), p.position),
                at(time),
            )
        })
        .collect()
}

fn only(page: &ChangePage) -> &UsageRevision {
    let [change] = page.changes() else {
        panic!("expected one usage revision: {page:?}")
    };
    &change.usage
}

#[tokio::test]
async fn an_invalid_progress_sample_does_not_erase_valid_usage_evidence() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    let start = w.page(None).await.next();
    w.observe(&mut jobs, &status("RUNNING", 80, TAG_A), 100)
        .await;
    let mut later = status("RUNNING", 76, TAG_A);
    later.job_progress = Some(2.0);
    w.observe(&mut jobs, &later, 110).await;
    let running = w.page(Some(start)).await;
    let usage = only(&running);
    let measured = usage.percentages.unwrap();
    assert_eq!(
        (f64::from(measured.at_start), f64::from(measured.latest)),
        (80.0, 76.0)
    );
    let summary = job_records::material_job_summary(&w.db.pool, usage.job_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(summary.reported_progress.map(f64::from), Some(0.4));
}

#[tokio::test]
async fn a_tagged_drop_and_terminal_correction_replay_after_restart() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    let start = w.page(None).await.next();
    w.observe(&mut jobs, &status("RUNNING", 80, TAG_A), 100)
        .await;
    assert!(
        w.page(Some(start)).await.changes().is_empty(),
        "only a baseline"
    );
    w.observe(&mut jobs, &status("RUNNING", 76, TAG_A), 110)
        .await;
    let running = w.page(Some(start)).await;
    let first = only(&running);
    assert_eq!(first.revision.get(), 1);
    assert_eq!(first.outcome, UsageOutcome::InProgress);
    assert_eq!(first.machine_id, w.printer.into());
    assert_eq!(first.occupancy_observed_at, Some(at(100)));
    assert_eq!(first.position.holder.as_ref(), "ams:0");
    assert_eq!(first.position.slot.get(), 1);
    assert_eq!(
        first.position.unit_serial.as_ref().unwrap().as_ref(),
        "19C06A510600123"
    );
    assert_eq!(first.tag.as_ref().unwrap().value, TAG_A);

    let mut restarted = Jobs::new(w.printer);
    w.observe(&mut restarted, &status("FAILED", 74, TAG_A), 120)
        .await;
    let failed = w.page(Some(running.next())).await;
    let latest = only(&failed);
    let measured = latest.percentages.unwrap();
    assert_eq!(
        (f64::from(measured.at_start), f64::from(measured.latest)),
        (80.0, 74.0)
    );
    assert_eq!(latest.outcome, UsageOutcome::EndedWithoutSuccess);
    assert_eq!(latest.fact_id, first.fact_id);
    assert_eq!(latest.revision.get(), 2);
    let summary = job_records::material_job_summary(&w.db.pool, latest.job_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(summary.state, JobState::Failed);
    assert_eq!(summary.reported_progress.map(f64::from), Some(0.4));
    w.observe(&mut restarted, &status("FAILED", 74, TAG_A), 130)
        .await;
    assert!(w.page(Some(failed.next())).await.changes().is_empty());
    assert_eq!(
        w.page(Some(running.next())).await,
        failed,
        "redo a read, not the print"
    );
}

#[tokio::test]
async fn replacement_withdraws_the_plan_without_retargeting_the_original_fact() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    let mut start = status("RUNNING", -1, TAG_A);
    planned(&mut start, 40.0);
    w.observe(&mut jobs, &start, 100).await;
    let running = w.page(None).await;
    let original = only(&running);
    assert_eq!(original.tag.as_ref().unwrap().value, TAG_A);
    assert_eq!(original.planned_grams.map(f64::from), Some(40.0));

    let replacement = "11112222333344445555666677778888";
    let mut next = status("RUNNING", 30, replacement);
    planned(&mut next, 40.0);
    w.observe(&mut jobs, &next, 110).await;
    let broken = w.page(Some(running.next())).await;
    let [withdrawn, unresolved] = broken.changes() else {
        panic!("expected split: {broken:?}")
    };
    assert_eq!(withdrawn.usage.fact_id, original.fact_id);
    assert_eq!(withdrawn.usage.planned_grams, None);
    assert_eq!(withdrawn.usage.tag, original.tag);
    assert_ne!(unresolved.usage.fact_id, original.fact_id);
    assert_eq!(unresolved.usage.occupancy_observed_at, None);
    assert_eq!(unresolved.usage.tag, None);
    assert_eq!(unresolved.usage.planned_grams.map(f64::from), Some(40.0));

    let mut finished = status("FINISH", 20, replacement);
    planned(&mut finished, 60.0);
    w.observe(&mut jobs, &finished, 120).await;
    let terminal = w.page(Some(broken.next())).await;
    let revised = terminal
        .changes()
        .iter()
        .find(|c| c.usage.fact_id == unresolved.usage.fact_id)
        .expect("plan revision");
    assert_eq!(revised.usage.outcome, UsageOutcome::Finished);
    assert_eq!(revised.usage.planned_grams.map(f64::from), Some(60.0));
    assert_eq!(revised.usage.revision.get(), 2);
    assert_eq!(revised.usage.occupancy_observed_at, None);
    assert!(
        terminal
            .changes()
            .iter()
            .all(|c| c.usage.percentages.is_none())
    );
}

#[tokio::test]
async fn a_late_plan_does_not_use_current_occupancy_or_another_jobs_report() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    let mut start = status("RUNNING", 80, TAG_A);
    start.readings.as_mut().unwrap().positions = None;
    w.observe(&mut jobs, &start, 100).await;
    w.observe(&mut jobs, &status("FINISH", 80, TAG_A), 110)
        .await;
    assert!(w.page(None).await.changes().is_empty());

    let mut restarted = Jobs::new(w.printer);
    let mut finished = status("FINISH", 80, TAG_A);
    planned(&mut finished, 41.5);
    finished.job_id = Some("143".into());
    w.observe(&mut restarted, &finished, 120).await;
    assert!(w.page(None).await.changes().is_empty());

    finished.job_id = Some("142".into());
    w.observe(&mut restarted, &finished, 130).await;
    let page = w.page(None).await;
    let late = only(&page);
    assert_eq!(late.planned_grams.map(f64::from), Some(41.5));
    assert_eq!(late.occupancy_observed_at, None);
    assert_eq!(late.tag, None);
    assert_eq!(late.percentages, None);
    assert_eq!(late.outcome, UsageOutcome::Finished);
}

#[tokio::test]
async fn a_failed_terminal_commit_is_retryable_without_a_later_report_of_the_ended_job() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    w.observe(&mut jobs, &status("RUNNING", 80, TAG_A), 100)
        .await;
    w.observe(&mut jobs, &status("RUNNING", 76, TAG_A), 110)
        .await;
    let running = w.page(None).await;
    sqlx::raw_sql(
        "create function refuse_usage() returns trigger language plpgsql as
         $$ begin raise exception 'usage refused'; end $$;
         create trigger refuse_usage before insert on machines_usage_changes
         for each row execute function refuse_usage();",
    )
    .execute(&w.db.pool)
    .await
    .unwrap();

    let finished = status("FINISH", 70, TAG_A);
    assert!(
        jobs.observe_with_occupancy(&w.db.pool, &finished, &stamps(&finished, 120))
            .await
            .is_err()
    );
    assert_eq!(w.ended().await, [false]);
    assert!(w.page(Some(running.next())).await.changes().is_empty());
    let count: i64 = sqlx::query_scalar("select count(*) from job_events where kind = 'finished'")
        .fetch_one(&w.db.pool)
        .await
        .unwrap();
    assert_eq!(
        count, 0,
        "job outcome, latest evidence and feed rolled back together"
    );

    sqlx::query("drop trigger refuse_usage on machines_usage_changes")
        .execute(&w.db.pool)
        .await
        .unwrap();
    let mut another = status("RUNNING", 60, TAG_A);
    another.job_id = Some("144".into());
    w.observe(&mut jobs, &another, 130).await;
    assert_eq!(w.ended().await, [true, false]);
    let terminal = w.page(Some(running.next())).await;
    let usage = only(&terminal);
    assert_eq!(terminal.next().position, running.next().position + 1);
    assert_eq!(usage.outcome, UsageOutcome::Finished);
    assert_eq!(usage.fact_id, only(&running).fact_id);
    assert_eq!(usage.percentages.map(|p| f64::from(p.latest)), Some(70.0));
}

#[tokio::test]
async fn a_late_plan_correction_keeps_the_occupant_from_the_finished_job() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    w.observe(&mut jobs, &status("RUNNING", -1, TAG_A), 100)
        .await;
    let mut finished = status("FINISH", -1, TAG_A);
    planned(&mut finished, 40.0);
    w.observe(&mut jobs, &finished, 110).await;
    let original = w.page(None).await;

    let mut restarted = Jobs::new(w.printer);
    let mut late = status("FINISH", -1, "11112222333344445555666677778888");
    planned(&mut late, 60.0);
    w.observe(&mut restarted, &late, 120).await;
    let revised = w.page(Some(original.next())).await;
    let fact = only(&revised);
    assert_eq!(fact.fact_id, only(&original).fact_id);
    assert_eq!(fact.revision.get(), 2);
    assert_eq!(fact.occupancy_observed_at, Some(at(100)));
    assert_eq!(fact.tag.as_ref().unwrap().value, TAG_A);
    assert_eq!(fact.planned_grams.map(f64::from), Some(60.0));
    assert_eq!(fact.outcome, UsageOutcome::Finished);
}

#[tokio::test]
async fn a_rebound_machine_cannot_settle_the_previous_bindings_job() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    w.observe(&mut jobs, &status("RUNNING", 80, TAG_A), 100)
        .await;
    w.observe(&mut jobs, &status("RUNNING", 76, TAG_A), 110)
        .await;
    let running = w.page(None).await;
    sqlx::query("update printers set connection_revision = gen_random_uuid() where id = $1")
        .bind(w.printer)
        .execute(&w.db.pool)
        .await
        .unwrap();

    let mut rebound = Jobs::new(w.printer);
    w.observe(&mut rebound, &status("FINISH", 40, TAG_A), 120)
        .await;
    let ended = w.page(Some(running.next())).await;
    assert_eq!(only(&ended).fact_id, only(&running).fact_id);
    assert_eq!(only(&ended).outcome, UsageOutcome::EndedWithoutSuccess);
    assert_eq!(
        only(&ended).percentages.map(|p| f64::from(p.latest)),
        Some(76.0)
    );
}

#[tokio::test]
async fn removed_machines_keep_readable_job_details_and_publish_unknown_end() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    w.observe(&mut jobs, &status("RUNNING", 80, TAG_A), 100)
        .await;
    w.observe(&mut jobs, &status("RUNNING", 76, TAG_A), 110)
        .await;
    let running = w.page(None).await;
    let job = only(&running).job_id;
    let tx = w.db.pool.begin().await.unwrap();
    crate::printers::store::remove(tx, w.printer).await.unwrap();
    let page = w.page(Some(running.next())).await;
    assert_eq!(only(&page).outcome, UsageOutcome::EndedWithoutSuccess);
    let summary = job_records::material_job_summary(&w.db.pool, job)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        summary.machine_name_at_start.as_deref(),
        Some("Workshop H2D")
    );
    assert_eq!(summary.state, JobState::EndedWithoutOutcome);
    assert!(
        job_records::material_job_summary(&w.db.pool, JobId::from(Uuid::new_v4()))
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn an_initially_paused_job_and_its_resumed_state_are_resolved_from_saved_events() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    let mut opening = status("PAUSE", -1, TAG_A);
    planned(&mut opening, 40.0);
    w.observe(&mut jobs, &opening, 100).await;
    let job = only(&w.page(None).await).job_id;
    let (grant, access) = prism3d_contracts::machines::materials_v1::bind_filament_materials();
    let owner = crate::MaterialsPort::new(w.db.pool.clone(), access);
    use prism3d_contracts::machines::materials_v1::MaterialsReader;
    assert_eq!(
        owner.job_summary(&grant, job).await.unwrap().unwrap().state,
        JobState::Paused
    );

    sqlx::query("update job_events set occurred_at = to_timestamp(100) where job_id = $1 and kind = 'paused'")
        .bind(Uuid::from(job)).execute(&w.db.pool).await.unwrap();
    let mut restarted = Jobs::new(w.printer);
    w.observe(&mut restarted, &status("RUNNING", -1, TAG_A), 110)
        .await;
    assert_eq!(
        owner.job_summary(&grant, job).await.unwrap().unwrap().state,
        JobState::Printing
    );
}
