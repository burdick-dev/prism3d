use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::{Router, extract::ws::WebSocketUpgrade, routing::get};
use reqwest::{Client, Method};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::sensors::{self, Sensors};
use crate::support::{Service, local};

#[path = "split_home_assistant.rs"]
mod split;

const SETTINGS: &str = "/api/settings/home-assistant";
const DEVICES: &str = "/api/settings/home-assistant/devices";
const READINGS: &str = "/api/home-assistant/climate/readings";

async fn remote(sensors: Sensors) -> String {
    let app = Router::new().route(
        "/api/websocket",
        get(move |ws: WebSocketUpgrade| async move {
            ws.on_upgrade(move |socket| async move {
                sensors
                    .serve(socket, "local-fixture", || {
                        panic!("manual host must not list users")
                    })
                    .await;
            })
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(filament_service::serve(listener, app));
    format!("http://{address}")
}

/// Fails when an answer gives back the token the connection was saved with.
fn token_is_absent_from(answer: &Value) {
    assert!(!answer.to_string().contains("local-fixture")); // allow-text-assert: proves the saved token is absent from the answer
}

async fn connect(service: &Service, sensors: Sensors) -> Value {
    let url = remote(sensors).await;
    let (status, saved) = service
        .send(
            Method::PUT,
            SETTINGS,
            Some(json!({"url":url,"token":"local-fixture"})),
        )
        .await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["status"]["state"], "connected");
    token_is_absent_from(&saved);
    let discovery = service.get(DEVICES).await;
    assert_eq!(discovery["source"], url);
    token_is_absent_from(&discovery);
    discovery
}

async fn link(service: &Service, discovery: &Value) -> (String, Value) {
    let (status, place) = service
        .post(
            "/api/filament/places",
            json!({"name":"Dry box","kind":"dryer"}),
        )
        .await;
    assert_eq!(status, 201);
    let path = format!(
        "/api/filament/place-climate/{}",
        place["code"].as_str().unwrap()
    );
    let (status, link) = service
        .send(Method::PUT, &path, Some(sensors::binding(discovery)))
        .await;
    assert_eq!(status, 200, "{link}");
    (path, link)
}

#[tokio::test]
async fn climate_readings_refuse_empty_or_unbounded_selections_before_provider_io() {
    let (service, _) = local::with_member().await;
    let sensors = Sensors::default();
    connect(&service, sensors.clone()).await;
    sensors.online.store(false, Ordering::SeqCst);
    for entities in [Vec::new(), vec!["sensor.fixture"; 201]] {
        assert_eq!(
            service
                .post(READINGS, json!({"entities": entities}))
                .await
                .0,
            422
        );
    }
    assert_eq!(service.post(READINGS, sensors::request()).await.0, 503);
}

#[tokio::test]
async fn optional_manual_connection_protects_secrets_and_only_returns_current_bound_readings() {
    let (service, person) = local::with_member().await;
    let guest = Client::new();
    let member = person.client(0);
    assert_eq!(
        service.get(SETTINGS).await,
        json!({"url":null,"token_saved":false})
    );
    let sensors = Sensors::default();
    let discovery = connect(&service, sensors.clone()).await;
    let (path, _) = link(&service, &discovery).await;
    for (client, status) in [(&guest, 401), (&member, 403)] {
        for endpoint in [SETTINGS, DEVICES] {
            assert_eq!(
                client
                    .get(service.url(endpoint))
                    .send()
                    .await
                    .unwrap()
                    .status(),
                status
            );
        }
        let request = client
            .put(service.url(&path))
            .json(&sensors::binding(&discovery));
        assert_eq!(request.send().await.unwrap().status(), 403);
        let readings = client
            .post(service.url(READINGS))
            .json(&sensors::request())
            .send()
            .await
            .unwrap();
        sensors::check(&readings.json().await.unwrap());
        let denied = client
            .post(service.url(READINGS))
            .json(&json!({"entities":["sensor.hidden"]}));
        assert_eq!(denied.send().await.unwrap().status(), 403);
    }
    sensors.online.store(false, Ordering::SeqCst);
    assert_eq!(service.post(READINGS, sensors::request()).await.0, 503);
    assert_eq!(service.fetch("/api/filament/places").await.status(), 200);
    local::set_required(&service, true).await;
    assert_eq!(
        guest
            .post(service.url(READINGS))
            .json(&sensors::request())
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
}

#[tokio::test]
async fn switching_sources_discards_a_pending_discovery_and_all_prior_samples() {
    let (service, person) = local::with_member().await;
    let member = person.client(0);
    let sensors = Sensors::default();
    let discovery = connect(&service, sensors.clone()).await;
    let (path, link) = link(&service, &discovery).await;
    let place: uuid::Uuid = sqlx::query_scalar("select id from places where code=$1")
        .bind(link["place"].as_str().unwrap())
        .fetch_one(&service.pool)
        .await
        .unwrap();
    wait_for(&service, place, Some(0.0), Some(1.2)).await;
    sensors.paused.store(true, Ordering::SeqCst);
    let looking = service.fetch(DEVICES);
    tokio::pin!(looking);
    tokio::select! {
        _ = sensors.waiting.notified() => (),
        _ = &mut looking => panic!("discovery did not reach the provider"),
    }
    let replacement = connect(&service, Sensors::default()).await;
    sensors.resume.notify_one();
    assert_eq!(looking.await.status(), 409);
    assert_ne!(replacement["source_id"], link["source_id"]);
    let count: i64 = sqlx::query_scalar("select count(*) from place_sensor_observations")
        .fetch_one(&service.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    assert_eq!(
        service
            .send(Method::PUT, &path, Some(sensors::binding(&discovery)))
            .await
            .0,
        409
    );
    assert_eq!(
        member
            .post(service.url(READINGS))
            .json(&sensors::request())
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
}

#[tokio::test]
async fn a_dryer_gets_updates_without_an_open_browser_and_forgets_removed_bindings() {
    let (service, _) = local::with_member().await;
    let sensors = Sensors::default();
    let discovery = connect(&service, sensors.clone()).await;
    let (path, link) = link(&service, &discovery).await;
    let place: uuid::Uuid = sqlx::query_scalar("select id from places where code=$1")
        .bind(link["place"].as_str().unwrap())
        .fetch_one(&service.pool)
        .await
        .unwrap();
    for (state, expected) in [("0", Some(0.0)), ("42", Some(42.0)), ("unavailable", None)] {
        sensors.watts.send_replace(state);
        wait_for(&service, place, expected, Some(1.2)).await;
    }
    sensors.online.store(false, Ordering::SeqCst);
    sensors.watts.send_replace("59");
    wait_for(&service, place, None, None).await;
    sensors.online.store(true, Ordering::SeqCst);
    wait_for(&service, place, Some(59.0), Some(1.2)).await;
    sensors.watts.send_replace("85");
    wait_for(&service, place, Some(85.0), Some(1.2)).await;
    let remove = format!("{path}?revision={}", link["revision"].as_str().unwrap());
    assert_eq!(service.send(Method::DELETE, &remove, None).await.0, 204);
    assert!(readings(&service.pool, place).await.is_empty());
}

async fn readings(pool: &sqlx::PgPool, place: uuid::Uuid) -> Vec<(String, Option<f64>)> {
    sqlx::query_as("select role, value from place_sensor_observations where place_id = $1")
        .bind(place)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn wait_for(service: &Service, place: uuid::Uuid, power: Option<f64>, energy: Option<f64>) {
    tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            let readings = readings(&service.pool, place).await;
            let value = |role| readings.iter().find(|r| r.0 == role).and_then(|r| r.1);
            if value("power") == power && value("energy") == energy {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the monitor publishes each bound change without browser polling");
}
