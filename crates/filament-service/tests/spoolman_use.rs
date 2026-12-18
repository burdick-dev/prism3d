//! Taking filament off a spool through the Spoolman-compatible API, and the spool websockets
//! (#123 step 6, ADR 0014), as Moonraker and OctoPrint-Spoolman use them, checked against
//! `api/spoolman/spoolman.yaml` and then in the spool itself.

// These tests need only part of the shared service helper.
#[allow(dead_code)]
mod support;

use std::time::Duration;

use futures_util::SinkExt;
use futures_util::StreamExt;
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::contract;
use support::service;
use tokio::net::TcpStream;
use tokio_tungstenite::MaybeTlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const PRINTER: &str = "192.168.1.42";
/// Another printer's address, on its own allowlist entry.
const OTHER: &str = "192.168.1.50";
const USE: &str = "/spool/{spool_id}/use";
const LIST: &str = "/spool";

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// The service with the printer's address on the allowlist, and that entry's id.
async fn listed() -> (Service, String) {
    let service = service().await;
    let body = json!({ "network": PRINTER, "name": "Voron 2.4" });
    let (status, body) = service.post("/api/filament/spoolman/addresses", body).await;
    assert_eq!(status, 201, "{body}");
    let entry = body["id"].as_str().expect("id").to_string();
    (service, entry)
}

/// A full 1000 g spool of Basic Red on its own 250 g spool.
async fn red(service: &Service) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "spool",
            "empty_spool_weight_grams": 250,
        }))
        .await
}

/// `PUT /spool/{id}/use` from the printer with `body`, checked against the contract.
async fn take(service: &Service, id: &str, body: &str) -> (u16, Value) {
    let response = reqwest::Client::new()
        .request(
            Method::PUT,
            service.url(&format!("/spoolman/api/v1/spool/{id}/use")),
        )
        .header("x-prism3d-client-address", PRINTER)
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .expect("request");
    let status = response.status().as_u16();
    let body: Value = response.json().await.expect("json");
    contract::check_spoolman("put", USE, status, &body);
    (status, body)
}

async fn remaining(service: &Service, code: &str) -> f64 {
    sqlx::query_scalar("select remaining_weight_grams::float8 from spools where code = $1")
        .bind(code)
        .fetch_one(&service.pool)
        .await
        .expect("remaining")
}

async fn sql(service: &Service, statement: &'static str, code: &str) {
    sqlx::query(statement)
        .bind(code)
        .execute(&service.pool)
        .await
        .expect(statement);
}

/// The websocket at `path`, opened from the printer with any `extra` headers.
async fn socket(service: &Service, path: &str, extra: &[(&str, &str)]) -> Result<Socket, u16> {
    let url = service
        .url(&format!("/spoolman/api/v1{path}"))
        .replacen("http://", "ws://", 1);
    let mut request = url.into_client_request().expect("request");
    let headers = request.headers_mut();
    headers.insert(
        "x-prism3d-client-address",
        PRINTER.parse().expect("address"),
    );
    for (name, value) in extra {
        let name = tungstenite::http::HeaderName::from_bytes(name.as_bytes()).expect("name");
        headers.insert(name, value.parse().expect("header"));
    }
    match tokio_tungstenite::connect_async(request).await {
        Ok((socket, _)) => Ok(socket),
        Err(tungstenite::Error::Http(response)) => Err(response.status().as_u16()),
        Err(error) => panic!("{error}"),
    }
}

/// The websocket for every spool, opened from the printer.
async fn socket_every(service: &Service) -> Socket {
    socket(service, LIST, &[]).await.expect("websocket")
}

/// Whether the service closes `socket` within `wait`, reading past anything it sends first.
async fn closes(socket: &mut Socket, wait: Duration) -> bool {
    let closed = async {
        loop {
            match socket.next().await {
                None | Some(Ok(tungstenite::Message::Close(_)) | Err(_)) => return,
                Some(Ok(_)) => {}
            }
        }
    };
    tokio::time::timeout(wait, closed).await.is_ok()
}

/// The next text the websocket sends, as JSON.
async fn next(socket: &mut Socket) -> Value {
    let wait = Duration::from_secs(10);
    loop {
        let message = tokio::time::timeout(wait, socket.next())
            .await
            .expect("a message in time")
            .expect("open")
            .expect("a message");
        if let tungstenite::Message::Text(text) = message {
            return serde_json::from_str(&text).expect("json");
        }
    }
}

/// Reads until a message `wanted` matches, and answers it with those read before it. Each event
/// is checked against the contract's websocket messages. A change made just before the websocket
/// opened may still be announced after it, so a test waits for the message it means.
async fn until(socket: &mut Socket, wanted: impl Fn(&Value) -> bool) -> (Value, Vec<Value>) {
    let mut before = Vec::new();
    loop {
        let message = next(socket).await;
        if message.get("resource").is_some() {
            contract::check_spoolman("get", LIST, 299, &message);
        }
        if wanted(&message) {
            return (message, before);
        }
        before.push(message);
    }
}

/// Whether `message` is a `kind` event for spool `id`.
fn about(message: &Value, kind: &str, id: i64) -> bool {
    message["type"] == kind && message["payload"]["id"] == id
}

#[tokio::test]
async fn a_length_comes_off_the_spool_and_goes_into_its_history_every_time_it_is_sent() {
    let (service, entry) = listed().await;
    let code = red(&service).await;

    let (status, spool) = take(&service, "1", r#"{"use_length": 1000}"#).await;
    assert_eq!(status, 200, "{spool}");
    // A meter of 1.75 mm filament at 1.26 g/cm³ weighs about 3 g.
    let used = spool["used_weight"].as_f64().expect("used");
    assert!((used - 3.031).abs() < 0.01, "{used}");
    assert_eq!(spool["remaining_weight"].as_f64(), Some(1000.0 - used));
    assert!(spool["first_used"].is_string(), "{spool}");
    assert!((remaining(&service, &code).await - (1000.0 - used)).abs() < 0.001);

    let detail: Value = sqlx::query_scalar(
        "select e.detail from spool_events e join spools s on s.id = e.spool_id \
         where s.code = $1 and e.kind = 'usage_reported'",
    )
    .bind(&code)
    .fetch_one(&service.pool)
    .await
    .expect("history");
    assert_eq!(detail["spoolman"], entry.as_str());
    assert_eq!(detail["client"], Value::Null);

    // Nothing tells a repeat apart, so it comes off again.
    let (status, again) = take(&service, "1", r#"{"use_length": 1000}"#).await;
    assert_eq!(status, 200, "{again}");
    assert!(again["remaining_weight"].as_f64() < spool["remaining_weight"].as_f64());
}

#[tokio::test]
async fn a_weight_never_leaves_less_than_nothing_and_a_used_up_spool_is_refused() {
    let (service, _) = listed().await;
    let code = red(&service).await;

    let (status, spool) = take(&service, "1", r#"{"use_weight": 1500}"#).await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["remaining_weight"], 0.0);
    assert_eq!(remaining(&service, &code).await, 0.0);

    sql(
        &service,
        "update spools set archived_at = now() where code = $1",
        &code,
    )
    .await;
    let (status, body) = take(&service, "1", r#"{"use_weight": 1}"#).await;
    assert_eq!(status, 409);
    assert_eq!(
        body["message"],
        "This spool is used up or archived. Put it back first."
    );
}

#[tokio::test]
async fn a_use_spoolman_would_refuse_is_refused_and_takes_nothing_off() {
    let (service, _) = listed().await;
    let code = red(&service).await;
    let unknown = red(&service).await;
    sql(
        &service,
        "update spools set details = jsonb_set(details, '{filament,density}', 'null') \
         where code = $1",
        &unknown,
    )
    .await;

    let refused = [
        ("1", r#"{"use_weight": 1, "use_length": 2}"#, 400),
        ("1", "{}", 400),
        ("1", r#"{"use_weight": -5}"#, 400),
        ("1", r#"{"use_length": "far"}"#, 422),
        ("1", "not json", 422),
        ("first", r#"{"use_weight": 1}"#, 422),
        ("57", r#"{"use_weight": 1}"#, 404),
        ("2", r#"{"use_weight": 1}"#, 404),
    ];
    for (id, body, expected) in refused {
        let (status, answer) = take(&service, id, body).await;
        assert_eq!(status, expected, "{id} {body}: {answer}");
    }
    let (_, both) = take(&service, "1", r#"{"use_weight": 1, "use_length": 2}"#).await;
    assert_eq!(
        both,
        json!({ "message": "Only specify either use_weight or use_length." })
    );
    assert_eq!(remaining(&service, &code).await, 1000.0);
    assert_eq!(remaining(&service, &unknown).await, 1000.0);
}

#[tokio::test]
async fn the_spool_websocket_sends_each_change_and_answers_text() {
    let (service, _) = listed().await;
    red(&service).await;
    let mut socket = socket(&service, LIST, &[]).await.expect("websocket");

    socket
        .send(tungstenite::Message::Text("hello".into()))
        .await
        .expect("send");
    let healthy = json!({ "status": "healthy" });
    until(&mut socket, |message| *message == healthy).await;

    let (status, _) = take(&service, "1", r#"{"use_weight": 10}"#).await;
    assert_eq!(status, 200);
    let (used, _) = until(&mut socket, |message| {
        about(message, "updated", 1) && message["payload"]["remaining_weight"] == 990.0
    })
    .await;
    assert_eq!(used["resource"], "spool");

    let second = red(&service).await;
    until(&mut socket, |message| about(message, "added", 2)).await;

    sql(
        &service,
        "update spools set remaining_weight_grams = 0, archived_at = now(), removed_at = now() \
         where code = $1",
        &second,
    )
    .await;
    until(&mut socket, |message| about(message, "deleted", 2)).await;
}

#[tokio::test]
async fn a_spool_s_own_websocket_sends_only_its_changes() {
    let (service, _) = listed().await;
    red(&service).await;
    red(&service).await;
    let mut socket = socket(&service, "/spool/2", &[]).await.expect("websocket");
    let mut every = socket_every(&service).await;

    // Spool 1's change is announced on its own before spool 2's, so spool 2's websocket has one
    // change with nothing of its own in it.
    take(&service, "1", r#"{"use_weight": 10}"#).await;
    until(&mut every, |message| about(message, "updated", 1)).await;
    take(&service, "2", r#"{"use_weight": 20}"#).await;
    let (_, before) = until(&mut socket, |message| {
        about(message, "updated", 2) && message["payload"]["used_weight"] == 20.0
    })
    .await;
    for message in before {
        assert_eq!(message["payload"]["id"], 2, "{message}");
    }
}

#[tokio::test]
async fn a_browser_or_an_unlisted_address_can_not_open_a_websocket() {
    let (service, _) = listed().await;
    let browser = socket(&service, LIST, &[("origin", "https://example.test")]).await;
    assert_eq!(browser.err(), Some(403));
    let unlisted = socket(
        &service,
        LIST,
        &[("x-prism3d-client-address", "192.168.1.43")],
    )
    .await;
    assert_eq!(unlisted.err(), Some(403));
}

#[tokio::test]
async fn a_websocket_ignores_binary_and_ends_when_the_client_closes_it() {
    let (service, _) = listed().await;
    let mut socket = socket_every(&service).await;

    socket
        .send(tungstenite::Message::Binary(vec![1, 2, 3].into()))
        .await
        .expect("send");
    socket
        .send(tungstenite::Message::Text("ping".into()))
        .await
        .expect("send");
    // The binary message is not answered: the first answer is the text's.
    let first = tokio::time::timeout(Duration::from_secs(10), socket.next())
        .await
        .expect("an answer in time")
        .expect("open")
        .expect("a message");
    assert_eq!(
        first,
        tungstenite::Message::Text(r#"{"status":"healthy"}"#.into())
    );

    socket
        .send(tungstenite::Message::Close(None))
        .await
        .expect("close");
    assert!(closes(&mut socket, Duration::from_secs(10)).await);
}

#[tokio::test]
async fn a_websocket_closes_when_any_spool_may_have_changed() {
    let (service, _) = listed().await;
    red(&service).await;
    let mut socket = socket_every(&service).await;

    // What the change stream says when more spools changed at once than it names.
    sqlx::query("select notify_filament_change('spools', null)")
        .execute(&service.pool)
        .await
        .expect("notify");
    assert!(closes(&mut socket, Duration::from_secs(10)).await);
}

#[tokio::test]
async fn a_websocket_closes_within_a_minute_of_its_address_leaving_the_allowlist() {
    let (service, entry) = listed().await;
    let body = json!({ "network": OTHER, "name": "Prusa MK4" });
    let (status, body) = service.post("/api/filament/spoolman/addresses", body).await;
    assert_eq!(status, 201, "{body}");
    let mut kept = socket(&service, LIST, &[("x-prism3d-client-address", OTHER)])
        .await
        .expect("websocket");
    let mut dropped = socket_every(&service).await;

    let path = format!("/api/filament/spoolman/addresses/{entry}");
    let (status, _) = service.send(Method::DELETE, &path, None).await;
    assert_eq!(status, 204);
    assert!(closes(&mut dropped, Duration::from_secs(90)).await);

    // The other websocket, opened first, was checked too, and is still open.
    kept.send(tungstenite::Message::Text("hello".into()))
        .await
        .expect("send");
    let healthy = json!({ "status": "healthy" });
    until(&mut kept, |message| *message == healthy).await;
}
