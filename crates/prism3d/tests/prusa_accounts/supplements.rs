//! The private list advertises a supplement only when /poll can act on it.
//! Time passes on the saved Connect snapshot, not on the local printer.

use reqwest::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::types::chrono::{DateTime, Utc};
use uuid::Uuid;

use super::enrollment::{SERIAL, draft};
use super::poll::{enroll, link, poll, waiting};
use super::{Account, Workshop, common};

async fn paired(w: &Workshop) -> (Uuid, Account) {
    let pair = enroll(w, json!([draft("A")])).await;
    link(&w.pool).await;
    pair
}

async fn age(pool: &PgPool, seconds: i32) {
    sqlx::query("update prusa_printers set checked_at = now() - make_interval(secs => $1)")
        .bind(f64::from(seconds))
        .execute(pool)
        .await
        .unwrap();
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
    let w = Workshop::new(&db.pool).await;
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
        sqlx::query(
            "update printers set job_state = $1,
             bed_temp = case when $2 <> 'bed' then 0 end,
             details = case when $2 = 'bed_target' then '{}'::jsonb
                            else jsonb_build_object('bed_target', 0) end,
             toolheads = jsonb_build_array(jsonb_build_object(
                 'label', 'T1', 'active', false,
                 'temperature', case when $2 <> 'nozzle' then 0 end,
                 'target', case when $2 <> 'nozzle_target' then 0 end)),
             job_progress = case when $2 <> 'progress' then 0 end,
             remaining_seconds = case when $2 <> 'remaining' then 0 end",
        )
        .bind(state)
        .bind(missing)
        .execute(&db.pool)
        .await
        .unwrap();
        age(&db.pool, 300).await;
        check(&w, owner, &account, due).await;
    }
}

#[tokio::test]
async fn live_cadence_follows_local_state_but_respects_offline_connect_reports() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let (owner, account) = paired(&w).await;
    for (local, online, cloud, seconds) in [
        ("printing", true, "IDLE", 30),
        ("paused", true, "PRINTING", 60),
        ("standby", true, "PRINTING", 300),
        ("printing", false, "PRINTING", 600),
        ("printing", true, "Offline", 600),
    ] {
        sqlx::query("update printers set job_state = $1, toolheads = '[]'")
            .bind(local)
            .execute(&db.pool)
            .await
            .unwrap();
        sqlx::query("update prusa_printers set online = $1, state = $2")
            .bind(online)
            .bind(cloud)
            .execute(&db.pool)
            .await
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
    let w = Workshop::new(&db.pool).await;
    let (owner, account) = paired(&w).await;
    age(&db.pool, 86400).await;
    for (seen, state) in [
        (false, Some("printing")),
        (true, None),
        (true, Some("unknown")),
    ] {
        sqlx::query("update printers set seen_at = case when $1 then now() end, job_state = $2")
            .bind(seen)
            .bind(state)
            .execute(&db.pool)
            .await
            .unwrap();
        check(&w, owner, &account, false).await;
    }
    sqlx::query("update printers set job_state = 'standby'")
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::query("update prusa_printers set telemetry = null")
        .execute(&db.pool)
        .await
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
    let w = Workshop::new(&db.pool).await;
    let (owner, account) = paired(&w).await;
    sqlx::query("update printers set bed_temp = null")
        .execute(&db.pool)
        .await
        .unwrap();
    age(&db.pool, 300).await;
    let original = &w.fleet(owner).await[0];
    assert_eq!(original["supplement_due"], true);
    w.prusa.reject_listing(StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        poll(&w, owner, &account).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    backed_off(&w, owner, &account, original).await;

    sqlx::query("update prusa_accounts set poll_retry_at = now() - interval '1 second'")
        .execute(&db.pool)
        .await
        .unwrap();
    // A detail without the verified hardware cannot refresh this binding.
    w.prusa
        .detail("a", json!({"id":"a","organization_id":42,"online":true}));
    let before = w.prusa.calls();
    assert_eq!(poll(&w, owner, &account).await, StatusCode::NO_CONTENT);
    assert_eq!(w.prusa.calls().details.len(), before.details.len() + 1);
    backed_off(&w, owner, &account, original).await;

    sqlx::query("update prusa_printers set poll_retry_at = now() - interval '1 second'")
        .execute(&db.pool)
        .await
        .unwrap();
    w.offer();
    check(&w, owner, &account, true).await;
}

#[tokio::test]
async fn fallback_is_published_before_a_separate_supplement_can_throttle_the_account() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let (owner, account) = enroll(&w, json!([draft("A"), {"id":"b","name":"B"}])).await;
    link(&db.pool).await;
    // The daily supplement is older, but B has no working local connection.
    sqlx::query(
        "update prusa_printers set checked_at = now() -
         case when provider_id = 'a' then interval '2 days' else interval '1 hour' end",
    )
    .execute(&db.pool)
    .await
    .unwrap();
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
    sqlx::query("update printers set status = 'unavailable'")
        .execute(&db.pool)
        .await
        .unwrap();
    let calls = w.prusa.calls();
    assert_eq!(poll(&w, owner, &account).await, StatusCode::NO_CONTENT);
    assert_eq!(w.prusa.calls(), calls);
}

#[tokio::test]
async fn local_recovery_during_listing_cancels_the_supplement() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let (owner, account) = paired(&w).await;
    sqlx::query("update printers set bed_temp = null")
        .execute(&db.pool)
        .await
        .unwrap();
    age(&db.pool, 300).await;
    assert_eq!(w.fleet(owner).await[0]["supplement_due"], true);
    let before = w.prusa.calls();
    w.prusa.pause_next_listing();
    let recover = async {
        waiting(&w).await;
        let leased = &w.fleet(owner).await[0];
        assert_eq!(leased["stale"], true);
        assert!(leased.get("supplement_due").is_none());
        sqlx::query("update printers set bed_temp = 21")
            .execute(&db.pool)
            .await
            .unwrap();
        w.prusa.resume.notify_one();
    };
    let (status, ()) = tokio::join!(poll(&w, owner, &account), recover);
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(w.prusa.calls().details, before.details);
    check(&w, owner, &account, false).await;
}

async fn start_job(pool: &PgPool, name: &str) -> DateTime<Utc> {
    sqlx::query("update printers set job_state = 'printing', job_name = $1")
        .bind(name)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query_scalar(
        "insert into jobs (id, printer_id, name, printer_name)
         select gen_random_uuid(), id, job_name, name from printers returning started_at",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn job_switch_during_detail_keeps_observation_before_the_new_job() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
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
        sqlx::query("update jobs set ended_at = now()")
            .execute(&db.pool)
            .await
            .unwrap();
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
