//! Home Assistant settings through the workshop API, with native Machines stores and a fake endpoint.
#[path = "common/mod.rs"]
mod anonymous;
use anonymous::equipment as common;
mod passkey_support;
#[path = "home_assistant/power_control.rs"]
mod power_control;
#[path = "home_assistant/saved_connection.rs"]
mod saved_connection;
#[cfg(unix)]
#[path = "home_assistant/startup.rs"]
mod startup;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::WebSocketUpgrade;
use axum::extract::ws::{Message, WebSocket};
use axum::routing::get;
use printer_service::database::{Pool, Transaction};
use reqwest::{Client, Response, StatusCode};
use sea_query::{Expr, ExprTrait, LockType, Query};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use uuid::Uuid;

const SETTINGS: &str = "/api/settings/home-assistant";
const POWER: &str = "/api/settings/home-assistant/power";
const READINGS: &str = "/api/home-assistant/power/readings";
const TOKEN: &str = "test-home-assistant-token";
const ROTATED_TOKEN: &str = "rotated-test-home-assistant-token";

#[tokio::test]
async fn validates_and_saves_a_connection_without_returning_the_token() {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let settings = format!("{}{SETTINGS}", app.url);
    let ha = home_assistant().await;
    let http = common::client();

    let empty = http
        .get(format!("{settings}/devices"))
        .send()
        .await
        .unwrap();
    assert_eq!(empty.status(), StatusCode::CONFLICT);
    assert_eq!(
        http.get(&settings)
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap(),
        json!({"url": null, "token_saved": false})
    );
    let input = json!({"url": format!(" {ha}/ "), "token": TOKEN});
    let test_url = format!("{settings}/test");
    assert_eq!(
        http.post(&test_url)
            .json(&input)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        http.get(&settings)
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap(),
        json!({"url": null, "token_saved": false})
    );
    let saved = http.put(&settings).json(&input).send().await.unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    let saved = saved.json::<Value>().await.unwrap();
    assert_eq!(saved["url"], ha);
    assert_eq!(saved["token_saved"], true);
    let revision: Uuid = serde_json::from_value(saved["revision"].clone()).unwrap();
    assert!(!revision.is_nil());
    assert_eq!(
        read_json(&http, &settings).await["revision"],
        json!(revision)
    );
    assert_eq!(saved["status"]["state"], "connected");
    assert!(saved.get("token").is_none());
    let restarted = common::serve(&db).await;
    let saved_test = format!("{}{SETTINGS}/test", restarted.url);
    assert_eq!(
        http.post(saved_test)
            .json(&json!({"url": ha}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn rejected_replacement_does_not_overwrite_or_retarget_a_saved_token() {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let settings = format!("{}{SETTINGS}", app.url);
    let ha = home_assistant().await;
    let http = common::client();
    let good = http
        .put(&settings)
        .json(&json!({"url": ha, "token": TOKEN}))
        .send()
        .await
        .unwrap();
    assert_eq!(good.status(), StatusCode::OK);

    let wrong = http
        .put(&settings)
        .json(&json!({"url": ha, "token": "wrong"}))
        .send()
        .await
        .unwrap();
    assert_eq!(wrong.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let other = home_assistant().await;
    let changed = http
        .put(&settings)
        .json(&json!({"url": other}))
        .send()
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::CONFLICT);
    let checked = http
        .post(format!("{settings}/test"))
        .json(&json!({"url": ha}))
        .send()
        .await
        .unwrap();
    assert_eq!(checked.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn tokenless_save_conflicts_if_the_saved_token_rotates_during_authentication() {
    let ha = start_home_assistant().await;
    assert_authentication_race(
        &ha,
        &[(&ha.url, ROTATED_TOKEN)],
        (reqwest::Method::PUT, None),
        true,
        AuthReply::Accept,
        StatusCode::CONFLICT,
    )
    .await;
}

#[tokio::test]
async fn tokenless_save_conflicts_if_the_saved_address_changes_during_authentication() {
    let ha = start_home_assistant().await;
    let other = home_assistant().await;
    assert_authentication_race(
        &ha,
        &[(&other, TOKEN)],
        (reqwest::Method::PUT, None),
        true,
        AuthReply::Accept,
        StatusCode::CONFLICT,
    )
    .await;
}

#[tokio::test]
async fn tokenless_test_conflicts_if_the_saved_token_rotates_during_authentication() {
    let ha = start_home_assistant().await;
    assert_authentication_race(
        &ha,
        &[(&ha.url, ROTATED_TOKEN)],
        (reqwest::Method::POST, None),
        true,
        AuthReply::Accept,
        StatusCode::CONFLICT,
    )
    .await;
}

#[tokio::test]
async fn tokenless_test_conflicts_if_an_identical_save_replaces_the_revision() {
    let ha = start_home_assistant().await;
    assert_authentication_race(
        &ha,
        &[(&ha.url, TOKEN)],
        (reqwest::Method::POST, None),
        true,
        AuthReply::Reject,
        StatusCode::CONFLICT,
    )
    .await;
}

#[tokio::test]
async fn tokenless_test_conflicts_if_the_saved_address_changes_during_authentication() {
    let ha = start_home_assistant().await;
    let other = home_assistant().await;
    assert_authentication_race(
        &ha,
        &[(&other, TOKEN)],
        (reqwest::Method::POST, None),
        true,
        AuthReply::Accept,
        StatusCode::CONFLICT,
    )
    .await;
}

#[tokio::test]
async fn explicit_draft_test_is_independent_of_a_saved_address_change() {
    let ha = start_home_assistant().await;
    let other = home_assistant().await;
    assert_authentication_race(
        &ha,
        &[(&other, TOKEN)],
        (reqwest::Method::POST, Some(TOKEN)),
        true,
        AuthReply::Accept,
        StatusCode::NO_CONTENT,
    )
    .await;
}

#[tokio::test]
async fn tokenless_save_prefers_a_conflict_when_a_rotated_token_is_rejected() {
    let ha = start_home_assistant().await;
    assert_authentication_race(
        &ha,
        &[(&ha.url, ROTATED_TOKEN)],
        (reqwest::Method::PUT, None),
        true,
        AuthReply::Reject,
        StatusCode::CONFLICT,
    )
    .await;
}

#[tokio::test]
async fn tokenless_test_prefers_a_conflict_when_a_rotated_token_is_rejected() {
    let ha = start_home_assistant().await;
    assert_authentication_race(
        &ha,
        &[(&ha.url, ROTATED_TOKEN)],
        (reqwest::Method::POST, None),
        true,
        AuthReply::Reject,
        StatusCode::CONFLICT,
    )
    .await;
}

#[tokio::test]
async fn tokenless_test_returns_the_auth_error_when_the_saved_connection_is_unchanged() {
    let ha = start_home_assistant().await;
    assert_authentication_race(
        &ha,
        &[],
        (reqwest::Method::POST, None),
        true,
        AuthReply::Reject,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
}

#[tokio::test]
async fn tokenless_save_returns_the_auth_error_when_the_saved_connection_is_unchanged() {
    let ha = start_home_assistant().await;
    assert_authentication_race(
        &ha,
        &[],
        (reqwest::Method::PUT, None),
        true,
        AuthReply::Reject,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
}

#[tokio::test]
async fn tokenless_save_conflicts_after_switching_away_and_back_during_authentication() {
    let ha = start_home_assistant().await;
    let other = home_assistant().await;
    assert_authentication_race(
        &ha,
        &[(&other, TOKEN), (&ha.url, TOKEN)],
        (reqwest::Method::PUT, None),
        true,
        AuthReply::Reject,
        StatusCode::CONFLICT,
    )
    .await;
}

#[tokio::test]
async fn rejected_explicit_draft_test_is_independent_of_a_saved_token_rotation() {
    let ha = start_home_assistant().await;
    assert_authentication_race(
        &ha,
        &[(&ha.url, ROTATED_TOKEN)],
        (reqwest::Method::POST, Some(TOKEN)),
        true,
        AuthReply::Reject,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
}

#[tokio::test]
async fn explicit_initial_save_cannot_overwrite_a_faster_initial_save() {
    let ha = start_home_assistant().await;
    let other = home_assistant().await;
    assert_authentication_race(
        &ha,
        &[(&other, ROTATED_TOKEN)],
        (reqwest::Method::PUT, Some(TOKEN)),
        false,
        AuthReply::Accept,
        StatusCode::CONFLICT,
    )
    .await;
}

#[tokio::test]
async fn explicit_save_cannot_overwrite_an_acknowledged_token_rotation() {
    let ha = start_home_assistant().await;
    assert_authentication_race(
        &ha,
        &[(&ha.url, ROTATED_TOKEN)],
        (reqwest::Method::PUT, Some(TOKEN)),
        true,
        AuthReply::Accept,
        StatusCode::CONFLICT,
    )
    .await;
}

#[tokio::test]
async fn explicit_rotation_cannot_overwrite_an_acknowledged_save_of_identical_settings() {
    let ha = start_home_assistant().await;
    assert_authentication_race(
        &ha,
        &[(&ha.url, TOKEN)],
        (reqwest::Method::PUT, Some(ROTATED_TOKEN)),
        true,
        AuthReply::Accept,
        StatusCode::CONFLICT,
    )
    .await;
}

#[tokio::test]
async fn tokenless_reuse_of_an_already_replaced_address_conflicts_instead_of_validating_a_draft() {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let settings = format!("{}{SETTINGS}", app.url);
    let old = home_assistant().await;
    let replacement = home_assistant().await;
    let http = common::client();
    let test = format!("{settings}/test");
    let missing_token = http
        .post(&test)
        .json(&json!({"url": old}))
        .send()
        .await
        .unwrap();
    assert_eq!(missing_token.status(), StatusCode::UNPROCESSABLE_ENTITY);
    for url in [&old, &replacement] {
        let saved = http
            .put(&settings)
            .json(&json!({"url": url, "token": TOKEN}))
            .send()
            .await
            .unwrap();
        assert_eq!(saved.status(), StatusCode::OK);
    }

    for (method, endpoint) in [
        (reqwest::Method::POST, &test),
        (reqwest::Method::PUT, &settings),
    ] {
        let stale = http
            .request(method, endpoint)
            .json(&json!({"url": old}))
            .send()
            .await
            .unwrap();
        assert_connection_changed(stale).await;
    }
}

async fn assert_authentication_race(
    ha: &FakeHomeAssistant,
    replacements: &[(&str, &str)],
    (method, draft_token): (reqwest::Method, Option<&str>),
    initially_saved: bool,
    auth_reply: AuthReply,
    expected: StatusCode,
) {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    if initially_saved {
        save_connection(&http, &settings, &ha.url, TOKEN).await;
    }

    let (requested, resume) = ha.auth_pause.arm();
    let endpoint = if method == reqwest::Method::POST {
        format!("{settings}/test")
    } else {
        settings.clone()
    };
    let pending = http
        .request(method, endpoint)
        .json(&json!({"url": ha.url, "token": draft_token}))
        .timeout(Duration::from_secs(10))
        .send();
    tokio::pin!(pending);
    tokio::select! {
        signal = requested => signal.unwrap(),
        result = &mut pending => panic!("request returned {:?} before authentication", result),
    }

    for (url, token) in replacements {
        save_connection(&http, &settings, url, token).await;
    }
    resume.send(auth_reply).unwrap();
    assert_authentication_result(pending.await.unwrap(), expected).await;

    if let Some(&(url, token)) = replacements.last() {
        assert_saved_credentials(&db.host_pool, url, token).await;
        assert_eq!(
            read_json(&http, &settings).await["status"]["state"],
            "connected"
        );
    } else {
        assert_saved_credentials(&db.host_pool, &ha.url, TOKEN).await;
    }
}

async fn assert_saved_credentials(pool: &sqlx::PgPool, expected_url: &str, expected_token: &str) {
    let (url, token): (String, String) =
        sqlx::query_as("select url, access_token from home_assistant_connection")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(url, expected_url);
    assert!(
        token == expected_token,
        "the acknowledged token should remain saved"
    );
}

async fn assert_authentication_result(response: Response, expected: StatusCode) {
    assert_eq!(response.status(), expected);
    match expected {
        StatusCode::CONFLICT => assert_connection_changed(response).await,
        StatusCode::UNPROCESSABLE_ENTITY => assert_eq!(
            response.json::<Value>().await.unwrap(),
            json!({"error": "Home Assistant rejected the access token."})
        ),
        _ => {}
    }
}

async fn save_connection(http: &Client, settings: &str, url: &str, token: &str) {
    let saved = http
        .put(settings)
        .json(&json!({"url": url, "token": token}))
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .expect("saving must not wait for a different request's authentication");
    assert_eq!(saved.status(), StatusCode::OK);
}

async fn assert_connection_changed(response: Response) {
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["code"], "home_assistant_connection_changed");
    assert_eq!(
        body["error"],
        "The saved Home Assistant connection changed. Reload settings and try again."
    );
}

#[tokio::test]
async fn discovers_compatible_entities_grouped_by_device_with_area_and_current_values() {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    let ha = home_assistant().await;
    let saved = http
        .put(&settings)
        .json(&json!({
            "url": ha, "token": TOKEN
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(saved.status(), StatusCode::OK);

    let response = http
        .get(format!("{settings}/devices"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let discovery: Value = response.json().await.unwrap();
    assert_eq!(
        discovery,
        json!({"source": ha, "source_id": discovery_source_id(&discovery), "devices": [
            {"id": "meter", "name": "Printer meter", "area": null, "entities": [
                {"id": "sensor.total", "name": "Energy", "kind": "energy", "state": "12.5", "unit": "kWh"},
                {"id": "sensor.watts", "name": "Power", "kind": "power", "state": "0", "unit": "W"},
                {"id": "switch.printer_plug", "name": "Switch", "kind": "plug_state", "state": "off", "unit": null}
            ]},
            {"id": "weather", "name": "Shelf monitor", "area": "Workshop", "entities": [
                {"id": "sensor.shelf_rh", "name": "Humidity", "kind": "humidity", "state": "41", "unit": "%"},
                {"id": "sensor.shelf_temp", "name": "Temperature", "kind": "temperature", "state": "unavailable", "unit": "°C"}
            ]}
        ]})
    );
}

#[tokio::test]
async fn climate_readings_answer_only_for_requested_temperature_and_humidity() {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let ha = home_assistant().await;
    let http = common::client();
    let settings = format!("{}{SETTINGS}", app.url);
    save_connection(&http, &settings, &ha, TOKEN).await;
    let discovery = read_json(&http, &format!("{settings}/devices")).await;

    let response = http
        .post(format!("{}/api/home-assistant/climate/readings", app.url))
        .json(&json!({"entities": ["sensor.shelf_rh", "sensor.watts", "sensor.missing"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"source": ha, "source_id": discovery_source_id(&discovery), "readings": {
            "sensor.shelf_rh": {"kind": "humidity", "state": "41", "unit": "%"}
        }})
    );
}

#[tokio::test]
async fn climate_source_survives_token_rotation_but_not_return_to_an_address() {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let first = home_assistant().await;
    let other = home_assistant().await;
    let http = common::client();
    let settings = format!("{}{SETTINGS}", app.url);
    let devices = format!("{settings}/devices");

    save_connection(&http, &settings, &first, TOKEN).await;
    let original = read_json(&http, &devices).await;
    let original_id = discovery_source_id(&original);

    save_connection(&http, &settings, &first, ROTATED_TOKEN).await;
    assert_eq!(
        discovery_source_id(&read_json(&http, &devices).await),
        original_id
    );

    save_connection(&http, &settings, &other, TOKEN).await;
    let other_id = discovery_source_id(&read_json(&http, &devices).await);
    assert_ne!(other_id, original_id);

    save_connection(&http, &settings, &first, ROTATED_TOKEN).await;
    let returned = read_json(&http, &devices).await;
    let returned_id = discovery_source_id(&returned);
    assert_eq!(returned["source"], first);
    assert_ne!(returned_id, original_id);
    assert_ne!(returned_id, other_id);

    let response = http
        .post(format!("{}/api/home-assistant/climate/readings", app.url))
        .json(&json!({"entities": ["sensor.shelf_rh"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"source": first, "source_id": returned_id, "readings": {
            "sensor.shelf_rh": {"kind": "humidity", "state": "41", "unit": "%"}
        }})
    );
}

fn discovery_source_id(discovery: &Value) -> Uuid {
    serde_json::from_value(discovery["source_id"].clone()).expect("discovery source ID")
}

#[tokio::test]
async fn discovery_and_connection_settings_require_a_session_when_sign_in_is_enabled() {
    let db = common::database().await;
    let app = anonymous::serve(&db).await;
    sqlx::query("update sign_in_policy set required = true")
        .execute(&db.host_pool)
        .await
        .unwrap();
    for path in [SETTINGS, &format!("{SETTINGS}/devices"), POWER, READINGS] {
        let response = common::client()
            .get(format!("{}{path}", app.url))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let response = common::client()
        .delete(format!("{}{SETTINGS}", app.url))
        .query(&[("revision", Uuid::new_v4())])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_non_home_assistant_endpoint_does_not_become_a_saved_connection() {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    let response = http
        .put(&settings)
        .json(&json!({"url": app.url, "token": TOKEN}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        http.get(&settings)
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap(),
        json!({"url": null, "token_saved": false})
    );
}

#[tokio::test]
async fn power_is_unconfigured_until_a_home_assistant_connection_is_saved() {
    let db = common::database().await;
    let printer_id = printer(&db.pool).await;
    let app = common::serve(&db).await;
    let http = common::client();
    let rejected = http
        .put(format!("{}{POWER}/{printer_id}", app.url))
        .json(&json!({
            "source": "https://home-assistant.example", "device_id": "meter",
            "entities": {"power": "sensor.watts"}
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::CONFLICT);
    assert_eq!(
        read_json(&http, &format!("{}{READINGS}", app.url)).await,
        json!({"readings": []})
    );
}

#[tokio::test]
async fn power_binding_rejects_a_stale_source_before_discovery() {
    let workshop = PowerWorkshop::start().await;
    let settings = format!("{}{SETTINGS}", workshop.app.url);
    let discovery = read_json(&workshop.http, &format!("{settings}/devices")).await;
    let other = start_home_assistant().await; // Same IDs at a different address.
    let updated = workshop
        .http
        .put(&settings)
        .json(&json!({"url": other.url, "token": TOKEN}))
        .send()
        .await
        .unwrap();
    assert_eq!(updated.status(), StatusCode::OK);

    let rejected = workshop
        .http
        .put(workshop.binding(workshop.printer))
        .json(&json!({
            "source": discovery["source"], "device_id": "meter",
            "entities": {"power": "sensor.watts"}
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::CONFLICT);
    let conflict: Value = rejected.json().await.unwrap();
    assert_eq!(conflict["code"], "home_assistant_source_changed");
    assert_eq!(other.state_reads.load(Ordering::Relaxed), 0);
    assert_eq!(workshop.bindings().await, json!({"bindings": []}));
}

#[tokio::test]
async fn power_binding_requires_a_source() {
    let workshop = PowerWorkshop::start().await;
    let rejected = workshop
        .http
        .put(workshop.binding(workshop.printer))
        .json(&json!({"device_id": "meter", "entities": {"power": "sensor.watts"}}))
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(workshop.ha.state_reads.load(Ordering::Relaxed), 0);
    assert_eq!(workshop.bindings().await, json!({"bindings": []}));
}

#[tokio::test]
async fn saves_one_binding_per_printer_using_the_registry_device_name() {
    let workshop = PowerWorkshop::start().await;
    let url = workshop.binding(workshop.printer);
    let saved = workshop
        .http
        .put(&url)
        .json(&json!({
            "source": workshop.ha.url,
            "device_id": "meter", "device_name": "Untrusted name",
            "entities": {"plug_state": "switch.printer_plug", "power": "sensor.watts"}
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    let saved: Value = saved.json().await.unwrap();
    let revision = saved["revision"].as_str().expect("binding revision");
    assert_eq!(
        saved,
        json!({"printer_id": workshop.printer, "revision": revision, "device_id": "meter",
               "device_name": "Printer meter",
               "entities": {"plug_state": "switch.printer_plug", "power": "sensor.watts"}})
    );
    let edited = workshop
        .put(&url, "meter", json!({"energy": "sensor.total"}))
        .await;
    assert_eq!(edited.status(), StatusCode::OK);
    let edited: Value = edited.json().await.unwrap();
    let revision = edited["revision"].as_str().expect("binding revision");
    let restarted = common::serve(&workshop.db).await;
    assert_eq!(
        read_json(&workshop.http, &format!("{}{POWER}", restarted.url)).await,
        json!({"bindings": [{"printer_id": workshop.printer, "revision": revision, "device_id": "meter",
                            "device_name": "Printer meter", "entities": {"energy": "sensor.total"}}]})
    );
}

#[tokio::test]
async fn requires_at_least_one_entity_and_checks_each_slots_device_and_kind() {
    let workshop = PowerWorkshop::start().await;
    let url = workshop.binding(workshop.printer);
    workshop.ha.add_other_outlet();
    for (device, entities) in [
        ("meter", json!({})),
        ("missing", json!({"power": "sensor.watts"})),
        ("meter", json!({"power": "sensor.total"})),
        (
            "meter",
            json!({"plug_state": "switch.other_plug", "power": "sensor.watts"}),
        ),
        ("meter", json!({"energy": "sensor.interval_energy"})),
        ("weather", json!({"power": "sensor.shelf_rh"})),
    ] {
        assert_eq!(
            workshop.put(&url, device, entities).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(workshop.bindings().await, json!({"bindings": []}));
    let missing = workshop.binding(Uuid::new_v4());
    assert_eq!(
        workshop
            .put(&missing, "meter", json!({"power": "sensor.watts"}))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn requires_detaching_before_switching_a_printer_to_another_device() {
    let workshop = PowerWorkshop::start().await;
    workshop.ha.add_other_outlet();
    let url = workshop.binding(workshop.printer);
    workshop.bind_meter().await;
    let change = || workshop.put(&url, "outlet", json!({"plug_state": "switch.other_plug"}));
    assert_eq!(change().await.status(), StatusCode::CONFLICT);
    let current = workshop.bindings().await["bindings"][0].clone();
    assert_eq!(current["device_id"], "meter");

    assert_eq!(
        workshop.detach(&url, &current).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(change().await.status(), StatusCode::OK);
}

#[tokio::test]
async fn guarded_power_edit_only_updates_the_matching_binding_revision() {
    let workshop = PowerWorkshop::start().await;
    workshop.ha.add_other_outlet();
    let url = workshop.binding(workshop.printer);
    workshop.bind_meter().await;
    let original = workshop.bindings().await["bindings"][0].clone();
    let revision = original["revision"].as_str().unwrap();
    let edit_url = format!("{url}?revision={revision}");

    let wrong_device = workshop
        .put(
            &edit_url,
            "outlet",
            json!({"plug_state": "switch.other_plug"}),
        )
        .await;
    assert_eq!(wrong_device.status(), StatusCode::CONFLICT);
    let save = || workshop.put(&edit_url, "meter", json!({"energy": "sensor.total"}));
    let (first, second) = tokio::join!(save(), save());
    let (saved, stale) = if first.status() == StatusCode::OK {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(saved.status(), StatusCode::OK);
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let saved: Value = saved.json().await.unwrap();
    assert_ne!(saved["revision"], original["revision"]);
    assert_eq!(saved["entities"], json!({"energy": "sensor.total"}));
    assert_eq!(workshop.bindings().await, json!({"bindings": [saved]}));
    assert_eq!(workshop.detach(&url, &saved).await, StatusCode::NO_CONTENT);
    assert_eq!(save().await.status(), StatusCode::CONFLICT);
    assert_eq!(workshop.bindings().await, json!({"bindings": []}));
}

#[tokio::test]
async fn stale_power_confirmation_cannot_remove_edited_readings() {
    let workshop = PowerWorkshop::start().await;
    let url = workshop.binding(workshop.printer);
    workshop.bind_meter().await;
    let old = workshop.bindings().await["bindings"][0].clone();
    let edited = workshop
        .put(&url, "meter", json!({"energy": "sensor.total"}))
        .await;
    assert_eq!(edited.status(), StatusCode::OK);
    let edited: Value = edited.json().await.unwrap();

    assert_eq!(workshop.detach(&url, &old).await, StatusCode::CONFLICT);
    assert_ne!(old["revision"], edited["revision"]);
    assert_eq!(workshop.bindings().await, json!({"bindings": [edited]}));
}

#[tokio::test]
async fn stale_power_confirmation_cannot_remove_an_identical_relink() {
    let workshop = PowerWorkshop::start().await;
    let url = workshop.binding(workshop.printer);
    workshop.bind_meter().await;
    let old = workshop.bindings().await["bindings"][0].clone();
    assert_eq!(workshop.detach(&url, &old).await, StatusCode::NO_CONTENT);
    workshop.bind_meter().await;

    assert_eq!(workshop.detach(&url, &old).await, StatusCode::CONFLICT);
    let current = workshop.bindings().await["bindings"][0].clone();
    assert_ne!(old["revision"], current["revision"]);
    assert_eq!(old["entities"], current["entities"]);
    assert_eq!(
        workshop.detach(&url, &current).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        workshop.detach(&url, &current).await,
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn power_detach_requires_a_valid_revision() {
    let workshop = PowerWorkshop::start().await;
    let url = workshop.binding(workshop.printer);
    workshop.bind_meter().await;
    let current = workshop.bindings().await;
    for target in [url.clone(), format!("{url}?revision=not-a-revision")] {
        let response = workshop.http.delete(target).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(workshop.bindings().await, current);
    }
}

#[tokio::test]
async fn offline_printers_share_one_entity_registry_and_state_snapshot() {
    let workshop = PowerWorkshop::start().await;
    let other_printer = printer(&workshop.db.pool).await;
    workshop.ha.add_other_outlet();
    let meter = workshop.bind_meter().await;
    let saved = workshop
        .put(
            &workshop.binding(other_printer),
            "outlet",
            json!({"plug_state": "switch.other_plug"}),
        )
        .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let outlet: Value = saved.json().await.unwrap();
    workshop.ha.commands.lock().unwrap().clear();
    workshop
        .ha
        .states
        .lock()
        .unwrap()
        .as_array_mut()
        .unwrap()
        .retain(|entry| entry["entity_id"] != "sensor.total");

    let response = workshop.readings().await;
    let rows = response["readings"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.contains(&json!({"printer_id": workshop.printer,
        "revision": meter["revision"],
        "plug_state": {"state": "off", "unit": null}, "power": {"state": "0", "unit": "W"},
        "energy": {"state": "unavailable", "unit": null}
    })));
    assert!(rows.contains(&json!({"printer_id": other_printer,
        "revision": outlet["revision"],
        "plug_state": {"state": "on", "unit": null}
    })));
    let mut commands = workshop.ha.commands.lock().unwrap().clone();
    commands.sort_unstable();
    assert_eq!(
        commands,
        ["config/entity_registry/list_for_display", "get_states"]
    );
}

#[tokio::test]
async fn power_poll_reports_a_binding_revised_in_flight_as_unavailable() {
    let workshop = PowerWorkshop::start().await;
    let edited_printer = printer(&workshop.db.pool).await;
    workshop.ha.add_other_outlet();
    let meter = workshop.bind_meter().await;
    let url = workshop.binding(edited_printer);
    let save = || workshop.put(&url, "outlet", json!({"plug_state": "switch.other_plug"}));
    let original = save().await;
    assert_eq!(original.status(), StatusCode::OK);
    let original: Value = original.json().await.unwrap();

    let (requested, resume) = workshop.ha.snapshot_pause.arm();
    let pending = workshop.readings();
    tokio::pin!(pending);
    tokio::select! {
        signal = requested => signal.unwrap(),
        result = &mut pending => panic!("poll returned {result} before reading Home Assistant"),
    }

    // Saving the same device and slots still creates a new binding revision.
    let updated = tokio::time::timeout(Duration::from_secs(5), save())
        .await
        .expect("binding can be saved while Home Assistant is holding the poll");
    assert_eq!(updated.status(), StatusCode::OK);
    let updated: Value = updated.json().await.unwrap();
    assert_ne!(updated["revision"], original["revision"]);
    resume.send(()).unwrap();

    let result = pending.await;
    let rows = result["readings"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.contains(&json!({"printer_id": workshop.printer,
        "revision": meter["revision"],
        "plug_state": {"state": "off", "unit": null},
        "power": {"state": "0", "unit": "W"},
        "energy": {"state": "12.5", "unit": "kWh"}
    })));
    assert!(rows.contains(&json!({
        "printer_id": edited_printer, "revision": updated["revision"],
        "plug_state": {"state": "unavailable", "unit": null}
    })));
    let next = workshop.readings().await;
    assert!(next["readings"].as_array().unwrap().contains(&json!({
        "printer_id": edited_printer, "revision": updated["revision"],
        "plug_state": {"state": "on", "unit": null}
    })));
}

#[tokio::test]
async fn power_poll_excludes_a_binding_detached_while_waiting_for_home_assistant() {
    let workshop = PowerWorkshop::start().await;
    let binding = workshop.bind_meter().await;

    let (requested, resume) = workshop.ha.snapshot_pause.arm();
    let pending = workshop.readings();
    tokio::pin!(pending);
    tokio::select! {
        signal = requested => signal.unwrap(),
        result = &mut pending => panic!("poll returned {result} before reading Home Assistant"),
    }

    let url = workshop.binding(workshop.printer);
    assert_eq!(
        workshop.detach(&url, &binding).await,
        StatusCode::NO_CONTENT
    );
    resume.send(()).unwrap();
    assert_eq!(pending.await, json!({"readings": []}));
}

#[tokio::test]
async fn power_readings_require_each_entity_to_still_belong_to_the_bound_device() {
    let workshop = PowerWorkshop::start().await;
    let meter = workshop.bind_meter().await;
    assert_eq!(
        workshop.readings().await,
        json!({"readings": [{"printer_id": workshop.printer,
            "revision": meter["revision"],
            "plug_state": {"state": "off", "unit": null},
            "power": {"state": "0", "unit": "W"},
            "energy": {"state": "12.5", "unit": "kWh"}
        }]})
    );

    // The states are unchanged and still compatible, but the switch was moved, the
    // power sensor now has no device, and the energy sensor is no longer listed.
    *workshop.ha.entities.lock().unwrap() = json!({"entities": [
        {"ei": "switch.printer_plug", "di": "outlet", "pl": "mqtt"},
        {"ei": "sensor.watts", "pl": "mqtt"}
    ]});
    let unavailable = json!({"state": "unavailable", "unit": null});
    assert_eq!(
        workshop.readings().await,
        json!({"readings": [{"printer_id": workshop.printer,
            "revision": meter["revision"],
            "plug_state": unavailable, "power": unavailable, "energy": unavailable
        }]})
    );
}

#[tokio::test]
async fn a_failed_entity_registry_read_does_not_report_unverified_power_readings() {
    let workshop = PowerWorkshop::start().await;
    let meter = workshop.bind_meter().await;
    *workshop.ha.entities.lock().unwrap() = Value::Null;
    let unavailable = json!({"state": "unavailable", "unit": null});
    assert_eq!(
        workshop.readings().await,
        json!({"readings": [{"printer_id": workshop.printer,
            "revision": meter["revision"],
            "plug_state": unavailable, "power": unavailable, "energy": unavailable
        }]})
    );
}

#[tokio::test]
async fn a_failed_home_assistant_read_returns_unavailable_for_each_configured_slot() {
    let workshop = PowerWorkshop::start().await;
    let meter = workshop.bind_meter().await;
    *workshop.ha.states.lock().unwrap() = Value::Null;
    let unavailable = json!({"state": "unavailable", "unit": null});
    assert_eq!(
        workshop.readings().await,
        json!({"readings": [{"printer_id": workshop.printer,
            "revision": meter["revision"],
            "plug_state": unavailable, "power": unavailable, "energy": unavailable
        }]})
    );
    let url = workshop.binding(workshop.printer);
    assert_eq!(workshop.detach(&url, &meter).await, StatusCode::NO_CONTENT);
    assert_eq!(workshop.readings().await, json!({"readings": []}));
}

#[tokio::test]
async fn home_assistant_states_without_values_do_not_carry_units_in_the_power_readout() {
    let workshop = PowerWorkshop::start().await;
    let meter = workshop.bind_meter().await;
    *workshop.ha.states.lock().unwrap() = json!([
        {"entity_id": "sensor.watts", "state": "   ", "attributes": {"device_class": "power", "unit_of_measurement": "W"}},
        {"entity_id": "sensor.total", "state": "unknown", "attributes": {"device_class": "energy", "state_class": "total_increasing", "unit_of_measurement": "kWh"}},
        {"entity_id": "switch.printer_plug", "state": "on", "attributes": {}}
    ]);
    assert_eq!(
        workshop.readings().await,
        json!({"readings": [{"printer_id": workshop.printer,
            "revision": meter["revision"],
            "plug_state": {"state": "on", "unit": null},
            "power": {"state": "unavailable", "unit": null},
            "energy": {"state": "unavailable", "unit": null}
        }]})
    );
}

#[tokio::test]
async fn refuses_to_change_the_home_assistant_address_while_power_is_bound() {
    let workshop = PowerWorkshop::start().await;
    workshop.bind_meter().await;
    let other = start_home_assistant().await;
    let settings = format!("{}{SETTINGS}", workshop.app.url);
    let new_connection = || {
        workshop
            .http
            .put(&settings)
            .json(&json!({"url": other.url, "token": TOKEN}))
    };
    assert_eq!(
        new_connection().send().await.unwrap().status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        workshop.readings().await["readings"][0]["power"]["state"],
        "0"
    );
    assert_eq!(other.state_reads.load(Ordering::Relaxed), 0);
    let saved = read_json(&workshop.http, &settings).await;
    assert_eq!(saved["url"], workshop.ha.url);
    assert_eq!(saved["token_saved"], true);
    assert_eq!(
        workshop
            .http
            .put(&settings)
            .json(&json!({"url": workshop.ha.url}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    let url = workshop.binding(workshop.printer);
    let current = workshop.bindings().await["bindings"][0].clone();
    for _ in 0..2 {
        assert_eq!(
            workshop.detach(&url, &current).await,
            StatusCode::NO_CONTENT
        );
    }
    assert_eq!(
        new_connection().send().await.unwrap().status(),
        StatusCode::OK
    );
    assert_eq!(workshop.bindings().await, json!({"bindings": []}));
    assert_eq!(workshop.readings().await, json!({"readings": []}));
    assert_eq!(other.state_reads.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn rejects_a_binding_if_the_source_changes_away_and_back_during_discovery() {
    let workshop = PowerWorkshop::start().await;
    let other = start_home_assistant().await; // Same IDs at a different address.
    let (requested, resume) = workshop.ha.snapshot_pause.arm();
    let url = workshop.binding(workshop.printer);
    let pending = workshop.put(&url, "meter", json!({"power": "sensor.watts"}));
    tokio::pin!(pending);
    tokio::select! {
        signal = requested => signal.unwrap(),
        result = &mut pending => panic!("binding returned {} before discovery", result.status()),
    }

    let settings = format!("{}{SETTINGS}", workshop.app.url);
    save_connection(&workshop.http, &settings, &other.url, TOKEN).await;
    save_connection(&workshop.http, &settings, &workshop.ha.url, TOKEN).await;
    resume.send(()).unwrap();
    assert_eq!(pending.await.status(), StatusCode::CONFLICT);
    assert_eq!(workshop.bindings().await, json!({"bindings": []}));
    assert_eq!(workshop.readings().await, json!({"readings": []}));
    assert_eq!(other.state_reads.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn replacing_the_source_waits_for_a_fenced_binding_then_refuses_the_change() {
    let workshop = PowerWorkshop::start().await;
    let (printer_lock, blocker) =
        hold_machines_write(&workshop.db.pool, "printers", "id", workshop.printer).await;
    let binding_url = workshop.binding(workshop.printer);
    let bind = workshop.put(&binding_url, "meter", json!({"power": "sensor.watts"}));
    tokio::pin!(bind);
    tokio::select! {
        result = &mut bind => panic!("binding did not wait on its printer: {result:?}"),
        () = wait_for_power_fence(&workshop.db, blocker) => {}
    }

    let replacement = home_assistant().await;
    let settings = format!("{}{SETTINGS}", workshop.app.url);
    let replace = workshop
        .http
        .put(&settings)
        .json(&json!({"url": replacement, "token": TOKEN}))
        .send();
    tokio::pin!(replace);
    tokio::select! {
        result = &mut replace => panic!("replacement did not wait on the held source: {result:?}"),
        () = wait_for_pg_lock(&workshop.db.host_pool, None, "transactionid") => {}
    }
    printer_lock.rollback().await.unwrap();

    let (bound, replaced) = tokio::join!(bind, replace);
    assert_eq!(bound.status(), StatusCode::OK);
    assert_eq!(replaced.unwrap().status(), StatusCode::CONFLICT);
    assert_eq!(
        read_json(&workshop.http, &settings).await["url"],
        workshop.ha.url
    );
}

#[tokio::test]
async fn a_power_poll_does_not_return_a_snapshot_from_before_token_rotation() {
    let workshop = PowerWorkshop::start().await;
    workshop.bind_meter().await;
    let (previous_poll, resume) = workshop.ha.snapshot_pause.arm();
    let poll = workshop.readings();
    tokio::pin!(poll);
    tokio::select! {
        signal = previous_poll => signal.unwrap(),
        result = &mut poll => panic!("power poll did not wait on its snapshot: {result:?}"),
    }

    let settings = format!("{}{SETTINGS}", workshop.app.url);
    save_connection(&workshop.http, &settings, &workshop.ha.url, ROTATED_TOKEN).await;
    resume.send(()).unwrap();

    assert_eq!(
        poll.await["readings"][0]["power"],
        json!({"state": "unavailable", "unit": null})
    );
    assert_eq!(
        workshop.readings().await["readings"][0]["power"],
        json!({"state": "0", "unit": "W"})
    );
}

#[tokio::test]
async fn power_readings_fail_closed_when_host_cannot_recheck_the_polled_source() {
    let workshop = PowerWorkshop::start().await;
    workshop.bind_meter().await;
    let (requested, resume) = workshop.ha.snapshot_pause.arm();
    let poll = workshop
        .http
        .get(format!("{}{READINGS}", workshop.app.url))
        .send();
    tokio::pin!(poll);
    tokio::select! {
        signal = requested => signal.unwrap(),
        result = &mut poll => panic!("power poll returned before the snapshot: {result:?}"),
    }
    sqlx::query("alter table home_assistant_connection rename to unavailable_source")
        .execute(&workshop.db.host_pool)
        .await
        .unwrap();
    resume.send(()).unwrap();
    assert_eq!(
        poll.await.unwrap().status(),
        StatusCode::SERVICE_UNAVAILABLE
    );

    sqlx::query("alter table unavailable_source rename to home_assistant_connection")
        .execute(&workshop.db.host_pool)
        .await
        .unwrap();
    assert_eq!(
        workshop.readings().await["readings"][0]["power"],
        json!({"state": "0", "unit": "W"})
    );
}

#[tokio::test]
async fn removing_a_printer_cleans_up_its_power_binding() {
    let workshop = PowerWorkshop::start().await;
    workshop.bind_meter().await;
    let printer = format!("{}/api/printers/{}", workshop.app.url, workshop.printer);
    assert_eq!(
        workshop.http.delete(printer).send().await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(workshop.bindings().await, json!({"bindings": []}));
    assert_eq!(workshop.readings().await, json!({"readings": []}));
}

struct PowerWorkshop {
    app: common::App,
    db: common::Database,
    ha: FakeHomeAssistant,
    http: Client,
    printer: Uuid,
}

impl PowerWorkshop {
    async fn start() -> Self {
        let db = common::database().await;
        let printer = printer(&db.pool).await;
        let app = common::serve(&db).await;
        let ha = start_home_assistant().await;
        let http = common::client();
        let saved = http
            .put(format!("{}{SETTINGS}", app.url))
            .json(&json!({"url": ha.url, "token": TOKEN}))
            .send()
            .await
            .unwrap();
        assert_eq!(saved.status(), StatusCode::OK);
        Self {
            app,
            db,
            ha,
            http,
            printer,
        }
    }

    fn binding(&self, printer: Uuid) -> String {
        format!("{}{POWER}/{printer}", self.app.url)
    }

    async fn put(&self, url: &str, device: &str, entities: Value) -> Response {
        self.http
            .put(url)
            .json(&json!({"source": self.ha.url, "device_id": device, "entities": entities}))
            .send()
            .await
            .unwrap()
    }

    async fn bind_meter(&self) -> Value {
        let saved = self.put(&self.binding(self.printer), "meter", json!({
            "plug_state": "switch.printer_plug", "power": "sensor.watts", "energy": "sensor.total"
        })).await;
        assert_eq!(saved.status(), StatusCode::OK);
        saved.json().await.unwrap()
    }

    async fn bindings(&self) -> Value {
        read_json(&self.http, &format!("{}{POWER}", self.app.url)).await
    }

    async fn detach(&self, url: &str, binding: &Value) -> StatusCode {
        let revision = binding["revision"].as_str().expect("binding revision");
        self.http
            .delete(url)
            .query(&[("revision", revision)])
            .send()
            .await
            .unwrap()
            .status()
    }

    async fn readings(&self) -> Value {
        read_json(&self.http, &format!("{}{READINGS}", self.app.url)).await
    }
}

async fn printer(pool: &Pool) -> Uuid {
    let id = Uuid::new_v4();
    crate::machines_sql!(
        pool,
        sqlx::query(
            "insert into printers (id, name, address)
             values ($1, 'Offline printer', 'http://127.0.0.1:1')"
        )
        .bind(id),
        execute
    )
    .unwrap();
    id
}

async fn read_json(http: &Client, url: &str) -> Value {
    let response = http.get(url).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

async fn hold_machines_write(
    pool: &Pool,
    table: &'static str,
    column: &'static str,
    id: Uuid,
) -> (Transaction<'static>, Option<i32>) {
    let mut gate = pool.begin().await.unwrap();
    // PostgreSQL needs a row lock; SQLite's transaction already reserves the writer slot.
    let blocker = if pool.postgres().is_some() {
        let lock = Query::select()
            .expr(Expr::cust("pg_backend_pid()"))
            .from(table)
            .and_where(Expr::col(column).eq(id))
            .lock(LockType::Update)
            .take();
        Some(printer_service::query_tx!(&mut gate, lock, query_scalar_with, fetch_one).unwrap())
    } else {
        None
    };
    (gate, blocker)
}

async fn wait_for_power_fence(db: &common::Database, blocker: Option<i32>) {
    match &db.pool {
        Pool::Postgres(pool) => wait_for_pg_waiter(pool, Some(blocker.unwrap())).await,
        Pool::Sqlite(_) => wait_for_host_source_fence(&db.host_pool).await,
    }
}

async fn wait_for_host_source_fence(pool: &sqlx::PgPool) {
    // SQLite doesn't expose blocked writers. Observe the Host source guard instead,
    // which the request takes after discovery/preflight and before the Machines write.
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            match sqlx::query_scalar::<_, bool>(
                "select true from home_assistant_connection for update nowait",
            )
            .fetch_one(pool)
            .await
            {
                Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("55P03") => {
                    break;
                }
                result => assert!(result.unwrap()),
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the request holds its Host source fence while Machines is locked");
}

async fn wait_for_pg_waiter(pool: &sqlx::PgPool, blocker: Option<i32>) {
    wait_for_pg_lock(pool, blocker, "advisory").await;
}

async fn wait_for_pg_lock(pool: &sqlx::PgPool, blocker: Option<i32>, event: &str) {
    // Wait for Postgres to observe a real lock wait instead of guessing which request won.
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let blocked: bool = sqlx::query_scalar(
                "select exists (
                    select 1 from pg_stat_activity
                    where datname = current_database() and wait_event_type = 'Lock'
                      and case when $1::int is null then wait_event = $2
                               else $1 = any(pg_blocking_pids(pid)) end
                )",
            )
            .bind(blocker)
            .bind(event)
            .fetch_one(pool)
            .await
            .unwrap();
            if blocked {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("expected the database operations to serialize");
}

#[derive(Clone)]
struct FakeHomeAssistant {
    url: String,
    entities: Arc<Mutex<Value>>,
    states: Arc<Mutex<Value>>,
    state_reads: Arc<AtomicUsize>,
    commands: Arc<Mutex<Vec<String>>>,
    services: Arc<Mutex<Vec<Value>>>,
    reject_service: Arc<Mutex<bool>>,
    snapshot_pause: PausableReply,
    registry_pause: PausableReply,
    service_pause: PausableReply,
    auth_pause: PausableReply<AuthReply>,
}

#[derive(Clone, Default)]
struct PausableReply<T = ()>(Arc<Mutex<Option<ReplyPause<T>>>>);

struct ReplyPause<T> {
    requested: oneshot::Sender<()>,
    resume: oneshot::Receiver<T>,
}

#[derive(Clone, Debug, Default, PartialEq)]
enum AuthReply {
    #[default]
    Accept,
    Reject,
}

impl<T: Default> PausableReply<T> {
    fn arm(&self) -> (oneshot::Receiver<()>, oneshot::Sender<T>) {
        let (notice, requested) = oneshot::channel();
        let (resume, wait) = oneshot::channel();
        *self.0.lock().unwrap() = Some(ReplyPause {
            requested: notice,
            resume: wait,
        });
        (requested, resume)
    }

    async fn wait(&self) -> T {
        let pause = self.0.lock().unwrap().take();
        if let Some(pause) = pause {
            pause.requested.send(()).unwrap();
            pause.resume.await.unwrap()
        } else {
            T::default()
        }
    }
}

impl FakeHomeAssistant {
    fn add_other_outlet(&self) {
        self.states
            .lock()
            .unwrap()
            .as_array_mut()
            .unwrap()
            .push(json!({"entity_id": "switch.other_plug", "state": "on", "attributes": {}}));
    }

    async fn get_states(&self) -> Value {
        self.state_reads.fetch_add(1, Ordering::Relaxed);
        self.snapshot_pause.wait().await;
        self.states.lock().unwrap().clone()
    }
}

async fn home_assistant() -> String {
    start_home_assistant().await.url
}

async fn start_home_assistant() -> FakeHomeAssistant {
    let mut fake = FakeHomeAssistant {
        url: String::new(),
        entities: Arc::new(Mutex::new(fixture(
            "config/entity_registry/list_for_display",
        ))),
        states: Arc::new(Mutex::new(fixture("get_states"))),
        state_reads: Arc::default(),
        commands: Arc::default(),
        services: Arc::default(),
        reject_service: Arc::default(),
        snapshot_pause: PausableReply::default(),
        registry_pause: PausableReply::default(),
        service_pause: PausableReply::default(),
        auth_pause: PausableReply::default(),
    };
    let remote = fake.clone();
    let router = Router::new().route(
        "/ha/api/websocket",
        get(move |upgrade: WebSocketUpgrade| async {
            upgrade.on_upgrade(|socket| ha_session(socket, remote))
        }),
    );
    fake.url = format!("http://{}/ha", common::serve_fake(router).await);
    fake
}

async fn ha_session(mut socket: WebSocket, fake: FakeHomeAssistant) {
    if !authenticate(&mut socket, &fake).await {
        return;
    }
    while let Some(command) = receive(&mut socket).await {
        if !answer_command(&mut socket, &fake, &command).await {
            return;
        }
    }
}

async fn answer_command(socket: &mut WebSocket, fake: &FakeHomeAssistant, command: &Value) -> bool {
    let kind = command["type"].as_str().unwrap_or_default();
    if kind == "ping" {
        return send(socket, json!({"id": command["id"], "type": "pong"})).await;
    }
    fake.commands.lock().unwrap().push(kind.to_owned());
    match kind {
        "call_service" => answer_service_call(socket, fake, command).await,
        _ => answer_query(socket, fake, command, kind).await,
    }
}

/// Runs the auth handshake; false means the session should end.
async fn authenticate(socket: &mut WebSocket, fake: &FakeHomeAssistant) -> bool {
    if !send(
        socket,
        json!({"type": "auth_required", "ha_version": "2026.12.0"}),
    )
    .await
    {
        return false;
    }
    let Some(auth) = receive(socket).await else {
        return false;
    };
    let reply = fake.auth_pause.wait().await;
    if reply == AuthReply::Reject || !known_token(&auth) {
        send(
            socket,
            json!({"type": "auth_invalid", "message": "Invalid access token"}),
        )
        .await;
        return false;
    }
    send(
        socket,
        json!({"type": "auth_ok", "ha_version": "2026.12.0"}),
    )
    .await
}

fn known_token(auth: &Value) -> bool {
    [TOKEN, ROTATED_TOKEN]
        .iter()
        .any(|token| *auth == json!({"type": "auth", "access_token": token}))
}

async fn answer_service_call(
    socket: &mut WebSocket,
    fake: &FakeHomeAssistant,
    command: &Value,
) -> bool {
    let success = !*fake.reject_service.lock().unwrap();
    fake.services.lock().unwrap().push(command.clone());
    fake.service_pause.wait().await;
    let result = if success {
        json!({"result": {"context": {"id": "fake-context", "parent_id": null, "user_id": null}}})
    } else {
        json!({"error": {"code": "unauthorized", "message": TOKEN}})
    };
    let mut reply = json!({"id": command["id"], "type": "result", "success": success});
    reply
        .as_object_mut()
        .unwrap()
        .extend(result.as_object().unwrap().clone());
    send(socket, reply).await
}

async fn answer_query(
    socket: &mut WebSocket,
    fake: &FakeHomeAssistant,
    command: &Value,
    kind: &str,
) -> bool {
    let result = match kind {
        "get_states" => fake.get_states().await,
        "config/entity_registry/list_for_display" => {
            fake.registry_pause.wait().await;
            fake.entities.lock().unwrap().clone()
        }
        _ => fixture(kind),
    };
    send(
        socket,
        json!({
            "id": command["id"], "type": "result", "success": !Value::is_null(&result), "result": result
        }),
    )
    .await
}

fn fixture(command: &str) -> Value {
    match command {
        "config/device_registry/list" => json!([
            {"id": "weather", "area_id": "workshop", "name": "Hardware name", "name_by_user": "Shelf monitor"},
            {"id": "meter", "area_id": null, "name": "Printer meter", "name_by_user": "  "},
            {"id": "outlet", "area_id": null, "name": "Unrelated device", "name_by_user": null}
        ]),
        "config/area_registry/list" => json!([{"area_id": "workshop", "name": "Workshop"}]),
        "config/entity_registry/list_for_display" => json!({"entities": [
            {"ei": "sensor.shelf_rh", "di": "weather", "en": "Humidity", "pl": "esphome"},
            {"ei": "sensor.shelf_temp", "di": "weather", "en": "Temperature", "pl": "esphome"},
            {"ei": "sensor.watts", "di": "meter", "en": "Power", "pl": "mqtt"},
            {"ei": "sensor.total", "di": "meter", "en": "Energy", "pl": "mqtt"},
            {"ei": "sensor.interval_energy", "di": "meter", "en": "Energy this interval", "pl": "mqtt"},
            {"ei": "switch.printer_plug", "di": "meter", "en": "", "pl": "mqtt"},
            {"ei": "switch.other_plug", "di": "outlet", "en": "Other switch", "pl": "mqtt"},
            {"ei": "sensor.battery", "di": "weather", "en": "Battery", "pl": "esphome"},
            {"ei": "light.room", "di": "outlet", "en": "Light", "pl": "mqtt"},
            {"ei": "sensor.denied", "di": "weather", "en": "Other", "pl": "mqtt"}
        ]}),
        "get_states" => json!([
            {"entity_id": "sensor.shelf_rh", "state": "41", "attributes": {"device_class": "humidity", "unit_of_measurement": "%"}},
            {"entity_id": "sensor.shelf_temp", "state": "unavailable", "attributes": {"device_class": "temperature", "unit_of_measurement": "°C"}},
            {"entity_id": "sensor.watts", "state": "0", "attributes": {"device_class": "power", "unit_of_measurement": "W"}},
            {"entity_id": "sensor.total", "state": "12.5", "attributes": {"device_class": "energy", "state_class": "total_increasing", "unit_of_measurement": "kWh"}},
            {"entity_id": "sensor.interval_energy", "state": "0.04", "attributes": {"device_class": "energy", "state_class": "measurement", "unit_of_measurement": "kWh"}},
            {"entity_id": "switch.printer_plug", "state": "off", "attributes": {"friendly_name": " Switch "}},
            {"entity_id": "sensor.battery", "state": "90", "attributes": {"device_class": "battery", "unit_of_measurement": "%"}},
            {"entity_id": "light.room", "state": "on", "attributes": {}}
        ]),
        _ => Value::Null,
    }
}

async fn send(socket: &mut WebSocket, value: Value) -> bool {
    socket
        .send(Message::Text(value.to_string().into()))
        .await
        .is_ok()
}

async fn receive(socket: &mut WebSocket) -> Option<Value> {
    let Message::Text(message) = socket.recv().await?.ok()? else {
        return None;
    };
    serde_json::from_str(&message).ok()
}
