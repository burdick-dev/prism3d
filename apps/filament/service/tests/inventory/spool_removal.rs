//! Removing a used-up spool and restoring it, and deleting a spool by naming a replacement (#123
//! step 6, ADR 0021), through the app's own routes.

use crate::support;

use chrono::{TimeZone, Utc};
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::kinds;
use support::service;
use uuid::Uuid;

/// A full 1000 g spool of Basic Red on its own spool, with the NFC tag `tag` when one is given.
async fn spool(service: &Service, tag: Option<&str>) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "spool",
            "empty_spool_weight_grams": 250,
            "nfc_tag": tag,
        }))
        .await
}

fn at(code: &str, then: &str) -> String {
    format!("/api/filament/spools/{code}{then}")
}

/// What a print charged to spool `code` took off it, `taken` of `grams`, as the print usage
/// accounting stores it.
async fn printed(service: &Service, code: &str, grams: f64, taken: f64) -> Uuid {
    let job = Uuid::new_v4();
    let at = Utc.with_ymd_and_hms(2026, 12, 13, 12, 0, 0).unwrap();
    crate::owner_sql!(
        &service.pool,
        |time| sqlx::query(
            "insert into spool_prints (job_id, holder, position, spool_id, grams, taken, settled, created_at) \
             select $1, 'ams:0', 1, id, $3, $4, true, $5 from spools where code = $2",
        )
        .bind(job)
        .bind(code)
        .bind(grams)
        .bind(taken)
        .bind(time(at)),
        execute
    )
    .expect("print");
    job
}

/// A drying run of spool `code` in a dryer.
async fn dried(service: &Service, code: &str) -> Uuid {
    let entry = Uuid::new_v4();
    let dryer = Uuid::new_v4();
    crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "insert into places (id, code, kind, name) values ($1, 'SUN', 'dryer', 'Sunlu')"
        )
        .bind(dryer),
        execute
    )
    .expect("dryer");
    let at = Utc.with_ymd_and_hms(2026, 12, 13, 12, 0, 0).unwrap();
    crate::owner_sql!(
        &service.pool,
        |time| sqlx::query(
            "insert into drying_entries (id, place_id, place_kind, started_at, duration_seconds, \
             temperature_celsius) values ($1, $2, 'dryer', $3, 3600, 50)",
        )
        .bind(entry)
        .bind(dryer)
        .bind(time(at)),
        execute
    )
    .expect("drying");
    crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "insert into drying_entry_spools (drying_entry_id, spool_id) \
             select $1, id from spools where code = $2",
        )
        .bind(entry)
        .bind(code),
        execute
    )
    .expect("dried spool");
    entry
}

fn codes(list: &Value, key: &str) -> Vec<String> {
    list[key]
        .as_array()
        .expect("spools")
        .iter()
        .filter_map(|spool| spool["code"].as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn only_a_used_up_spool_is_removed_and_it_leaves_the_lists_until_restored() {
    let service = service().await;
    let code = spool(&service, None).await;

    let (status, body) = service
        .send(Method::POST, &at(&code, "/removed"), None)
        .await;
    assert_eq!(status, 409, "a spool in stock is not removed: {body}");
    let (status, _) = service
        .send(Method::POST, &at(&code, "/used-up"), None)
        .await;
    assert_eq!(status, 200);

    let (status, removed) = service
        .send(Method::POST, &at(&code, "/removed"), None)
        .await;
    assert_eq!(status, 200, "{removed}");
    assert!(removed["removed_at"].is_string(), "{removed}");
    let (status, _) = service
        .send(Method::POST, &at(&code, "/removed"), None)
        .await;
    assert_eq!(status, 409, "removed already");
    let used_up = service.get("/api/filament/spools/used-up").await;
    assert!(!codes(&used_up, "spools").contains(&code), "{used_up}");
    let shelf = service.get("/api/filament/spools").await;
    assert_eq!(shelf["counts"]["used_up"], 0, "{}", shelf["counts"]);
    let page = service.get(&at(&code, "")).await;
    assert!(page["removed_at"].is_string(), "its page still opens");
    let left = json!({ "remaining_grams": 300 });
    let (status, _) = service
        .send(Method::POST, &at(&code, "/restore"), Some(left))
        .await;
    assert_eq!(
        status, 409,
        "a removed spool is restored before it is put back"
    );

    let (status, restored) = service
        .send(Method::DELETE, &at(&code, "/removed"), None)
        .await;
    assert_eq!(status, 200, "{restored}");
    assert!(restored["removed_at"].is_null());
    assert!(restored["archived_at"].is_string(), "it comes back used up");
    assert_eq!(
        kinds(&restored),
        ["added", "used_up", "removed", "unremoved"]
    );
    let used_up = service.get("/api/filament/spools/used-up").await;
    assert!(codes(&used_up, "spools").contains(&code));
    let (status, _) = service
        .send(Method::DELETE, &at(&code, "/removed"), None)
        .await;
    assert_eq!(status, 409, "not removed");
}

#[tokio::test]
async fn deleting_with_a_replacement_moves_its_prints_drying_and_tags_and_takes_its_usage() {
    let service = service().await;
    let mistake = spool(&service, Some("04:A1:B2:C3")).await;
    let replacement = spool(&service, None).await;
    let job = printed(&service, &mistake, 140.0, 140.0).await;
    let run = dried(&service, &mistake).await;

    let moving = service.get(&at(&mistake, "/deleting")).await;
    assert_eq!(
        moving,
        json!({ "prints": 1, "grams": 140.0, "drying_runs": 1, "tags": 1 })
    );
    let (status, body) = service.send(Method::DELETE, &at(&mistake, ""), None).await;
    assert_eq!(status, 409, "{body}");
    let (status, body) = service
        .send(
            Method::DELETE,
            &at(&mistake, &format!("?replacement={mistake}")),
            None,
        )
        .await;
    assert_eq!(status, 422, "a spool does not replace itself: {body}");
    let (status, body) = service
        .send(Method::DELETE, &at(&mistake, "?replacement=ZZZZZ"), None)
        .await;
    assert_eq!(status, 422, "{body}");
    let gone = spool(&service, None).await;
    for step in ["/used-up", "/removed"] {
        let (status, body) = service.send(Method::POST, &at(&gone, step), None).await;
        assert_eq!(status, 200, "{step}: {body}");
    }
    let (status, body) = service
        .send(
            Method::DELETE,
            &at(&mistake, &format!("?replacement={gone}")),
            None,
        )
        .await;
    assert_eq!(status, 422, "a removed spool replaces none: {body}");

    let path = at(
        &mistake,
        &format!("?replacement={}", replacement.to_lowercase()),
    );
    let (status, body) = service.send(Method::DELETE, &path, None).await;
    assert_eq!(status, 204, "{body}");
    let (status, _) = service.send(Method::GET, &at(&mistake, ""), None).await;
    assert_eq!(status, 404);
    let kept = service.get(&at(&replacement, "")).await;
    assert_eq!(
        kept["remaining_grams"], 860.0,
        "the print's grams come off it"
    );
    assert_eq!(kinds(&kept).last().map(String::as_str), Some("took_over"));
    assert_eq!(
        kept["tags"].as_array().map(Vec::len),
        Some(1),
        "its NFC tag moves too"
    );
    assert_transferred_records(&service, &replacement, job, run).await;
}

async fn assert_transferred_records(service: &Service, replacement: &str, job: Uuid, run: Uuid) {
    let (charged, taken, net): (Uuid, f64, f64) = crate::owner_sql!(
        &service.pool,
        sqlx::query_as(
            "select s.id, cast(p.taken as double precision), cast(p.charged_net_grams as double precision) \
             from spool_prints p join spools s on s.id = p.spool_id where p.job_id = $1",
        )
        .bind(job),
        fetch_one
    )
    .expect("the print");
    let replaced: Uuid = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select id from spools where code = $1").bind(replacement),
        fetch_one
    )
    .expect("replacement");
    assert_eq!((charged, taken, net), (replaced, 140.0, 1000.0));
    let dried: Uuid = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select spool_id from drying_entry_spools where drying_entry_id = $1")
            .bind(run),
        fetch_one
    )
    .expect("the run");
    assert_eq!(dried, replaced);
}

#[tokio::test]
async fn a_replacement_charges_its_remaining_grams_to_the_oldest_print_first() {
    let service = service().await;
    let (first, second) = (spool(&service, None).await, spool(&service, None).await);
    let short = service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "remaining_weight_grams": 100,
            "bought_as": "refill",
        }))
        .await;
    let other = spool(&service, None).await;
    let newer = printed(&service, &first, 50.0, 50.0).await;
    let older = printed(&service, &first, 80.0, 80.0).await;
    let earlier = Utc.with_ymd_and_hms(2026, 12, 12, 12, 0, 0).unwrap();
    crate::owner_sql!(
        &service.pool,
        |time| sqlx::query("update spool_prints set created_at = $2 where job_id = $1")
            .bind(older)
            .bind(time(earlier)),
        execute
    )
    .expect("older print happened first, even though it was recorded later");
    printed(&service, &second, 70.0, 70.0).await;

    let path = at(&first, &format!("?replacement={short}"));
    let (status, _) = service.send(Method::DELETE, &path, None).await;
    assert_eq!(status, 204);
    let left = service.get(&at(&short, "")).await;
    assert_eq!(left["remaining_grams"], 0.0, "down to 0 g, no further");
    let taken: Vec<(Uuid, f64)> = crate::owner_sql!(
        &service.pool,
        sqlx::query_as(
            "select p.job_id, cast(p.taken as double precision) \
             from spool_prints p join spools s on s.id = p.spool_id \
             where s.code = $1 order by p.created_at",
        )
        .bind(&short),
        fetch_all
    )
    .expect("taken");
    assert_eq!(taken, [(older, 80.0), (newer, 20.0)]);

    let path = at(&second, &format!("?replacement={other}&take_usage=false"));
    let (status, _) = service.send(Method::DELETE, &path, None).await;
    assert_eq!(status, 204);
    let kept = service.get(&at(&other, "")).await;
    assert_eq!(
        kept["remaining_grams"], 1000.0,
        "asked not to take the usage"
    );
}
