use std::num::NonZeroU64;

use chrono::TimeDelta;
use prism3d_contracts::machines::usage_v1::{PAGE_LIMIT, ReadError};
use prism3d_contracts::recovery_v1::RecoveryWindow;

use super::*;

#[tokio::test]
async fn another_ams_serials_stored_stamp_cannot_authorize_occupancy() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    let mut opening = status("RUNNING", -1, TAG_A);
    planned(&mut opening, 40.0);
    let other_ams =
        OccupancyStamps::from([(("ams:0".into(), Some("another-ams".into()), 1), at(100))]);
    jobs.observe_with_occupancy(&w.db.pool, &opening, &other_ams)
        .await
        .unwrap();
    let page = w.page(None).await;
    let unresolved = only(&page);
    assert_eq!(unresolved.planned_grams.map(f64::from), Some(40.0));
    assert_eq!(unresolved.occupancy_observed_at, None);
    assert_eq!(unresolved.tag, None);
}

#[tokio::test]
async fn replay_reports_gaps_and_wrong_authority_instead_of_empty_history() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    w.observe(&mut jobs, &status("RUNNING", 80, TAG_A), 100)
        .await;
    w.observe(&mut jobs, &status("RUNNING", 76, TAG_A), 110)
        .await;
    let checkpoint = w.page(None).await.next();
    let pool = &w.db.pool;
    let version = Query::update()
        .table("machines_usage_changes")
        .value("record_version", 2)
        .take();
    query_pool!(pool, version, query_with, execute).unwrap();
    assert_eq!(
        w.reader.read_changes(&w.grant, None).await,
        Err(ReadError::UnsupportedRecordVersion(2))
    );
    let new_history = w
        .reader
        .fence_restored_history(checkpoint.history)
        .await
        .unwrap();
    assert_eq!(new_history.source, checkpoint.history.source);
    assert_ne!(new_history.generation, checkpoint.history.generation);
    assert_eq!(
        w.reader.fence_restored_history(checkpoint.history).await,
        Err(ReadError::DifferentHistory),
        "an already-rotated generation does not match the expected restoration evidence"
    );
    assert_eq!(
        w.reader.read_changes(&w.grant, Some(checkpoint)).await,
        Err(ReadError::DifferentHistory),
        "the restored timeline is fenced even at the same tail"
    );
    pool.close().await;
    let (other, _) = bind_filament_usage();
    assert_eq!(
        w.reader.read_changes(&other, None).await,
        Err(ReadError::Forbidden)
    );
    assert_eq!(
        w.reader.read_changes(&w.grant, None).await,
        Err(ReadError::Unavailable)
    );
}

#[tokio::test]
async fn retention_requires_verified_commit_age_and_enough_newer_positions() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    w.observe(&mut jobs, &status("RUNNING", 80, TAG_A), 100)
        .await;
    w.observe(&mut jobs, &status("RUNNING", 76, TAG_A), 110)
        .await;
    let first = w.page(None).await.next();
    w.observe(&mut jobs, &status("RUNNING", 74, TAG_A), 120)
        .await;
    let policy = RecoveryWindow::new(TimeDelta::days(1), NonZeroU64::MIN).unwrap();
    w.reader.maintain_history(policy).await.unwrap();
    assert_eq!(
        w.page(None).await.changes().len(),
        2,
        "old observation time does not qualify"
    );
    set_visibility(&w, at(100)).await;
    w.reader.maintain_history(policy).await.unwrap();
    assert_eq!(
        w.reader.read_changes(&w.grant, None).await,
        Err(ReadError::CursorExpired)
    );
    let remaining = w.page(Some(first)).await;
    assert_eq!(only(&remaining).revision.get(), 2);
    assert_eq!(remaining.next().position, 2);
}

#[tokio::test]
async fn a_reader_can_page_a_backlog_but_cannot_advance_over_a_gap() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    w.observe(&mut jobs, &status("RUNNING", 80, TAG_A), 100)
        .await;
    for index in 0..=PAGE_LIMIT {
        let percent = if index % 2 == 0 { 76 } else { 75 };
        w.observe(
            &mut jobs,
            &status("RUNNING", percent, TAG_A),
            101 + i64::try_from(index).unwrap(),
        )
        .await;
    }
    let first = w.page(None).await;
    assert_eq!(first.changes().len(), PAGE_LIMIT);
    assert!(first.more());
    let last = w.page(Some(first.next())).await;
    assert_eq!(
        only(&last).revision.get(),
        u64::try_from(PAGE_LIMIT + 1).unwrap()
    );
    assert!(!last.more());

    let delete = Query::delete()
        .from_table("machines_usage_changes")
        .and_where(Expr::col("position").eq(i64::try_from(last.next().position).unwrap()))
        .take();
    query_pool!(&w.db.pool, delete, query_with, execute).unwrap();
    assert_eq!(
        w.reader.read_changes(&w.grant, Some(first.next())).await,
        Err(ReadError::InvalidHistory),
    );
}

#[tokio::test]
async fn invalid_retained_usage_values_block_replay_until_repaired() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    let mut opening = status("RUNNING", 80, TAG_A);
    planned(&mut opening, 40.0);
    w.observe(&mut jobs, &opening, 100).await;
    let mut running = status("RUNNING", 76, TAG_A);
    planned(&mut running, 40.0);
    w.observe(&mut jobs, &running, 110).await;
    let original = w.page(None).await;
    assert_eq!(original.next().position, 2);
    let stored = Query::select()
        .column("payload")
        .from("machines_usage_changes")
        .and_where(Expr::col("position").eq(2_i64))
        .take();
    let payload: serde_json::Value =
        query_pool!(&w.db.pool, stored, query_scalar_with, fetch_one).unwrap();
    for (pointer, bad) in [
        ("/payload", json!("not a revision")),
        ("/payload/spot/holder", json!(" ")),
        ("/payload/spot/slot", json!(0)),
        ("/payload/occupant/serial", json!(" ")),
        ("/payload/percent/start", json!(-1)),
        ("/payload/percent/latest", json!(101)),
        ("/payload/grams", json!(-1)),
    ] {
        let mut corrupt = payload.clone();
        *corrupt.pointer_mut(pointer).unwrap() = bad;
        replace_revision(&w, &corrupt).await;
        assert_eq!(
            w.reader.read_changes(&w.grant, None).await,
            Err(ReadError::InvalidHistory),
            "{pointer}",
        );
    }
    replace_revision(&w, &payload).await;
    assert_eq!(w.page(None).await, original);
}

async fn replace_revision(w: &Workshop, payload: &serde_json::Value) {
    let statement = Query::update()
        .table("machines_usage_changes")
        .value("payload", payload.clone())
        .and_where(Expr::col("position").eq(2_i64))
        .take();
    query_pool!(&w.db.pool, statement, query_with, execute).unwrap();
}

async fn set_visibility(w: &Workshop, time: DateTime<Utc>) {
    let statement = Query::update()
        .table("machines_usage_changes")
        .value("first_visible_at", time)
        .take();
    query_pool!(&w.db.pool, statement, query_with, execute).unwrap();
}

async fn set_tail(w: &Workshop, position: i64) {
    let statement = Query::update()
        .table("machines_usage_stream")
        .value("tail", position)
        .take();
    query_pool!(&w.db.pool, statement, query_with, execute).unwrap();
}

#[tokio::test]
async fn maintenance_rolls_back_retention_when_the_committed_prefix_has_a_gap() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    let mut opening = status("RUNNING", 80, TAG_A);
    planned(&mut opening, 40.0);
    w.observe(&mut jobs, &opening, 100).await;
    set_tail(&w, 2).await;
    let policy = RecoveryWindow::new(TimeDelta::days(1), NonZeroU64::MIN).unwrap();
    assert!(matches!(
        w.reader.maintain_history(policy).await,
        Err(sqlx::Error::Protocol(_))
    ));
    let stream = Query::select()
        .column("floor")
        .from("machines_usage_stream")
        .take();
    let floor: i64 = query_pool!(&w.db.pool, stream, query_scalar_with, fetch_one).unwrap();
    assert_eq!(floor, 0);
    let changes = Query::select()
        .columns(["position", "first_visible_at"])
        .from("machines_usage_changes")
        .take();
    let retained: Vec<(i64, Option<DateTime<Utc>>)> =
        query_pool!(&w.db.pool, changes, query_as_with, fetch_all).unwrap();
    assert_eq!(
        retained,
        vec![(1, None)],
        "the attempted visibility stamp rolled back"
    );
}

#[tokio::test]
async fn maintenance_leaves_the_checkpoint_unchanged_when_commit_evidence_is_in_the_future() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    let mut opening = status("RUNNING", 80, TAG_A);
    planned(&mut opening, 40.0);
    w.observe(&mut jobs, &opening, 100).await;
    let original = w.page(None).await;
    set_visibility(&w, at(4_102_444_800)).await; // 2100-01-01
    let policy = RecoveryWindow::new(TimeDelta::days(1), NonZeroU64::MIN).unwrap();
    assert!(matches!(
        w.reader.maintain_history(policy).await,
        Err(sqlx::Error::Protocol(_))
    ));
    assert_eq!(w.page(None).await, original);
}

#[tokio::test]
async fn a_full_retention_batch_cannot_prune_past_a_missing_position() {
    let w = Workshop::new().await;
    // A full batch can have the expected count despite a hole: the following
    // row from beyond the bounded prefix would otherwise fill its place.
    let positions: Vec<_> = (1_i64..=4098).filter(|position| *position != 2).collect();
    for page in positions.chunks(256) {
        let mut insert = Query::insert();
        insert.into_table("machines_usage_changes").columns([
            "position",
            "record_version",
            "payload",
            "first_visible_at",
        ]);
        for position in page {
            insert.values_panic([
                Expr::val(*position),
                Expr::val(1),
                Expr::val(json!({})),
                Expr::val(at(100)),
            ]);
        }
        query_pool!(&w.db.pool, insert, query_with, execute).unwrap();
    }
    set_tail(&w, 4098).await;
    let policy = RecoveryWindow::new(TimeDelta::days(1), NonZeroU64::MIN).unwrap();
    assert!(matches!(
        w.reader.maintain_history(policy).await,
        Err(sqlx::Error::Protocol(_))
    ));
    let earliest = Query::select()
        .expr(Func::min(Expr::col("position")))
        .from("machines_usage_changes")
        .take();
    let statement = Query::select()
        .column("floor")
        .expr(Expr::from(earliest))
        .from("machines_usage_stream")
        .take();
    let retained: (i64, Option<i64>) =
        query_pool!(&w.db.pool, statement, query_as_with, fetch_one).unwrap();
    assert_eq!(retained, (0, Some(1)));
}
