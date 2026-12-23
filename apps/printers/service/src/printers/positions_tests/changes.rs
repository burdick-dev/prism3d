//! What a printer report changes for Places, independently of spool moves.

use sqlx::postgres::PgListener;

use super::*;

async fn places_listener(pool: &PgPool) -> PgListener {
    let mut listener = PgListener::connect_with(pool).await.expect("listener");
    listener.listen("filament_changes").await.expect("listen");
    listener
}

/// Postgres delivers notifications in commit order. A marker after the write lets us check
/// for silence without guessing how long to wait.
async fn places_changed(pool: &PgPool, listener: &mut PgListener) -> bool {
    sqlx::query("select pg_notify('filament_changes', 'done')")
        .execute(pool)
        .await
        .expect("marker");
    let mut changed = false;
    loop {
        let notice = tokio::time::timeout(std::time::Duration::from_secs(10), listener.recv())
            .await
            .expect("missing marker")
            .expect("notice");
        if notice.payload() == "done" {
            return changed;
        }
        assert_eq!(notice.payload(), "places:");
        assert!(!changed, "duplicate Places notice");
        changed = true;
    }
}

#[tokio::test]
async fn only_crossing_the_unavailable_boundary_announces_a_status_change_to_places() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut listener = places_listener(pool).await;
    // A new printer starts with null status. Offline history stays after recovery.
    for (status, changed) in [
        (Some("unavailable"), true),
        (Some("unavailable"), false),
        (Some("ready"), true),
        (Some("printing"), false),
        (None, false),
        (Some("ready"), false),
        (Some("unavailable"), true),
        (None, true),
    ] {
        sqlx::query(
            "update printers set status = $1, offline_since = coalesce(offline_since, now()), \
             seen_at = now() where id = $2",
        )
        .bind(status)
        .bind(printer)
        .execute(pool)
        .await
        .expect("poll");
        assert_eq!(
            places_changed(pool, &mut listener).await,
            changed,
            "{status:?}"
        );
    }
}

#[tokio::test]
async fn only_online_job_state_changes_refresh_places() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    sqlx::query("update printers set status = 'connected' where id = $1")
        .bind(printer)
        .execute(pool)
        .await
        .unwrap();
    let mut listener = places_listener(pool).await;
    for (job_state, changed) in [
        (Some("printing"), true),
        (Some("printing"), false),
        (Some("paused"), true),
        (None, true),
    ] {
        sqlx::query(
            "update printers set job_state = $1, job_progress = coalesce(job_progress, 0) + 0.1 \
             where id = $2",
        )
        .bind(job_state)
        .bind(printer)
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(
            places_changed(pool, &mut listener).await,
            changed,
            "{job_state:?}"
        );
    }
    sqlx::query("update printers set status = 'unavailable' where id = $1")
        .bind(printer)
        .execute(pool)
        .await
        .unwrap();
    assert!(places_changed(pool, &mut listener).await);
    sqlx::query("update printers set job_state = 'printing' where id = $1")
        .bind(printer)
        .execute(pool)
        .await
        .unwrap();
    assert!(!places_changed(pool, &mut listener).await);
}

#[tokio::test]
async fn an_unreported_holder_is_not_an_empty_report_until_reporting_resumes() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut external = positions_of(&json!({"print": {"vt_tray": {"tray_type": ""}}}));
    external[0].slot.unreported = true;
    write(pool, printer, &external).await.unwrap();
    let first = rows(pool).await;
    assert!(first[0].unreported);

    let mut listener = places_listener(pool).await;
    external[0].slot.unreported = false;
    write(pool, printer, &external).await.unwrap();
    let empty = rows(pool).await;
    assert!(!empty[0].unreported);
    assert!(empty[0].seen_at > first[0].seen_at);
    assert!(places_changed(pool, &mut listener).await);

    external[0].slot.unreported = true;
    write(pool, printer, &external).await.unwrap();
    let unknown = rows(pool).await;
    assert!(unknown[0].unreported);
    assert_eq!(unknown[0].seen_at, empty[0].seen_at);
    assert!(places_changed(pool, &mut listener).await);
    write(pool, printer, &external).await.unwrap();
    assert!(!places_changed(pool, &mut listener).await);

    // Losing a reading of a loaded spool does not report an unload either.
    let loaded = positions_of(&json!({"print": {"vt_tray": {"tray_type": "PLA", "remain": 85}}}));
    write(pool, printer, &loaded).await.unwrap();
    let last_seen = rows(pool).await[0].seen_at;
    write(pool, printer, &external).await.unwrap();
    let lost = rows(pool).await;
    assert_eq!(lost[0].seen_at, last_seen);
    assert_eq!(lost[0].remaining, None);
}

#[tokio::test]
async fn an_h3c_percentage_refreshes_places_without_reporting_a_new_spool() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut positions = Positions::default();
    let mut report = h3c_report();
    report["print"]["ams"]["ams"][0]["tray"][0]["remain"] = json!(84.5);
    positions.after_poll(pool, printer, &poll(&report)).await;
    let first = rows(pool).await;
    assert_eq!(first[0].remaining, Some(84.5));
    assert!(first[1..].iter().all(|row| row.remaining.is_none()));

    let mut listener = places_listener(pool).await;
    // A new session rewrites an identical report, even though Places should stay quiet.
    write(pool, printer, &positions_of(&report)).await.unwrap();
    assert!(!places_changed(pool, &mut listener).await);
    for (remain, expected) in [(73, Some(73.0)), (0, None), (62, Some(62.0))] {
        report["print"]["ams"]["ams"][0]["tray"][0]["remain"] = json!(remain);
        positions.after_poll(pool, printer, &poll(&report)).await;
        let current = rows(pool).await;
        assert_eq!(current[0].remaining, expected);
        assert_eq!(current[0].seen_at, first[0].seen_at);
        assert!(places_changed(pool, &mut listener).await);
    }

    // Even if the slot still carries the last reading, unloading clears it.
    let mut unloaded = positions_of(&report);
    unloaded[0].slot.loaded = false;
    write(pool, printer, &unloaded).await.unwrap();
    let empty = rows(pool).await;
    assert_eq!(empty[0].remaining, None);
    assert!(empty[0].seen_at > first[0].seen_at);
}
