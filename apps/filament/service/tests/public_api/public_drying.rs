//! Drying runs through the public API (#123 step 6, ADR 0021): recorded, read, listed by spool,
//! place and time, and corrected by JSON Merge Patch. AMS reports and dryer sessions are read-only.

use crate::support;

use chrono::{TimeDelta, TimeZone, Utc};
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::contract;
use support::public;
use support::public::Answer;
use support::public::Call;
use support::service;
use uuid::Uuid;

const RUNS: &str = "/drying";
const RUN: &str = "/drying/{run_id}";

async fn spool(service: &Service) -> String {
    service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await
}

async fn dryer(service: &Service) -> String {
    let (status, body) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Sunlu S4", "kind": "dryer" }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    body["code"].as_str().expect("code").to_string()
}

/// A run an AMS recorded for the spool `code`, as the AMS drying accounting writes one.
async fn ams_run(service: &Service, code: &str) -> Uuid {
    let id = Uuid::new_v4();
    let spot = Uuid::new_v4();
    let started = Utc.with_ymd_and_hms(2026, 12, 12, 7, 30, 0).unwrap();
    crate::owner_sql!(&service.pool, |pool, time| {
        let mut change = pool.begin().await.expect("begin");
        sqlx::query(
            "insert into drying_entries (id, place_kind, started_at, ams_spot_id, temperature_celsius) \
             values ($1, 'ams', $2, $3, 55)",
        )
        .bind(id)
        .bind(time(started))
        .bind(spot)
        .execute(&mut *change)
        .await
        .expect("ams run");
        sqlx::query(
            "insert into drying_entry_spools (drying_entry_id, spool_id) \
             select $1, id from spools where code = $2",
        )
        .bind(id)
        .bind(code)
        .execute(&mut *change)
        .await
        .expect("ams run spool");
        change.commit().await.expect("commit");
    });
    id
}

async fn list(service: &Service, token: &str, query: &str) -> Answer {
    public::call(
        service,
        token,
        Call::new(Method::GET, RUNS, &format!("{RUNS}{query}")),
    )
    .await
}

fn ids(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|run| run["id"].as_str().map(str::to_string))
        .collect()
}

/// A person's run of two new spools in a new dryer, recorded through the API: its id, the first
/// spool's code and the dryer's code.
async fn recorded(service: &Service, token: &str) -> (Answer, String, String) {
    let first = spool(service).await;
    let second = spool(service).await;
    let place = dryer(service).await;
    let mut form = contract::example("NewDryingRunRequest");
    form["spools"] = json!([second, first]);
    form["place"] = json!(place);
    let answer = public::call(
        service,
        token,
        Call::new(Method::POST, RUNS, RUNS).body(form),
    )
    .await;
    (answer, first, place)
}

#[tokio::test]
async fn a_run_is_recorded_and_read_in_the_units_asked_for() {
    check_drying_run(service().await).await;
}

#[tokio::test]
async fn standalone_clients_can_record_and_read_a_dryer_run() {
    check_drying_run(support::local::required().await).await;
}

async fn check_drying_run(service: Service) {
    let reader = public::client(&service, &["condition:read"]).await;
    let writer = public::client(&service, &["condition:write"]).await;
    let (denied, ..) = recorded(&service, &reader.token).await;
    assert_eq!(denied.status, 403);
    let (recorded, first, place) = recorded(&service, &writer.token).await;
    assert_eq!(recorded.status, 201, "{}", recorded.body);
    let id = recorded.body["id"].as_str().expect("id").to_string();
    assert_eq!(
        recorded.header("location"),
        format!("/api/filament/v1/drying/{id}")
    );
    assert_eq!(recorded.body["source"], "person");
    assert_eq!(
        recorded.body["duration"],
        json!({ "value": 240.0, "unit": "min" })
    );
    assert_eq!(recorded.body["place"]["code"], json!(place));
    assert_eq!(
        recorded.body["spools"][0],
        json!(first),
        "in the order they were added"
    );

    let by_place = list(&service, &reader.token, &format!("?place={place}")).await;
    assert_eq!(by_place.status, 200, "{}", by_place.body);
    assert_eq!(ids(&by_place.body), [id.as_str()]);

    let path = RUN.replace("{run_id}", &id);
    let asked = format!("{path}?units=duration:h,temperature:F");
    let read = public::call(&service, &reader.token, Call::new(Method::GET, RUN, &asked)).await;
    assert_eq!(read.status, 200, "{}", read.body);
    assert_eq!(read.body["duration"], json!({ "value": 4.0, "unit": "h" }));
    assert_eq!(
        read.body["temperature"],
        json!({ "value": 122.0, "unit": "F" })
    );
}

#[tokio::test]
async fn runs_are_listed_newest_first_by_spool_place_and_time_a_page_at_a_time() {
    let service = service().await;
    let reader = public::client(&service, &["condition:read"]).await;
    let writer = public::client(&service, &["condition:write"]).await;
    let (recorded, first, place) = recorded(&service, &writer.token).await;
    let id = recorded.body["id"].as_str().expect("id").to_string();
    let other = spool(&service).await;
    let from_ams = ams_run(&service, &other).await.to_string();

    let all = list(&service, &reader.token, "").await;
    assert_eq!(
        ids(&all.body),
        [from_ams.as_str(), id.as_str()],
        "newest first"
    );
    assert_eq!(all.body["items"][0]["source"], "ams");
    assert_eq!(all.body["items"][0]["duration"], Value::Null);
    let by_spool = list(&service, &reader.token, &format!("?spool={first}")).await;
    assert_eq!(ids(&by_spool.body), [id.as_str()]);
    let by_place = list(&service, &reader.token, &format!("?place={place}")).await;
    assert_eq!(ids(&by_place.body), [id.as_str()]);
    let since = list(&service, &reader.token, "?since=2026-12-11T00:00:00Z").await;
    assert_eq!(ids(&since.body), [from_ams.as_str()]);
    let first_page = list(&service, &reader.token, "?limit=1").await;
    let next = first_page.body["next"].as_str().expect("next");
    let rest = list(&service, &reader.token, &format!("?limit=1&cursor={next}")).await;
    assert_eq!(ids(&rest.body), [id.as_str()]);
    assert_eq!(rest.body["next"], Value::Null);
    let wrong = list(&service, &reader.token, "?since=yesterday").await;
    assert_eq!(wrong.status, 422);
}

#[tokio::test]
async fn a_run_is_refused_for_a_used_up_spool_a_shelf_or_a_wrong_value() {
    let service = service().await;
    let writer = public::client(&service, &["condition:write"]).await;
    let token = writer.token.as_str();
    let code = spool(&service).await;
    let mut form = contract::example("NewDryingRunRequest");
    form["spools"] = json!([code]);
    form["place"] = Value::Null;
    form["temperature"] = json!({ "value": 200, "unit": "C" });
    let hot = public::call(
        &service,
        token,
        Call::new(Method::POST, RUNS, RUNS).body(form.clone()),
    )
    .await;
    assert_eq!(hot.status, 422, "{}", hot.body);

    let (status, shelf) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Shelf", "kind": "shelf", "columns": 1, "rows": 1 }),
        )
        .await;
    assert_eq!(status, 201, "{shelf}");
    form["temperature"] = json!({ "value": 50, "unit": "C" });
    form["place"] = shelf["code"].clone();
    let not_a_dryer = public::call(
        &service,
        token,
        Call::new(Method::POST, RUNS, RUNS).body(form.clone()),
    )
    .await;
    assert_eq!(not_a_dryer.status, 422, "{}", not_a_dryer.body);

    form["place"] = Value::Null;
    form["spools"] = json!(["ZZZZZ"]);
    let missing = public::call(
        &service,
        token,
        Call::new(Method::POST, RUNS, RUNS).body(form.clone()),
    )
    .await;
    assert_eq!(missing.status, 404, "{}", missing.body);

    form["spools"] = json!([code]);
    service
        .send(
            Method::POST,
            &format!("/api/filament/spools/{code}/used-up"),
            None,
        )
        .await;
    let used_up = public::call(
        &service,
        token,
        Call::new(Method::POST, RUNS, RUNS).body(form),
    )
    .await;
    assert_eq!(used_up.status, 422, "{}", used_up.body);

    let wrong = json!({ "spools": [], "place": 3, "started_at": "soon" });
    let invalid = public::call(
        &service,
        token,
        Call::new(Method::POST, RUNS, RUNS).wrong_body(wrong),
    )
    .await;
    assert_eq!(invalid.status, 422, "{}", invalid.body);
}

/// A ten-minute stay during a one-hour session with power readings.
async fn metered_stay(
    service: &Service,
    code: &str,
    targets: Option<(i32, i64)>,
    peak: Option<f64>,
) -> Uuid {
    let place = dryer(service).await;
    let session = Uuid::new_v4();
    let stay = Uuid::new_v4();
    let meter = Uuid::new_v4();
    let ended = Utc.with_ymd_and_hms(2026, 12, 12, 8, 0, 0).unwrap();
    let started = ended - TimeDelta::hours(1);
    let arrived = ended - TimeDelta::minutes(10);
    let (target_temperature, target_seconds) = targets.unzip();

    crate::owner_sql!(&service.pool, |pool, time| {
        let mut change = pool.begin().await.expect("begin");
        sqlx::query(
            "insert into dryer_sessions (id, place_id, detected_start, detected_end,
                last_reading, started_at, ended_at, peak_watts, meter_revision,
                target_temperature_celsius, target_seconds, peak_temperature_celsius)
             select $1, id, $3, $4, $4, $3, $4, 45, $5, $6, $7, $8
             from places where code = $2",
        )
        .bind(session)
        .bind(&place)
        .bind(time(started))
        .bind(time(ended))
        .bind(meter)
        .bind(target_temperature)
        .bind(target_seconds)
        .bind(peak)
        .execute(&mut *change)
        .await
        .expect("dryer session");
        sqlx::query(
            "insert into drying_entries (id, automatic_session_id, place_id, started_at,
                duration_seconds, automatic_end)
             select $1, id, place_id, $3, 600, ended_at
             from dryer_sessions where id = $2",
        )
        .bind(stay)
        .bind(session)
        .bind(time(arrived))
        .execute(&mut *change)
        .await
        .expect("stay");
        let linked = sqlx::query(
            "insert into drying_entry_spools (drying_entry_id, spool_id) \
             select $1, id from spools where code = $2",
        )
        .bind(stay)
        .bind(code)
        .execute(&mut *change)
        .await
        .expect("stay spool");
        assert_eq!(linked.rows_affected(), 1);
        change.commit().await.expect("commit");
    });
    stay
}

#[tokio::test]
async fn an_automatic_stay_keeps_its_source_and_cannot_be_patched_as_a_manual_run() {
    let service = service().await;
    let code = spool(&service).await;
    let client = public::client(&service, &["condition:read", "condition:write"]).await;
    let id = metered_stay(&service, &code, None, None).await;
    let page = list(&service, &client.token, &format!("?spool={code}")).await;
    let run = &page.body["items"][0];
    assert_eq!(run["source"], "automatic");
    assert_eq!(run["duration"], json!({"value":10.0,"unit":"min"}));
    assert_eq!(run["temperature"], Value::Null);
    assert_eq!(run["target_duration"], Value::Null);
    assert_eq!(run["target_temperature"], Value::Null);
    assert_eq!(run["session_peak_temperature"], Value::Null);
    let path = RUN.replace("{run_id}", &id.to_string());
    let refused = public::call(
        &service,
        &client.token,
        Call::new(Method::PATCH, RUN, &path).body(json!({"notes":"x"})),
    )
    .await;
    assert_eq!(refused.status, 409, "{}", refused.body);
}

#[tokio::test]
async fn an_assisted_stay_keeps_its_plan_and_measured_peak_separate_and_refuses_manual_edits() {
    let service = service().await;
    let code = spool(&service).await;
    let client = public::client(&service, &["condition:read", "condition:write"]).await;
    let id = metered_stay(&service, &code, Some((50, 5400)), Some(48.5)).await;
    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    let history = &spool["drying"][0];
    assert_eq!(history["id"], json!(id));
    assert!(history["automatic_session_id"].is_string());
    assert_eq!(history["detected_finish"], true);
    assert_eq!(history["target_seconds"], 5400);
    assert_eq!(history["target_temperature_celsius"], 50);
    assert_eq!(history["peak_temperature_celsius"], 48.5);
    assert_eq!(history["temperature_celsius"], Value::Null);

    let page = list(&service, &client.token, &format!("?spool={code}")).await;
    let run = &page.body["items"][0];
    assert_eq!(run["source"], "assisted");
    assert_eq!(run["duration"], json!({"value": 10.0, "unit": "min"}));
    assert_eq!(run["temperature"], Value::Null);
    assert_eq!(
        run["target_duration"],
        json!({"value": 90.0, "unit": "min"})
    );
    assert_eq!(
        run["target_temperature"],
        json!({"value": 50.0, "unit": "C"})
    );
    assert_eq!(
        run["session_peak_temperature"],
        json!({"value": 48.5, "unit": "C"})
    );

    let path = RUN.replace("{run_id}", &id.to_string());
    let asked = format!("{path}?units=duration:h,temperature:F");
    let read = public::call(&service, &client.token, Call::new(Method::GET, RUN, &asked)).await;
    assert_eq!(read.status, 200, "{}", read.body);
    assert_eq!(
        read.body["target_duration"],
        json!({"value": 1.5, "unit": "h"})
    );
    assert_eq!(
        read.body["target_temperature"],
        json!({"value": 122.0, "unit": "F"})
    );
    assert_eq!(
        read.body["session_peak_temperature"],
        json!({"value": 119.3, "unit": "F"})
    );
    let refused = public::call(
        &service,
        &client.token,
        Call::new(Method::PATCH, RUN, &path)
            .body(json!({"notes": "x"}))
            .if_match(read.header("etag")),
    )
    .await;
    assert_eq!(refused.status, 409, "{}", refused.body);
}

#[tokio::test]
async fn a_persons_run_is_corrected_unless_it_changed_and_an_ams_run_is_not() {
    let service = service().await;
    let code = spool(&service).await;
    let client = public::client(&service, &["condition:read", "condition:write"]).await;
    let token = client.token.as_str();
    let mut form = contract::example("NewDryingRunRequest");
    form["spools"] = json!([code]);
    form["place"] = Value::Null;
    form["notes"] = json!("Oven");
    let recorded = public::call(
        &service,
        token,
        Call::new(Method::POST, RUNS, RUNS).body(form),
    )
    .await;
    let id = recorded.body["id"].as_str().expect("id");
    let path = RUN.replace("{run_id}", id);
    let first = recorded.header("etag").to_string();

    let patch = contract::example("DryingRunPatchRequest");
    let corrected = public::call(
        &service,
        token,
        Call::new(Method::PATCH, RUN, &path)
            .body(patch.clone())
            .if_match(&first),
    )
    .await;
    assert_eq!(corrected.status, 200, "{}", corrected.body);
    assert_eq!(
        corrected.body["duration"],
        json!({ "value": 300.0, "unit": "min" })
    );
    assert_eq!(
        corrected.body["temperature"],
        json!({ "value": 50.0, "unit": "C" })
    );
    assert_eq!(
        corrected.body["notes"], "Oven",
        "a member left out keeps its value"
    );
    let stale = public::call(
        &service,
        token,
        Call::new(Method::PATCH, RUN, &path)
            .body(patch)
            .if_match(&first),
    )
    .await;
    assert_eq!(stale.status, 412, "{}", stale.body);
    let cleared = public::call(
        &service,
        token,
        Call::new(Method::PATCH, RUN, &path).body(json!({ "notes": null })),
    )
    .await;
    assert_eq!(cleared.body["notes"], Value::Null);

    let from_ams = ams_run(&service, &code).await;
    let ams_path = RUN.replace("{run_id}", &from_ams.to_string());
    let refused = public::call(
        &service,
        token,
        Call::new(Method::PATCH, RUN, &ams_path).body(json!({ "notes": "x" })),
    )
    .await;
    assert_eq!(refused.status, 409, "{}", refused.body);
    let missing_path = RUN.replace("{run_id}", &Uuid::new_v4().to_string());
    let missing = public::call(&service, token, Call::new(Method::GET, RUN, &missing_path)).await;
    assert_eq!(missing.status, 404);
    let not_an_id =
        public::call(&service, token, Call::new(Method::GET, RUN, "/drying/nope")).await;
    assert_eq!(not_an_id.status, 404);
}
