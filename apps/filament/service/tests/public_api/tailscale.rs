//! Tailscale in Settings (#123 step 6, ADR 0025): a credential saved only once Tailscale accepts
//! it and never answered back, the tailnet's devices offered to the Spoolman allowlist by name,
//! and entries that follow their device's addresses, kept when it leaves. Tailscale's API is a
//! fake served by the test.

use crate::support;

use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use axum::Form;
use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use axum::routing::post;
use chrono::{DateTime, Utc};
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::Service;
use support::local;
use support::service_asking_tailscale_at;
use tokio::sync::Barrier;

const TAILSCALE: &str = "/api/filament/tailscale";
const DEVICES: &str = "/api/filament/tailscale/devices";
const ADDRESSES: &str = "/api/filament/spoolman/addresses";
const TOKEN: &str = "tskey-api-test";

/// What the fake Tailscale API answers: the devices, to the access token or the OAuth client.
#[derive(Default)]
struct Tailnet {
    devices: Vec<Value>,
    /// Every request it was sent, by path.
    asked: Vec<String>,
    /// A status and body the device list answers instead, such as an outage.
    instead: Option<(StatusCode, &'static str)>,
    /// Let a test change access while the next lookup is in flight.
    pause: Option<Arc<Barrier>>,
}

type Fake = Arc<Mutex<Tailnet>>;

async fn listed(State(fake): State<Fake>, headers: HeaderMap) -> Response {
    let pause = fake.lock().expect("fake").pause.take();
    if let Some(pause) = pause {
        pause.wait().await;
        pause.wait().await;
    }
    let mut tailnet = fake.lock().expect("fake");
    tailnet.asked.push("devices".into());
    if let Some(answer) = tailnet.instead {
        return answer.into_response();
    }
    let bearer = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if bearer != format!("Bearer {TOKEN}") && bearer != "Bearer exchanged" {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "message": "invalid" })),
        )
            .into_response();
    }
    Json(json!({ "devices": tailnet.devices })).into_response()
}

async fn exchanged(
    State(fake): State<Fake>,
    Form(form): Form<Vec<(String, String)>>,
) -> (StatusCode, Json<Value>) {
    fake.lock().expect("fake").asked.push("token".into());
    let sent = |key: &str| {
        form.iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    if sent("client_id") != Some("k123") || sent("client_secret") != Some("tskey-client-test") {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "message": "invalid" })),
        );
    }
    (
        StatusCode::OK,
        Json(json!({ "access_token": "exchanged", "expires_in": 3600 })),
    )
}

/// The fake API, listing `devices`, and the service asking it.
async fn tailnet(devices: Vec<Value>) -> (Service, Fake) {
    let (api, fake) = fake_api(devices).await;
    (service_asking_tailscale_at(&api).await, fake)
}

async fn fake_api(devices: Vec<Value>) -> (String, Fake) {
    let fake: Fake = Arc::new(Mutex::new(Tailnet {
        devices,
        ..Tailnet::default()
    }));
    let app = Router::new()
        .route("/api/v2/tailnet/-/devices", get(listed))
        .route("/api/v2/oauth/token", post(exchanged))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, app).await });
    (format!("http://{address}"), fake)
}

fn device(id: &str, name: &str, addresses: &[&str]) -> Value {
    json!({
        "nodeId": id,
        "name": format!("{name}.example-tailnet.ts.net"),
        "hostname": name,
        "os": "linux",
        "addresses": addresses,
        "lastSeen": "2026-12-18T09:41:00Z",
        "connectedToControl": true
    })
}

async fn save(service: &Service, body: Value) -> (u16, Value) {
    service.send(Method::PUT, TAILSCALE, Some(body)).await
}

/// The allowlist's entries as `name network tailnet_device gone`, oldest first.
async fn entries(service: &Service) -> Vec<String> {
    service.get(ADDRESSES).await["addresses"]
        .as_array()
        .expect("addresses")
        .iter()
        .map(|entry| {
            format!(
                "{} {} {} {}",
                entry["name"].as_str().unwrap_or_default(),
                entry["network"].as_str().unwrap_or_default(),
                entry["tailnet_device"].as_str().unwrap_or("-"),
                if entry["device_gone_since"].is_null() {
                    "here"
                } else {
                    "gone"
                }
            )
        })
        .collect()
}

/// Asks the service to read the tailnet again, as Settings opening does once it was last asked
/// over half a minute ago.
async fn read_again(service: &Service) {
    crate::owner_sql!(
        &service.pool,
        |time| sqlx::query("update tailscale_connection set tried_at = $1")
            .bind(time(DateTime::<Utc>::UNIX_EPOCH)),
        execute
    )
    .expect("age the read");
    service.get(TAILSCALE).await;
}

#[tokio::test]
async fn standalone_rechecks_the_admin_after_the_tailnet_lookup() {
    let (api, fake) = fake_api(vec![device("n1", "voron", &["100.101.2.3"])]).await;
    let (service, person) = local::with_tailscale(&api).await;
    let path = format!("/api/people/{}/access", person.id);
    let promote = json!({"version":0,"role":"admin"});
    assert_eq!(service.send(Method::PUT, &path, Some(promote)).await.0, 204);

    let pause = Arc::new(Barrier::new(2));
    fake.lock().expect("fake").pause = Some(pause.clone());
    let pending = person
        .client(1)
        .put(service.url(TAILSCALE))
        .json(&json!({ "secret": TOKEN }))
        .send();
    let demote = async {
        pause.wait().await;
        let grant = json!({"version":1,"role":"member","printer_ids":null});
        assert_eq!(service.send(Method::PUT, &path, Some(grant)).await.0, 204);
        pause.wait().await;
    };
    let (response, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(pending, demote)
    })
    .await
    .expect("the lookup must not hold the Admin grant");
    assert_eq!(response.unwrap().status(), 403);
    assert_eq!(service.get(TAILSCALE).await, json!({ "connection": null }));
    let devices: i64 = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select count(*) from tailnet_devices"),
        fetch_one
    )
    .unwrap();
    assert_eq!(devices, 0);

    let (status, body) = save(&service, json!({ "secret": TOKEN })).await;
    assert_eq!(status, 200);
    assert_eq!(body["connection"]["devices"], 1);
    fake.lock().expect("fake").devices.clear();
    read_again(&service).await;
    assert_eq!(service.get(DEVICES).await["devices"], json!([]));
    assert_eq!(service.send(Method::DELETE, TAILSCALE, None).await.0, 204);
}

#[tokio::test]
async fn without_a_credential_nothing_asks_tailscale_and_devices_are_not_offered() {
    let (service, fake) = tailnet(vec![device("n1", "voron", &["100.101.2.3"])]).await;
    assert_eq!(service.get(TAILSCALE).await, json!({ "connection": null }));
    let (status, body) = service.send(Method::GET, DEVICES, None).await;
    assert_eq!(status, 404);
    assert!(body["error"].is_string(), "{body}");
    assert!(fake.lock().expect("fake").asked.is_empty());
}

#[tokio::test]
async fn a_credential_tailscale_refuses_is_not_saved_and_an_empty_one_is_not_sent() {
    let (service, fake) = tailnet(vec![]).await;
    let (status, body) = save(&service, json!({ "secret": "tskey-api-wrong" })).await;
    assert_eq!(status, 422);
    assert_eq!(body["code"], "tailscale_credential_refused");
    let (status, _) = save(&service, json!({ "secret": "  " })).await;
    assert_eq!(status, 422);
    assert_eq!(fake.lock().expect("fake").asked, ["devices"]);
    assert_eq!(service.get(TAILSCALE).await, json!({ "connection": null }));
}

#[tokio::test]
async fn a_saved_token_shows_the_tailnet_and_its_devices_but_never_itself() {
    let (service, _fake) = tailnet(vec![
        device("n2", "voron", &["100.101.2.3", "fd7a:115c:a1e0::3"]),
        device("n1", "octopi", &["100.70.12.9"]),
    ])
    .await;
    let (status, body) = save(&service, json!({ "secret": format!(" {TOKEN} ") })).await;
    assert_eq!(status, 200);
    let connection = &body["connection"];
    assert_eq!(connection["kind"], "access_token");
    assert_eq!(connection["tailnet"], "example-tailnet.ts.net");
    assert_eq!(connection["devices"], 2);
    assert!(connection["read_failure"].is_null());
    assert!(!body.to_string().contains(TOKEN)); // allow-text-assert: proves the saved token is absent from the answer

    let devices = service.get(DEVICES).await;
    let names: Vec<&str> = devices["devices"]
        .as_array()
        .expect("devices")
        .iter()
        .map(|device| device["name"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(names, ["octopi", "voron"]);
    assert_eq!(
        devices["devices"][1]["addresses"],
        json!(["100.101.2.3", "fd7a:115c:a1e0::3"])
    );
    assert_eq!(devices["devices"][1]["online"], true);
    assert!(devices["devices"][1]["listed_as"].is_null());
}

#[tokio::test]
async fn an_oauth_client_is_exchanged_for_a_token_on_each_read() {
    let (service, fake) = tailnet(vec![device("n1", "octopi", &["100.70.12.9"])]).await;
    let (status, body) = save(
        &service,
        json!({ "client_id": "k123", "secret": "tskey-client-test" }),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["connection"]["kind"], "oauth_client");
    let before = fake.lock().expect("fake").asked.len();
    read_again(&service).await;
    let tailnet = fake.lock().expect("fake");
    // The periodic watcher may start a concurrent read after the save. Each
    // completed read still requires its own token exchange.
    assert!(tailnet.asked[before..].iter().any(|call| call == "devices"));
    let mut tokens = 0;
    let mut reads = 0;
    for call in &tailnet.asked {
        match call.as_str() {
            "token" => tokens += 1,
            "devices" => {
                reads += 1;
                assert!(tokens >= reads, "a device read reused an OAuth token");
            }
            other => panic!("unexpected Tailscale call: {other}"),
        }
    }
    assert!(reads >= 2);
}

#[tokio::test]
async fn an_added_device_follows_its_addresses_and_is_kept_when_it_leaves() {
    let (service, fake) = tailnet(vec![device(
        "n1",
        "voron",
        &["100.101.2.3", "fd7a:115c:a1e0::3"],
    )])
    .await;
    save(&service, json!({ "secret": TOKEN })).await;
    let (status, body) = service
        .post(&format!("{ADDRESSES}/tailnet"), json!({ "device": "n1" }))
        .await;
    assert_eq!(status, 201);
    assert_eq!(body["addresses"].as_array().map(Vec::len), Some(2));
    assert_eq!(
        entries(&service).await,
        [
            "voron 100.101.2.3 n1 here",
            "voron fd7a:115c:a1e0::3 n1 here"
        ]
    );
    assert_eq!(
        service.get(DEVICES).await["devices"][0]["listed_as"],
        "voron"
    );

    // Listing it twice is refused.
    let (status, body) = service
        .post(&format!("{ADDRESSES}/tailnet"), json!({ "device": "n1" }))
        .await;
    assert_eq!(
        (status, body["error"].clone()),
        (409, json!("voron is already listed."))
    );

    // A new address and a new name are followed; the old address goes.
    fake.lock().expect("fake").devices = vec![device(
        "n1",
        "voron-2",
        &["100.101.2.4", "fd7a:115c:a1e0::3"],
    )];
    read_again(&service).await;
    let mut now = entries(&service).await;
    now.sort();
    assert_eq!(
        now,
        [
            "voron-2 100.101.2.4 n1 here",
            "voron-2 fd7a:115c:a1e0::3 n1 here"
        ]
    );

    // Gone from the tailnet: kept at its last addresses, and no longer offered.
    fake.lock().expect("fake").devices = vec![];
    read_again(&service).await;
    let mut kept = entries(&service).await;
    kept.sort();
    assert_eq!(
        kept,
        [
            "voron-2 100.101.2.4 n1 gone",
            "voron-2 fd7a:115c:a1e0::3 n1 gone"
        ]
    );
    assert_eq!(service.get(DEVICES).await["devices"], json!([]));
    assert_eq!(service.get(TAILSCALE).await["connection"]["devices"], 0);
    let (status, _) = service
        .post(&format!("{ADDRESSES}/tailnet"), json!({ "device": "n1" }))
        .await;
    assert_eq!(status, 404);

    // Forgetting the credential keeps the entries as ordinary ones.
    let (status, _) = service.send(Method::DELETE, TAILSCALE, None).await;
    assert_eq!(status, 204);
    let mut ordinary = entries(&service).await;
    ordinary.sort();
    assert_eq!(
        ordinary,
        [
            "voron-2 100.101.2.4 - here",
            "voron-2 fd7a:115c:a1e0::3 - here"
        ]
    );
    assert_eq!(service.get(TAILSCALE).await, json!({ "connection": null }));
}

#[tokio::test]
async fn the_periodic_refresh_moves_a_followed_address_without_opening_settings() {
    let (service, fake) = tailnet(vec![device("n1", "voron", &["100.101.2.3"])]).await;
    assert_eq!(save(&service, json!({ "secret": TOKEN })).await.0, 200);
    let (status, _) = service
        .post(&format!("{ADDRESSES}/tailnet"), json!({ "device": "n1" }))
        .await;
    assert_eq!(status, 201);
    let previous = ["voron 100.101.2.3 n1 here"];
    assert_eq!(entries(&service).await, previous);

    fake.lock().expect("fake").devices = vec![device("n1", "voron", &["100.101.2.4"])];
    support::advance(Duration::from_secs(5 * 60)).await;
    let updated = tokio::time::timeout(
        Duration::from_secs(5),
        wait_for_address_change(&service, &previous),
    )
    .await
    .expect("the periodic lookup replaces the followed address");
    assert_eq!(updated, ["voron 100.101.2.4 n1 here"]);
}

async fn wait_for_address_change(service: &Service, previous: &[&str]) -> Vec<String> {
    loop {
        let current = entries(service).await;
        if current.as_slice() != previous {
            return current;
        }
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn a_device_overlapping_an_entry_or_a_proxy_is_refused_and_a_moved_address_in_the_way_is_left_out()
 {
    let (service, fake) = tailnet(vec![
        device("n1", "voron", &["100.101.2.3"]),
        device("n2", "octopi", &["100.70.12.9"]),
    ])
    .await;
    save(&service, json!({ "secret": TOKEN })).await;
    service
        .post(
            ADDRESSES,
            json!({ "network": "100.101.2.0/24", "name": "Printers" }),
        )
        .await;
    let (status, body) = service
        .post(&format!("{ADDRESSES}/tailnet"), json!({ "device": "n1" }))
        .await;
    assert_eq!(status, 409);
    assert_eq!(
        body["error"],
        "100.101.2.3 is already covered by Printers's entry, 100.101.2.0/24."
    );

    let (status, _) = service
        .post(&format!("{ADDRESSES}/tailnet"), json!({ "device": "n2" }))
        .await;
    assert_eq!(status, 201);
    // octopi moves into the range already listed: that address is left out, not doubled.
    fake.lock().expect("fake").devices = vec![
        device("n1", "voron", &["100.101.2.3"]),
        device("n2", "octopi", &["100.70.12.9", "100.101.2.7"]),
    ];
    read_again(&service).await;
    let mut now = entries(&service).await;
    now.sort();
    assert_eq!(
        now,
        [
            "Printers 100.101.2.0/24 - here",
            "octopi 100.70.12.9 n2 here"
        ]
    );
}

#[tokio::test]
async fn a_read_that_fails_is_shown_and_keeps_what_was_read_before() {
    let (service, fake) = tailnet(vec![device("n1", "voron", &["100.101.2.3"])]).await;
    let (status, saved) = save(&service, json!({ "secret": TOKEN })).await;
    assert_eq!(status, 200, "{saved}");
    let before = service.get(DEVICES).await;
    assert_eq!(before["devices"][0]["id"], "n1");

    fake.lock().expect("fake").instead = Some((StatusCode::FORBIDDEN, "revoked"));
    read_again(&service).await;
    let connection = service.get(TAILSCALE).await["connection"].clone();
    assert_eq!(
        connection["read_failure_code"],
        "tailscale_credential_refused"
    );
    assert_eq!(connection["devices"], 1);
    assert_eq!(service.get(DEVICES).await, before);

    fake.lock().expect("fake").instead = None;
    read_again(&service).await;
    let connection = &service.get(TAILSCALE).await["connection"];
    assert_eq!(connection["read_failure"], Value::Null);
    assert_eq!(connection["read_failure_code"], Value::Null);
}

#[tokio::test]
async fn an_outage_or_an_answer_prism3d_cannot_read_is_said_plainly() {
    let (service, fake) = tailnet(vec![device("n1", "voron", &["100.101.2.3"])]).await;
    save(&service, json!({ "secret": TOKEN })).await;
    fake.lock().expect("fake").instead = Some((StatusCode::SERVICE_UNAVAILABLE, "down"));
    read_again(&service).await;
    let unavailable = &service.get(TAILSCALE).await["connection"];
    assert_eq!(unavailable["read_failure_code"], "tailscale_upstream_error");
    assert_eq!(
        unavailable["read_failure"],
        "Tailscale's API answered 503. Try again later."
    );
    fake.lock().expect("fake").instead = Some((StatusCode::OK, "not json"));
    read_again(&service).await;
    let unreadable = &service.get(TAILSCALE).await["connection"];
    assert_eq!(unreadable["read_failure_code"], "tailscale_invalid_reply");
    assert_eq!(
        unreadable["read_failure"],
        "Tailscale's API answered something Prism3D could not read."
    );
}

#[tokio::test]
async fn an_api_that_cannot_be_reached_or_refuses_an_oauth_client_saves_nothing() {
    // Nothing listens on port 9 of this machine.
    let service = service_asking_tailscale_at("http://127.0.0.1:9").await;
    let (status, body) = save(&service, json!({ "secret": TOKEN })).await;
    assert_eq!(body["code"], "tailscale_unreachable");
    assert_eq!(
        (status, body["error"].clone()),
        (422, json!("Tailscale's API could not be reached."))
    );
    let (status, _) = save(
        &service,
        json!({ "client_id": "k123", "secret": "tskey-client-test" }),
    )
    .await;
    assert_eq!(status, 422);

    let (service, fake) = tailnet(vec![]).await;
    let (status, body) = save(
        &service,
        json!({ "client_id": "k999", "secret": "tskey-client-test" }),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["code"], "tailscale_credential_refused");
    assert_eq!(fake.lock().expect("fake").asked, ["token"]);
    assert_eq!(service.get(TAILSCALE).await, json!({ "connection": null }));
}
