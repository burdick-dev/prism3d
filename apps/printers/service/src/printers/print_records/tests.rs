use std::time::Duration;

use prism3d_contracts::machines::print_records_v1::bind_projects_prints;
use sea_query::InsertStatement;

use super::*;
use crate::database::query_pool;
use crate::printers::{jobs::Jobs, status::PrinterStatus};
use crate::test_database::Database;

async fn reader(pool: &Pool, access: MachinesPrintAccess) -> RecordedPrints {
    let stream = Query::select()
        .columns(["source", "generation"])
        .from("machines_print_stream")
        .take();
    let (source, generation): (Uuid, Uuid) =
        query_pool!(pool, stream, query_as_with, fetch_one).unwrap();
    let history = History {
        source: source.into(),
        generation: generation.into(),
    };
    RecordedPrints::new(pool.clone(), access, history)
}

async fn set_threshold(pool: &Pool, threshold: Threshold) {
    let statement = Query::update()
        .table("print_recording_policy")
        .value("threshold", threshold.expression(pool.engine()))
        .take();
    query_pool!(pool, statement, query_with, execute).unwrap();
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
    let db = Database::new().await;
    let (grant, access) = bind_projects_prints();
    let port = reader(&db.pool, access).await;
    let fixture = Query::insert()
        .into_table("printers")
        .columns(["id", "name"])
        .values_panic([Expr::val(Uuid::new_v4()), Expr::val("Fixture")])
        .returning(Query::returning().columns(["id", "connection_revision"]))
        .take();
    let (machine, revision): (Uuid, Uuid) =
        query_pool!(&db.pool, fixture, query_as_with, fetch_one).unwrap();
    let mut jobs = Jobs::new(machine);
    set_threshold(&db.pool, Threshold::Acceptance).await;
    jobs.observe(&db.pool, &report("1", "paused", false))
        .await
        .unwrap();
    jobs.observe(&db.pool, &report("1", "cancelled", false))
        .await
        .unwrap();

    set_threshold(&db.pool, Threshold::Completion).await;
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

    set_threshold(&db.pool, Threshold::FirstFlow).await;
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

fn qualifications() -> InsertStatement {
    Query::insert()
        .into_table("jobs")
        .columns([
            "id",
            "observed_printer_id",
            "observed_binding",
            "recording_threshold",
            "recorded_at",
        ])
        .take()
}

fn qualification(tx: &Transaction<'_>, job: Uuid, binding: Option<Uuid>) -> [Expr; 5] {
    [
        Expr::val(job),
        Expr::val(Uuid::new_v4()),
        Expr::val(binding),
        Threshold::FirstFlow.expression(tx.engine()),
        tx.now(),
    ]
}

async fn qualify(tx: &mut Transaction<'_>, binding: Option<Uuid>) -> sqlx::Result<Uuid> {
    let job = Uuid::new_v4();
    let statement = qualifications()
        .values_panic(qualification(tx, job, binding))
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(job)
}

#[tokio::test]
async fn an_inflight_qualification_cannot_leave_a_hole_or_reorder_commits() {
    let db = Database::new().await;
    let (grant, access) = bind_projects_prints();
    let port = reader(&db.pool, access).await;
    let mut first = db.pool.begin().await.unwrap();
    let abandoned = qualify(&mut first, Some(Uuid::new_v4())).await.unwrap();
    let mut contender = Box::pin(async {
        let mut second = db.pool.begin().await.unwrap();
        let job = qualify(&mut second, Some(Uuid::new_v4())).await.unwrap();
        second.commit().await.unwrap();
        job
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut contender)
            .await
            .is_err()
    );
    let empty = port.read_changes(&grant, None).await.unwrap();
    assert_eq!(empty.next().position, 0);
    first.rollback().await.unwrap();
    let committed = contender.await;
    let page = port.read_changes(&grant, Some(empty.next())).await.unwrap();
    assert_eq!(page.next().position, 1);
    assert_ne!(abandoned, committed);
    assert_eq!(page.changes()[0].record.print().print, committed.into());
}

#[tokio::test]
async fn a_print_without_an_exact_binding_does_not_enter_the_replay_stream() {
    let db = Database::new().await;
    let mut tx = db.pool.begin().await.unwrap();
    let unbound = qualify(&mut tx, None).await.unwrap();
    let current = qualify(&mut tx, Some(Uuid::new_v4())).await.unwrap();
    // Learning a binding later cannot guess which binding actually qualified.
    let later_binding = Query::update()
        .table("jobs")
        .value("observed_binding", Uuid::new_v4())
        .and_where(Expr::col("id").eq(unbound))
        .take();
    query_tx!(&mut tx, later_binding, query_with, execute).unwrap();
    tx.commit().await.unwrap();
    let (grant, access) = bind_projects_prints();
    let port = reader(&db.pool, access).await;
    let page = port.read_changes(&grant, None).await.unwrap();
    assert_eq!(page.next().position, 1);
    assert_eq!(page.changes()[0].record.print().print, current.into());
    let recorded = Query::select()
        .column("id")
        .from("recorded_prints")
        .and_where(Expr::col("id").eq(unbound))
        .take();
    let still_recorded: Uuid =
        query_pool!(&db.pool, recorded, query_scalar_with, fetch_one).unwrap();
    assert_eq!(still_recorded, unbound);
}

#[tokio::test]
async fn foreign_grants_divergence_and_missing_facts_never_report_empty_history() {
    let db = Database::new().await;
    let (grant, access) = bind_projects_prints();
    let (wrong_grant, _) = bind_projects_prints();
    let port = reader(&db.pool, access).await;
    let mut tx = db.pool.begin().await.unwrap();
    let job = qualify(&mut tx, Some(Uuid::new_v4())).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        port.read_changes(&wrong_grant, None).await,
        Err(ReadError::Forbidden)
    );
    let page = port.read_changes(&grant, None).await.unwrap();
    let replace = Query::update()
        .table("jobs")
        .value("observed_binding", Uuid::new_v4())
        .and_where(Expr::col("id").eq(job))
        .take();
    assert!(matches!(
        query_pool!(&db.pool, replace, query_with, execute),
        Err(sqlx::Error::Database(_))
    ));
    let delete = Query::delete()
        .from_table("jobs")
        .and_where(Expr::col("id").eq(job))
        .take();
    query_pool!(&db.pool, delete, query_with, execute).unwrap();
    assert_eq!(
        port.read_changes(&grant, None).await,
        Err(ReadError::InvalidHistory)
    );
    let generation = Query::update()
        .table("machines_print_stream")
        .value("generation", Uuid::new_v4())
        .take();
    query_pool!(&db.pool, generation, query_with, execute).unwrap();
    for after in [None, Some(page.next())] {
        assert_eq!(
            port.read_changes(&grant, after).await,
            Err(ReadError::DifferentHistory)
        );
    }
}

#[tokio::test]
async fn replay_pages_are_bounded_and_an_outage_does_not_advance_the_cursor() {
    let db = Database::new().await;
    let mut tx = db.pool.begin().await.unwrap();
    let mut batch = qualifications();
    for _ in 0..257 {
        batch.values_panic(qualification(&tx, Uuid::new_v4(), Some(Uuid::new_v4())));
    }
    query_tx!(&mut tx, batch, query_with, execute).unwrap();
    tx.commit().await.unwrap();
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
