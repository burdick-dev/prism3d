//! The private list advertises a supplement only when /poll can act on it.
//! Time passes on the saved Connect snapshot, not on the local printer.

use printer_service::{database::Pool, query_pool};
use reqwest::StatusCode;
use sea_query::{Expr, ExprTrait, Query};
use serde_json::{Value, json};
use sqlx::types::chrono::{DateTime, Utc};
use uuid::Uuid;

use super::enrollment::{SERIAL, draft};
use super::poll::{enroll, link, poll, waiting};
use super::{Account, Workshop, common, database};

async fn paired(w: &Workshop) -> (Uuid, Account) {
    let pair = enroll(w, json!([draft("A")])).await;
    link(&w.pool).await;
    pair
}

async fn age(pool: &Pool, seconds: i64) {
    database::set_time(pool, "prusa_printers", "checked_at", -seconds, None).await;
}

async fn check(w: &Workshop, owner: Uuid, account: &Account, due: bool) {
    let snapshot = &w.fleet(owner).await[0];
    assert!(snapshot["local_id"].is_string());
    let expected = due.then(|| json!(true));
    assert_eq!(snapshot.get("supplement_due"), expected.as_ref());
    assert_eq!(snapshot.get("stale"), expected.as_ref());
    let before = w.prusa.calls();
    assert_eq!(poll(w, owner, account).await, StatusCode::NO_CONTENT);
    if due {
        assert_eq!(w.prusa.calls().details.len(), before.details.len() + 1);
        let refreshed = &w.fleet(owner).await[0];
        assert!(refreshed.get("supplement_due").is_none());
        assert!(refreshed.get("stale").is_none());
        assert_ne!(refreshed["checked_at"], snapshot["checked_at"]);
    } else {
        assert_eq!(w.prusa.calls(), before);
    }
}

#[tokio::test]
async fn only_missing_heaters_and_active_job_readings_need_live_supplements() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (owner, account) = paired(&w).await;
    for (state, missing, due) in [
        ("printing", "none", false),
        ("paused", "none", false),
        ("standby", "bed", true),
        ("standby", "bed_target", true),
        ("standby", "nozzle", true),
        ("standby", "nozzle_target", true),
        ("printing", "progress", true),
        ("printing", "remaining", true),
        ("paused", "progress", true),
        ("paused", "remaining", true),
        ("standby", "progress", false),
        ("complete", "remaining", false),
    ] {
        // The legacy nozzle_temp stays populated even when toolhead zero
        // has no temperature. JSON null and an absent key are both gaps.
        let details = if missing == "bed_target" {
            json!({})
        } else {
            json!({"bed_target":0})
        };
        let toolheads = json!([{
            "label": "T1", "active": false,
            "temperature": (missing != "nozzle").then_some(0),
            "target": (missing != "nozzle_target").then_some(0),
        }]);
        let statement = Query::update()
            .table("printers")
            .value("job_state", state)
            .value("bed_temp", (missing != "bed").then_some(0.0))
            .value("details", details)
            .value("toolheads", toolheads)
            .value("job_progress", (missing != "progress").then_some(0.0))
            .value("remaining_seconds", (missing != "remaining").then_some(0.0))
            .take();
        query_pool!(&db.pool, statement, query_with, execute).unwrap();
        age(&db.pool, 300).await;
        check(&w, owner, &account, due).await;
    }
}

#[tokio::test]
async fn live_cadence_follows_local_state_but_respects_offline_connect_reports() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (owner, account) = paired(&w).await;
    for (local, online, cloud, seconds) in [
        ("printing", true, "IDLE", 30),
        ("paused", true, "PRINTING", 60),
        ("standby", true, "PRINTING", 300),
        ("printing", false, "PRINTING", 600),
        ("printing", true, "Offline", 600),
    ] {
        machines_query!(
            &db.pool,
            execute,
            "update printers set job_state = $1, toolheads = '[]'",
            local
        )
        .unwrap();
        machines_query!(
            &db.pool,
            execute,
            "update prusa_printers set online = $1, state = $2",
            online,
            cloud
        )
        .unwrap();
        age(&db.pool, seconds - 10).await;
        check(&w, owner, &account, false).await;
        age(&db.pool, seconds).await;
        check(&w, owner, &account, true).await;
        check(&w, owner, &account, false).await;
    }
}

#[tokio::test]
async fn even_daily_metadata_waits_for_a_local_poll_with_a_known_job_state() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (owner, account) = paired(&w).await;
    age(&db.pool, 86400).await;
    for (seen, state) in [
        (false, Some("printing")),
        (true, None),
        (true, Some("unknown")),
    ] {
        let statement = Query::update()
            .table("printers")
            .value(
                "seen_at",
                if seen {
                    printer_service::database::now(db.pool.engine())
                } else {
                    Expr::null()
                },
            )
            .value("job_state", state)
            .take();
        query_pool!(&db.pool, statement, query_with, execute).unwrap();
        check(&w, owner, &account, false).await;
    }
    machines_query!(
        &db.pool,
        execute,
        "update printers set job_state = 'standby'"
    )
    .unwrap();
    machines_query!(
        &db.pool,
        execute,
        "update prusa_printers set telemetry = null"
    )
    .unwrap();
    w.prusa.detail(
        "a",
        json!({"id":"a","organization_id":42,"online":true,"serial":SERIAL,
               "firmware":"updated","nozzle_diameter_mm":0.6}),
    );
    // The same daily limit applies before and after metadata is supplied.
    for supplied in [false, true] {
        assert_eq!(w.fleet(owner).await[0]["telemetry"].is_object(), supplied);
        age(&db.pool, 86_300).await;
        check(&w, owner, &account, false).await;
        age(&db.pool, 86_400).await;
        check(&w, owner, &account, true).await;
        let telemetry = &w.fleet(owner).await[0]["telemetry"];
        assert_eq!(telemetry["firmware"], "updated");
        assert_eq!(telemetry["nozzle_diameter_mm"], 0.6);
    }
}

async fn backed_off(w: &Workshop, owner: Uuid, account: &Account, original: &Value) {
    let blocked = &w.fleet(owner).await[0];
    assert_eq!(blocked["checked_at"], original["checked_at"]);
    assert_eq!(blocked["observed_at"], original["observed_at"]);
    assert_eq!(blocked["stale"], true);
    assert!(blocked.get("supplement_due").is_none());
    let calls = w.prusa.calls();
    assert_eq!(poll(w, owner, account).await, StatusCode::NO_CONTENT);
    assert_eq!(w.prusa.calls(), calls);
}

#[tokio::test]
async fn throttling_and_bad_details_leave_a_stale_snapshot_without_requesting_repeats() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (owner, account) = paired(&w).await;
    machines_query!(&db.pool, execute, "update printers set bed_temp = null").unwrap();
    age(&db.pool, 300).await;
    let original = &w.fleet(owner).await[0];
    assert_eq!(original["supplement_due"], true);
    w.prusa.reject_listing(StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        poll(&w, owner, &account).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    backed_off(&w, owner, &account, original).await;

    database::set_time(&db.pool, "prusa_accounts", "poll_retry_at", -1, None).await;
    // A detail without the verified hardware cannot refresh this binding.
    w.prusa
        .detail("a", json!({"id":"a","organization_id":42,"online":true}));
    let before = w.prusa.calls();
    assert_eq!(poll(&w, owner, &account).await, StatusCode::NO_CONTENT);
    assert_eq!(w.prusa.calls().details.len(), before.details.len() + 1);
    backed_off(&w, owner, &account, original).await;

    database::set_time(&db.pool, "prusa_printers", "poll_retry_at", -1, None).await;
    w.offer();
    check(&w, owner, &account, true).await;
}

#[tokio::test]
async fn fallback_is_published_before_a_separate_supplement_can_throttle_the_account() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (owner, account) = enroll(&w, json!([draft("A"), {"id":"b","name":"B"}])).await;
    link(&db.pool).await;
    // The daily supplement is older, but B has no working local connection.
    database::set_time(&db.pool, "prusa_printers", "checked_at", -3600, None).await;
    database::set_time(
        &db.pool,
        "prusa_printers",
        "checked_at",
        -172_800,
        Some(Expr::col("provider_id").eq("a")),
    )
    .await;
    w.prusa
        .detail("b", json!({"id":"b","online":true,"state":"PRINTING"}));
    let pending = w.fleet(owner).await;
    assert!(pending.iter().all(|p| p.get("supplement_due").is_none()));
    let before = w.prusa.calls().details.len();
    assert_eq!(poll(&w, owner, &account).await, StatusCode::NO_CONTENT);
    assert_eq!(
        &w.prusa.calls().details[before..],
        &[json!({"printer_id":"b"})]
    );
    let fleet = w.fleet(owner).await;
    assert_eq!(fleet[0]["name"], "B");
    assert_eq!(fleet[0]["state"], "PRINTING");
    assert_eq!(fleet[1]["supplement_due"], true);

    w.prusa.reject_detail(StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        poll(&w, owner, &account).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(w.fleet(owner).await[0], fleet[0]);
    // Retry-After is still account-wide, even if A subsequently loses its local link.
    machines_query!(
        &db.pool,
        execute,
        "update printers set status = 'unavailable'"
    )
    .unwrap();
    let calls = w.prusa.calls();
    assert_eq!(poll(&w, owner, &account).await, StatusCode::NO_CONTENT);
    assert_eq!(w.prusa.calls(), calls);
}

#[tokio::test]
async fn local_recovery_during_listing_cancels_the_supplement() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (owner, account) = paired(&w).await;
    machines_query!(&db.pool, execute, "update printers set bed_temp = null").unwrap();
    age(&db.pool, 300).await;
    assert_eq!(w.fleet(owner).await[0]["supplement_due"], true);
    let before = w.prusa.calls();
    w.prusa.pause_next_listing();
    let recover = async {
        waiting(&w).await;
        let leased = &w.fleet(owner).await[0];
        assert_eq!(leased["stale"], true);
        assert!(leased.get("supplement_due").is_none());
        machines_query!(&db.pool, execute, "update printers set bed_temp = 21").unwrap();
        w.prusa.resume.notify_one();
    };
    let (status, ()) = tokio::join!(poll(&w, owner, &account), recover);
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(w.prusa.calls().details, before.details);
    check(&w, owner, &account, false).await;
}

async fn start_job(pool: &Pool, name: &str) -> DateTime<Utc> {
    machines_query!(
        pool,
        execute,
        "update printers set job_state = 'printing', job_name = $1",
        name
    )
    .unwrap();
    let started_at = database::now(pool).await;
    let job = Query::select()
        .expr(Expr::val(Uuid::new_v4()))
        .columns(["id", "job_name", "name"])
        .expr(Expr::val(started_at))
        .from("printers")
        .take();
    let statement = Query::insert()
        .into_table("jobs")
        .columns(["id", "printer_id", "name", "printer_name", "started_at"])
        .select_from(job)
        .unwrap()
        .returning_col("started_at")
        .take();
    query_pool!(pool, statement, query_scalar_with, fetch_one).unwrap()
}

#[tokio::test]
async fn job_switch_during_detail_keeps_observation_before_the_new_job() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (owner, account) = paired(&w).await;
    let first = start_job(&db.pool, "A").await;
    age(&db.pool, 30).await;
    assert_eq!(w.fleet(owner).await[0]["supplement_due"], true);
    w.prusa.detail(
        "a",
        json!({"id":"a","organization_id":42,"serial":SERIAL,"online":true,
               "state":"PRINTING","progress_percent":85,"time_remaining_seconds":90}),
    );
    w.prusa.pause_next_detail();
    let switch = async {
        waiting(&w).await;
        // The provider has captured A. B is also printing with missing
        // progress, so the same binding remains eligible at save time.
        database::set_time(&db.pool, "jobs", "ended_at", 0, None).await;
        let second = start_job(&db.pool, "B").await;
        w.prusa.resume.notify_one();
        second
    };
    let (status, second) = tokio::join!(poll(&w, owner, &account), switch);
    assert_eq!(status, StatusCode::NO_CONTENT);
    let saved = &w.fleet(owner).await[0];
    assert_eq!(saved["telemetry"]["progress_percent"], 85.0);
    assert_eq!(saved["telemetry"]["time_remaining_seconds"], 90);
    let checked: DateTime<Utc> = serde_json::from_value(saved["checked_at"].clone()).unwrap();
    assert!(checked > second);
    let observed: DateTime<Utc> = serde_json::from_value(saved["observed_at"].clone()).unwrap();
    assert!(first <= observed && observed < second);
    assert!(saved.get("supplement_due").is_none());
}
