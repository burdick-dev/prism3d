use std::time::Duration;

use prism3d_contracts::machines::print_records_v1::bind_projects_prints;
use sqlx::PgConnection;
use test_support::Postgres;

use super::*;
use crate::printers::{jobs::Jobs, status::PrinterStatus};

async fn reader(pool: &PgPool, access: MachinesPrintAccess) -> RecordedPrints {
    let (source, generation): (Uuid, Uuid) =
        sqlx::query_as("select source,generation from machines_print_stream")
            .fetch_one(pool)
            .await
            .unwrap();
    let history = History {
        source: source.into(),
        generation: generation.into(),
    };
    RecordedPrints::new(pool.clone(), access, history)
}

async fn database() -> Postgres {
    let db = test_support::postgres().await;
    crate::migrate(&db.pool).await.unwrap();
    db
}

async fn set_threshold(pool: &PgPool, threshold: &str) {
    sqlx::query("update print_recording_policy set threshold=$1::print_threshold")
        .bind(threshold)
        .execute(pool)
        .await
        .unwrap();
}

fn report(native: &str, state: &str, flow: bool) -> PrinterStatus {
    let mut report = PrinterStatus::unavailable();
    report.state = "connected".into();
    report.job_id = Some(native.into());
    report.job_name = Some("same.gcode".into());
    report.job_state = Some(state.into());
    report.filament_flowed = flow;
    report
}

fn assert_qualification(
    change: &CommittedChange,
    target: MachineBinding,
    threshold: RecordingThreshold,
) {
    let print = change.record.print();
    assert_eq!(print.threshold, threshold);
    assert_eq!(print.target, target);
    assert_eq!(change.record.revision().get(), 1);
    assert!(change.record.association().is_none());
}

#[tokio::test]
async fn replay_follows_actual_qualification_and_preserves_the_observed_binding() {
    let db = database().await;
    let (grant, access) = bind_projects_prints();
    let port = reader(&db.pool, access).await;
    let (machine, revision): (Uuid, Uuid) = sqlx::query_as(
        "insert into printers(id,name) values(gen_random_uuid(),'Fixture')
         returning id,connection_revision",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let mut jobs = Jobs::new(machine);
    set_threshold(&db.pool, "acceptance").await;
    jobs.observe(&db.pool, &report("1", "paused", false))
        .await
        .unwrap();
    jobs.observe(&db.pool, &report("1", "cancelled", false))
        .await
        .unwrap();

    set_threshold(&db.pool, "completion").await;
    for (native, ended) in [("2", "error"), ("3", "complete")] {
        jobs.observe(&db.pool, &report(native, "printing", true))
            .await
            .unwrap();
        jobs.observe(&db.pool, &report(native, ended, true))
            .await
            .unwrap();
    }
    let page = port.read_changes(&grant, None).await.unwrap();
    assert_eq!(page.next().position, 2);

    set_threshold(&db.pool, "first_flow").await;
    jobs.observe(&db.pool, &report("4", "printing", false))
        .await
        .unwrap();
    assert_eq!(
        port.read_changes(&grant, Some(page.next()))
            .await
            .unwrap()
            .changes()
            .len(),
        0
    );
    let mut resumed = Jobs::new(machine);
    let flow = report("4", "printing", true);
    resumed.observe(&db.pool, &flow).await.unwrap();
    resumed.observe(&db.pool, &flow).await.unwrap();
    let next = port.read_changes(&grant, Some(page.next())).await.unwrap();
    assert_eq!(next.next().position, 3);
    let joined = page.changes().iter().chain(next.changes());
    let thresholds = [
        RecordingThreshold::Acceptance,
        RecordingThreshold::Completion,
        RecordingThreshold::FirstFlow,
    ];
    let target = MachineBinding {
        machine: machine.into(),
        revision: revision.into(),
    };
    for (change, threshold) in joined.zip(thresholds) {
        assert_qualification(change, target, threshold);
    }
    let (after_restart_grant, access) = bind_projects_prints();
    let after_restart = RecordedPrints::new(db.pool.clone(), access, page.next().history);
    assert_eq!(
        after_restart
            .read_changes(&after_restart_grant, Some(page.next()))
            .await
            .unwrap(),
        next
    );
}

async fn qualify(db: &mut PgConnection, binding: Option<Uuid>) -> sqlx::Result<Uuid> {
    sqlx::query_scalar(
        "insert into jobs(id,observed_printer_id,observed_binding,recording_threshold,recorded_at)
         values(gen_random_uuid(),gen_random_uuid(),$1,'first_flow',now())
         returning id",
    )
    .bind(binding)
    .fetch_one(db)
    .await
}

#[tokio::test]
async fn an_inflight_qualification_cannot_leave_a_hole_or_reorder_commits() {
    let db = database().await;
    let (grant, access) = bind_projects_prints();
    let port = reader(&db.pool, access).await;
    let mut first = db.pool.begin().await.unwrap();
    let abandoned = qualify(&mut first, Some(Uuid::new_v4())).await.unwrap();
    let mut second = db.pool.begin().await.unwrap();
    let mut contender = Box::pin(qualify(&mut second, Some(Uuid::new_v4())));
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut contender)
            .await
            .is_err()
    );
    let empty = port.read_changes(&grant, None).await.unwrap();
    assert_eq!(empty.next().position, 0);
    first.rollback().await.unwrap();
    let committed = contender.await.unwrap();
    second.commit().await.unwrap();
    let page = port.read_changes(&grant, Some(empty.next())).await.unwrap();
    assert_eq!(page.next().position, 1);
    assert_ne!(abandoned, committed);
    assert_eq!(page.changes()[0].record.print().print, committed.into());
}

#[tokio::test]
async fn migration_does_not_invent_replay_order_or_an_exact_legacy_binding() {
    let db = test_support::postgres().await;
    sqlx::migrate!("../../../crates/prism3d/migrations")
        .run_to(71, &db.pool)
        .await
        .unwrap();
    let mut connection = db.pool.acquire().await.unwrap();
    let old = qualify(&mut connection, Some(Uuid::new_v4()))
        .await
        .unwrap();
    crate::migrate(&db.pool).await.unwrap();
    let unbound = qualify(&mut connection, None).await.unwrap();
    let current = qualify(&mut connection, Some(Uuid::new_v4()))
        .await
        .unwrap();
    let (grant, access) = bind_projects_prints();
    let port = reader(&db.pool, access).await;
    let page = port.read_changes(&grant, None).await.unwrap();
    assert_eq!(page.next().position, 1);
    assert_eq!(page.changes()[0].record.print().print, current.into());
    let old_still_recorded: i64 =
        sqlx::query_scalar("select count(*) from recorded_prints where id in ($1,$2)")
            .bind(old)
            .bind(unbound)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(old_still_recorded, 2);
}

#[tokio::test]
async fn foreign_grants_divergence_and_missing_facts_never_report_empty_history() {
    let db = database().await;
    let (grant, access) = bind_projects_prints();
    let (wrong_grant, _) = bind_projects_prints();
    let port = reader(&db.pool, access).await;
    let mut conn = db.pool.acquire().await.unwrap();
    let job = qualify(&mut conn, Some(Uuid::new_v4())).await.unwrap();
    assert_eq!(
        port.read_changes(&wrong_grant, None).await,
        Err(ReadError::Forbidden)
    );
    let page = port.read_changes(&grant, None).await.unwrap();
    assert!(
        sqlx::query("update jobs set observed_binding=gen_random_uuid() where id=$1")
            .bind(job)
            .execute(&db.pool)
            .await
            .is_err()
    );
    sqlx::query("delete from jobs where id=$1")
        .bind(job)
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(
        port.read_changes(&grant, None).await,
        Err(ReadError::InvalidHistory)
    );
    sqlx::query("update machines_print_stream set generation=gen_random_uuid()")
        .execute(&db.pool)
        .await
        .unwrap();
    for after in [None, Some(page.next())] {
        assert_eq!(
            port.read_changes(&grant, after).await,
            Err(ReadError::DifferentHistory)
        );
    }
}

#[tokio::test]
async fn replay_pages_are_bounded_and_an_outage_does_not_advance_the_cursor() {
    let db = database().await;
    sqlx::query(
        "insert into jobs(id,observed_printer_id,observed_binding,recording_threshold,recorded_at)
         select gen_random_uuid(),gen_random_uuid(),gen_random_uuid(),'acceptance',now()
         from generate_series(1, 257)",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    let (grant, access) = bind_projects_prints();
    let port = reader(&db.pool, access).await;
    let first = port.read_changes(&grant, None).await.unwrap();
    assert!(first.more());
    assert_eq!(first.changes().len(), 256);
    let last = port.read_changes(&grant, Some(first.next())).await.unwrap();
    assert_eq!(last.changes()[0].position, 257);
    assert!(!last.more());
    db.pool.close().await;
    assert_eq!(
        port.read_changes(&grant, Some(last.next())).await,
        Err(ReadError::Unavailable)
    );
}
