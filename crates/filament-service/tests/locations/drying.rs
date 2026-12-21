//! Drying runs through the API (#123 step 5.6): recorded for every spool in a dryer or somewhere
//! else, listed on each spool's page and its dryer's card, and corrected afterwards.

use crate::support;

use chrono::DateTime;
use chrono::Utc;
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::service;

async fn spool(service: &Service) -> String {
    service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await
}

async fn dryer(service: &Service, kind: &str) -> String {
    let (status, body) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Sunlu dryer", "kind": kind }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    body["code"].as_str().expect("code").to_string()
}

async fn page(service: &Service, code: &str) -> Value {
    service.get(&format!("/api/filament/spools/{code}")).await
}

fn codes(run: &Value) -> Vec<String> {
    run["spools"]
        .as_array()
        .expect("spools")
        .iter()
        .map(|spool| spool["code"].as_str().expect("code").to_string())
        .collect()
}

#[tokio::test]
async fn standalone_keeps_manual_drying_history_and_prevents_deleting_the_spool() {
    let service = support::standalone().await;
    let place = dryer(&service, "dryer").await;
    let code = spool(&service).await;
    let path = format!("/api/filament/spools/{code}");
    let run = json!({
        "place": place, "spools": [code], "temperature_celsius": 50, "hours": 8,
        "started_at": "2025-01-02T12:00:00Z",
    });
    let (status, recorded) = service.post("/api/filament/drying", run).await;
    assert_eq!(status, 201, "{recorded}");

    let moving = service.get(&format!("{path}/deleting")).await;
    assert_eq!(moving["prints"], 0);
    assert_eq!(moving["drying_runs"], 1);
    assert_eq!(service.send(Method::DELETE, &path, None).await.0, 409);
    let spool = page(&service, &code).await;
    let saved = &spool["drying"][0];
    assert_eq!(saved["id"], recorded["id"]);
    assert_eq!(saved["from_ams"], false);
    assert_eq!(saved["place"]["code"], place);
    assert_eq!(codes(saved), [code]);
    assert_eq!(spool["prints"], json!([]));
    let dryer = service.get(&format!("/api/filament/places/{place}")).await;
    assert_eq!(dryer["place"]["last_dried"], "2025-01-02T12:00:00Z");
}

#[tokio::test]
async fn a_run_in_a_dryer_shows_on_each_spool_and_the_dryer_without_moving_them() {
    let service = service().await;
    let place = dryer(&service, "dryer").await;
    let first = spool(&service).await;
    let second = spool(&service).await;

    let (status, body) = service
        .post(
            "/api/filament/drying",
            json!({
                "place": place,
                "spools": [second, first, first],
                "temperature_celsius": 50,
                "hours": 8,
                "started_at": "2026-12-08T14:00:00Z",
                "notes": "  Lid cracked open  ",
            }),
        )
        .await;

    assert_eq!(status, 201, "{body}");
    for code in [&first, &second] {
        let spool = page(&service, code).await;
        let run = &spool["drying"][0];
        assert_eq!(run["place"]["name"], "Sunlu dryer");
        assert_eq!(run["temperature_celsius"], 50);
        assert_eq!(run["hours"], 8.0);
        assert_eq!(run["started_at"], "2026-12-08T14:00:00Z");
        assert_eq!(run["notes"], "Lid cracked open");
        assert_eq!(codes(run), [first.clone(), second.clone()]);
        assert!(spool["place"].is_null(), "recording drying moved {code}");
    }
    // Record drying suggests from the catalog's drying for each spool's filament.
    let catalog = service
        .get("/api/filament/catalog/filaments/bambu-pla-basic")
        .await;
    let suggested = &page(&service, &first).await["filament"]["drying"];
    assert_eq!(suggested["hours"], 8.0);
    assert_eq!(*suggested, catalog["filament"]["drying"]);
    let places = service.get("/api/filament/places").await;
    let card = places["places"]
        .as_array()
        .expect("places")
        .iter()
        .find(|card| card["code"] == place.as_str())
        .expect("the dryer's card");
    assert_eq!(card["last_dried"], "2026-12-08T14:00:00Z");
    let one = service.get(&format!("/api/filament/places/{place}")).await;
    assert_eq!(one["place"]["last_dried"], "2026-12-08T14:00:00Z");
}

#[tokio::test]
async fn a_run_somewhere_else_names_no_place_and_runs_list_newest_first() {
    let service = service().await;
    let code = spool(&service).await;
    let run = |started: &str| {
        json!({
            "place": null,
            "spools": [code],
            "temperature_celsius": 65,
            "hours": 4.5,
            "started_at": started,
        })
    };

    let (older, _) = service
        .post("/api/filament/drying", run("2026-12-02T09:00:00Z"))
        .await;
    let (newer, _) = service
        .post("/api/filament/drying", run("2026-12-09T09:00:00Z"))
        .await;

    assert_eq!((older, newer), (201, 201));
    let runs = page(&service, &code).await["drying"].clone();
    let started: Vec<&str> = runs
        .as_array()
        .expect("runs")
        .iter()
        .map(|run| run["started_at"].as_str().expect("started"))
        .collect();
    assert_eq!(started, ["2026-12-09T09:00:00Z", "2026-12-02T09:00:00Z"]);
    assert!(runs[0]["place"].is_null());
    assert!(runs[0]["notes"].is_null());
    assert_eq!(runs[0]["hours"], 4.5);
}

#[tokio::test]
async fn a_run_is_corrected_in_place_and_an_unknown_one_is_not_found() {
    let service = service().await;
    let code = spool(&service).await;
    let (_, body) = service
        .post(
            "/api/filament/drying",
            json!({
                "spools": [code],
                "temperature_celsius": 80,
                "hours": 6,
                "started_at": "2026-12-08T14:00:00Z",
            }),
        )
        .await;
    let id = body["id"].as_str().expect("id");
    let recorded = page(&service, &code).await["drying"][0]["updated_at"].clone();
    let recorded: DateTime<Utc> = serde_json::from_value(recorded).expect("updated_at");

    let (status, _) = service
        .send(
            Method::PATCH,
            &format!("/api/filament/drying/{id}"),
            Some(json!({ "temperature_celsius": 50, "hours": 7, "started_at": "2026-12-08T13:00:00Z" })),
        )
        .await;

    assert_eq!(status, 204);
    let run = &page(&service, &code).await["drying"][0];
    assert_eq!(
        (
            &run["temperature_celsius"],
            &run["hours"],
            &run["started_at"]
        ),
        (&json!(50), &json!(7.0), &json!("2026-12-08T13:00:00Z"))
    );
    // A correction adds no run and no history, so the page orders its reads by this.
    let corrected: DateTime<Utc> =
        serde_json::from_value(run["updated_at"].clone()).expect("updated_at");
    assert!(corrected > recorded, "{corrected} is not after {recorded}");
    let (missing, _) = service
        .send(
            Method::PATCH,
            "/api/filament/drying/00000000-0000-4000-8000-000000000000",
            Some(json!({ "temperature_celsius": 50, "hours": 7, "started_at": "2026-12-08T13:00:00Z" })),
        )
        .await;
    assert_eq!(missing, 404);
}

#[tokio::test]
async fn a_run_is_refused_for_no_spools_a_used_up_spool_a_shelf_or_impossible_values() {
    let service = service().await;
    let code = spool(&service).await;
    let used = spool(&service).await;
    let (status, body) = service
        .post(&format!("/api/filament/spools/{used}/used-up"), json!({}))
        .await;
    assert_eq!(status, 200, "{body}");
    let shelf = dryer(&service, "shelf").await;
    let run = |change: Value| {
        let mut form = json!({
            "spools": [code],
            "temperature_celsius": 50,
            "hours": 8,
            "started_at": "2026-12-08T14:00:00Z",
        });
        for (key, value) in change.as_object().expect("change") {
            form[key] = value.clone();
        }
        form
    };

    for (change, expected) in [
        (json!({ "spools": [] }), 422),
        (json!({ "spools": [used] }), 422),
        (json!({ "spools": ["00000"] }), 404),
        (json!({ "place": shelf }), 422),
        (json!({ "place": "OOO" }), 404),
        (json!({ "temperature_celsius": 0 }), 422),
        (json!({ "hours": 0 }), 422),
        (json!({ "started_at": "2999-01-01T00:00:00Z" }), 422),
    ] {
        let (status, body) = service
            .post("/api/filament/drying", run(change.clone()))
            .await;
        assert_eq!(status, expected, "{change} → {body}");
    }
    let (_, refused) = service
        .post("/api/filament/drying", run(json!({ "spools": [used] })))
        .await;
    assert_eq!(
        refused["error"],
        format!("Spool {used} (Bambu Lab PLA Basic Red) is used up, so it can't be dried.")
    );
    assert_eq!(page(&service, &code).await["drying"], json!([]));
}
