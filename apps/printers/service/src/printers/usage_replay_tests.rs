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
    sqlx::query("update machines_usage_changes set record_version = 2")
        .execute(pool)
        .await
        .unwrap();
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
    sqlx::query("update machines_usage_changes set first_visible_at = now() - interval '2 days'")
        .execute(&w.db.pool)
        .await
        .unwrap();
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

    sqlx::query("delete from machines_usage_changes where position = $1")
        .bind(i64::try_from(last.next().position).unwrap())
        .execute(&w.db.pool)
        .await
        .unwrap();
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
    let payload: serde_json::Value =
        sqlx::query_scalar("select payload from machines_usage_changes where position = 2")
            .fetch_one(&w.db.pool)
            .await
            .unwrap();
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
    sqlx::query("update machines_usage_changes set payload = $1 where position = 2")
        .bind(payload)
        .execute(&w.db.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn maintenance_rolls_back_retention_when_the_committed_prefix_has_a_gap() {
    let w = Workshop::new().await;
    let mut jobs = Jobs::new(w.printer);
    let mut opening = status("RUNNING", 80, TAG_A);
    planned(&mut opening, 40.0);
    w.observe(&mut jobs, &opening, 100).await;
    sqlx::query("update machines_usage_stream set tail = 2")
        .execute(&w.db.pool)
        .await
        .unwrap();
    let policy = RecoveryWindow::new(TimeDelta::days(1), NonZeroU64::MIN).unwrap();
    assert!(matches!(
        w.reader.maintain_history(policy).await,
        Err(sqlx::Error::Protocol(_))
    ));
    let floor: i64 = sqlx::query_scalar("select floor from machines_usage_stream")
        .fetch_one(&w.db.pool)
        .await
        .unwrap();
    assert_eq!(floor, 0);
    let retained: Vec<(i64, Option<DateTime<Utc>>)> =
        sqlx::query_as("select position, first_visible_at from machines_usage_changes")
            .fetch_all(&w.db.pool)
            .await
            .unwrap();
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
    sqlx::query("update machines_usage_changes set first_visible_at = now() + interval '1 day'")
        .execute(&w.db.pool)
        .await
        .unwrap();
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
    sqlx::query(
        "insert into machines_usage_changes (position, record_version, payload, first_visible_at)
         select n,1,'{}',now()-interval '2 days' from generate_series(1,4098) n where n<>2",
    )
    .execute(&w.db.pool)
    .await
    .unwrap();
    sqlx::query("update machines_usage_stream set tail = 4098")
        .execute(&w.db.pool)
        .await
        .unwrap();
    let policy = RecoveryWindow::new(TimeDelta::days(1), NonZeroU64::MIN).unwrap();
    assert!(matches!(
        w.reader.maintain_history(policy).await,
        Err(sqlx::Error::Protocol(_))
    ));
    let retained: (i64, Option<i64>) = sqlx::query_as(
        "select floor,(select min(position) from machines_usage_changes) from machines_usage_stream",
    ).fetch_one(&w.db.pool).await.unwrap();
    assert_eq!(retained, (0, Some(1)));
}
