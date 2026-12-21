//! The personal fleet keeps one allowlisted snapshot, not printer_get history.

use reqwest::StatusCode;
use serde_json::{Value, json};
use sqlx::types::chrono::{DateTime, Utc};
use uuid::Uuid;

use super::enrollment::{SERIAL, draft};
use super::{Workshop, common, fake, poll};

fn readings() -> Value {
    json!({
        "firmware":"fixture-new", "nozzle_diameter_mm":0.4,
        "progress_percent":34.5, "time_remaining_seconds":360,
        "estimated_end":"2030-02-03T04:05:06+01:00",
        "nozzle_temperature_c":213.5, "nozzle_target_temperature_c":215.0,
        "bed_temperature_c":59.5, "bed_target_temperature_c":60.0
    })
}

fn detail(online: bool, state: &str, mut fields: Value) -> Value {
    fields["id"] = json!("a");
    fields["organization_id"] = json!(42);
    fields["serial_number"] = json!(SERIAL);
    fields["online"] = json!(online);
    fields["state"] = json!(state);
    fields["job_id"] = json!(fake::PRIVATE);
    fields["current_job_id"] = json!(fake::PRIVATE);
    fields["dialog"] = json!({"message":fake::PRIVATE});
    fields["file"] = json!(fake::PRIVATE);
    fields["job"] = json!({"name":fake::PRIVATE});
    fields
}

async fn enroll(w: &Workshop, owner: Uuid) -> Value {
    let account = w.connect(owner, "Home", "home").await;
    w.offer();
    let review = w.tested(owner, &account, json!([draft("Desk")])).await;
    // Only the confirmation read counts, not the prior review.
    w.prusa.detail("a", detail(true, "PRINTING", readings()));
    assert_eq!(
        w.post(owner, "enroll", review).await.status(),
        StatusCode::NO_CONTENT
    );
    w.fleet(owner).await.remove(0)
}

async fn refresh(w: &Workshop, owner: Uuid, saved: &Value, data: Value) -> Value {
    w.prusa.detail("a", data);
    assert_eq!(
        w.update(owner, "refresh", saved).await,
        StatusCode::NO_CONTENT
    );
    w.fleet(owner).await.remove(0)
}

async fn during_listing(w: &Workshop) -> DateTime<Utc> {
    poll::waiting(w).await;
    let at = sqlx::query_scalar("select now()")
        .fetch_one(&w.pool)
        .await
        .unwrap();
    w.prusa.resume.notify_one();
    at
}

#[tokio::test]
async fn enrollment_and_manual_refresh_each_date_readings_before_their_listing() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let owner = common::add_profile(&db.pool, "Ada").await;
    let account = w.connect(owner, "Home", "home").await;
    w.offer();
    let review = w.tested(owner, &account, json!([draft("Desk")])).await;
    let reviewed: DateTime<Utc> = sqlx::query_scalar("select now()")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    w.prusa.pause_next_listing();
    let (response, listing) = tokio::join!(w.post(owner, "enroll", review), during_listing(&w));
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let saved = &w.fleet(owner).await[0];
    let observed: DateTime<Utc> = serde_json::from_value(saved["observed_at"].clone()).unwrap();
    assert!(reviewed <= observed && observed < listing);

    w.prusa.pause_next_listing();
    let (updated, next_listing) = tokio::join!(
        refresh(&w, owner, saved, detail(true, "PRINTING", readings())),
        during_listing(&w)
    );
    let refreshed: DateTime<Utc> = serde_json::from_value(updated["observed_at"].clone()).unwrap();
    assert!(listing < refreshed && refreshed < next_listing);
    assert_eq!(updated["telemetry"], readings());
}

#[tokio::test]
async fn only_verified_detail_readings_are_saved_and_only_for_the_owner() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let ada = common::add_profile(&db.pool, "Ada").await;
    let bob = common::add_profile(&db.pool, "Bob").await;
    let saved = enroll(&w, ada).await;
    assert_eq!(saved["telemetry"], readings());
    assert!(saved.get("job_id").is_none());
    let stored: Value = sqlx::query_scalar("select telemetry from prusa_printers")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(stored, readings());
    w.connect(bob, "Home", "home.bob").await;
    assert!(w.fleet(bob).await.is_empty());

    // Neither discovering the same printer nor testing it updates its snapshot.
    w.offer();
    let home = w.only_account(ada).await;
    let listing = w.post(ada, "printers", home.target()).await;
    let page = listing.json::<Value>().await.unwrap();
    assert_eq!(page["printers"][0]["already_added"], true);
    assert!(page["printers"][0].get("telemetry").is_none());
    let mut check = home.target();
    check["printers"] = json!([{"id":"a","organization_id":"42"}]);
    let response = w.post(ada, "test-printers", check).await;
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"results":[{"id":"a","organization_id":"42","status":"already_added"}]})
    );
    assert_eq!(w.fleet(ada).await, std::slice::from_ref(&saved));

    let mut wrong = detail(true, "IDLE", json!({"firmware":"other"}));
    wrong["organization_id"] = json!(11);
    w.prusa.detail("a", wrong);
    assert_eq!(
        w.update(ada, "refresh", &saved).await,
        StatusCode::BAD_GATEWAY
    );
    assert_eq!(w.fleet(ada).await, [saved]);
}

#[tokio::test]
async fn refresh_replaces_readings_and_discards_stale_job_and_offline_temperatures() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let ada = common::add_profile(&db.pool, "Ada").await;
    let saved = enroll(&w, ada).await;
    let paused = json!({
        "progress_percent":100, "time_remaining_seconds":0,
        "estimated_end":"2030-02-03T04:05:06Z", "bed_target_temperature_c":0
    });
    let paused = refresh(&w, ada, &saved, detail(true, "Paused", paused)).await;
    let t = &paused["telemetry"];
    assert_eq!(t["progress_percent"], 100.0);
    assert_eq!(t["time_remaining_seconds"], 0);
    assert_eq!(t["estimated_end"], "2030-02-03T04:05:06Z");
    assert_eq!(t["bed_target_temperature_c"], 0.0);
    assert!(t["firmware"].is_null() && t["nozzle_temperature_c"].is_null());

    for (online, state) in [(true, "IDLE"), (false, "PRINTING"), (true, "OFFLINE")] {
        let current = refresh(&w, ada, &saved, detail(online, state, readings())).await;
        assert_eq!(current["state"], state);
        let t = &current["telemetry"];
        assert_eq!(t["firmware"], "fixture-new");
        assert_eq!(t["nozzle_diameter_mm"], 0.4);
        assert!(t["progress_percent"].is_null());
        assert!(t["time_remaining_seconds"].is_null());
        assert!(t["estimated_end"].is_null());
        let expected = if state == "IDLE" {
            readings()
        } else {
            Value::Null
        };
        for field in [
            "nozzle_temperature_c",
            "nozzle_target_temperature_c",
            "bed_temperature_c",
            "bed_target_temperature_c",
        ] {
            assert_eq!(t[field], expected[field]);
        }
    }
    let empty = refresh(&w, ada, &saved, detail(true, "PRINTING", json!({}))).await;
    assert!(empty["telemetry"].is_null());
}

#[tokio::test]
async fn invalid_optional_fields_do_not_hide_valid_readings_or_basic_status() {
    let db = common::database().await;
    let w = Workshop::new(&db.pool).await;
    let ada = common::add_profile(&db.pool, "Ada").await;
    let saved = enroll(&w, ada).await;
    let mut malformed = json!({
        "firmware":"bad\u{0000}build", "nozzle_diameter_mm":0,
        "progress_percent":100.1, "time_remaining_seconds":-1,
        "estimated_end":"2030-02-03T04:05:06",
        "nozzle_temperature_c":"205", "nozzle_target_temperature_c":false,
        "bed_temperature_c":-300, "bed_target_temperature_c":{"value":60}
    });
    let current = refresh(&w, ada, &saved, detail(true, "paused", malformed.clone())).await;
    assert_eq!(current["state"], "paused");
    assert!(current["telemetry"].is_null());

    malformed["firmware"] = json!("   ");
    malformed["progress_percent"] = json!(-1);
    malformed["time_remaining_seconds"] = json!(0.5);
    malformed["estimated_end"] = json!("2030-02-30T04:05:06Z");
    malformed["nozzle_temperature_c"] = json!(-0.5);
    let current = refresh(&w, ada, &saved, detail(true, "printing", malformed)).await;
    let t = &current["telemetry"];
    assert_eq!(t["nozzle_temperature_c"], -0.5);
    assert!(t["firmware"].is_null());
    assert!(t["progress_percent"].is_null());
    assert!(t["time_remaining_seconds"].is_null());
    assert!(t["estimated_end"].is_null());
}

#[tokio::test]
async fn pre_telemetry_bindings_survive_upgrade_and_gain_readings_on_refresh() {
    let db = test_support::postgres().await;
    let before = sqlx::migrate::Migrator::with_migrations(
        sqlx::migrate!()
            .iter()
            .filter(|migration| migration.version < 46)
            .cloned()
            .collect(),
    );
    before.run(&db.pool).await.unwrap();
    let w = Workshop::new(&db.pool).await;
    let ada = common::add_profile(&db.pool, "Ada").await;
    let home = w.connect(ada, "Home", "home").await;
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into prusa_printers (profile_id,account_id,verified_revision,id,
         provider_id,organization_id,name,location,state,online)
         values ($1,$2,$3,$4,'a','42','Saved','Studio','IDLE',true)",
    )
    .bind(ada)
    .bind(home.id)
    .bind(home.revision)
    .bind(id)
    .execute(&db.pool)
    .await
    .unwrap();
    prism3d::migrate(&db.pool).await.unwrap();
    let old = w.fleet(ada).await.remove(0);
    assert_eq!(old["id"], id.to_string());
    assert_eq!(old["name"], "Saved");
    assert_eq!(old["location"], "Studio");
    assert_eq!(old["state"], "IDLE");
    assert!(old["telemetry"].is_null());
    assert_eq!(old.get("observed_at"), Some(&Value::Null));
    w.offer();
    assert_eq!(w.update(ada, "refresh", &old).await, StatusCode::NO_CONTENT);
    let new = w.fleet(ada).await.remove(0);
    assert_eq!(new["id"], old["id"]);
    assert_eq!(new["telemetry"]["bed_temperature_c"], 26.5);
    assert!(new["observed_at"].is_string());
}
