//! U1-only metadata through the local Moonraker connection and the public printer list.

use std::sync::Mutex;

use super::*;
use axum::Router;
use axum::extract::Request;
use axum::extract::WebSocketUpgrade;
use axum::extract::ws::{Message, WebSocket};
use base64::{Engine, engine::general_purpose::STANDARD};

const SERIAL: &str = "U1TEST00000000000001";
const SYSTEM_INFO: &str = "/machine/system_info";
const WEBSOCKET: &str = "/websocket";

fn metadata(product: Value, link_mode: u8) -> Router {
    Router::new()
        .route(
            SYSTEM_INFO,
            get(move || async move {
                axum::Json(json!({"result": {"system_info": {"product_info": product}}}))
            }),
        )
        .route(
            WEBSOCKET,
            get(move |upgrade: WebSocketUpgrade| async move {
                upgrade.on_upgrade(move |socket| client_info(socket, link_mode))
            }),
        )
}

async fn client_info(mut socket: WebSocket, link_mode: u8) {
    let Some(Ok(Message::Text(text))) = socket.recv().await else {
        return;
    };
    let request: Value = serde_json::from_str(&text).unwrap();
    // Only answer a read-only info call, not a notification or a mode change.
    if request["jsonrpc"] != "2.0"
        || request["method"] != "server.client_manager.info"
        || !(request["id"].is_number() || request["id"].is_string())
        || ![Value::Null, json!({}), json!([])].contains(&request["params"])
    {
        return;
    }
    let reply = json!({
        "jsonrpc": "2.0", "id": request["id"],
        "result": {"link_mode": link_mode, "access_code": "dummy", "username": "private"}
    });
    socket
        .send(Message::Text(reply.to_string().into()))
        .await
        .unwrap();
}

async fn observe(app: &App, model: &str, keyed: bool, extra: Router) -> Value {
    let state = printer_fixture(true);
    state.auth.store(keyed, Ordering::Relaxed);
    // Record before extraction so rejected requests and failed upgrades also count.
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    let record = axum::middleware::map_request(move |request: Request| {
        let path = request.uri().path();
        if matches!(path, SYSTEM_INFO | WEBSOCKET) {
            let key = request.headers().get("x-api-key").cloned();
            seen.lock().unwrap().push((path.to_owned(), key));
        }
        async move { request }
    });
    let address = common::serve_fake(moonraker_router(state).merge(extra).layer(record)).await;
    let mut body = snapmaker(&address);
    body["model"] = json!(model);
    if !keyed {
        body["token"] = json!("");
    }
    let saved = add_printer(app, "", &body).await;
    assert_eq!(saved.status(), 201);
    wait_for_job(app, "").await;
    let listed = list_printers(app, "").await;
    assert_private(&listed);
    let printers: Value = serde_json::from_str(&listed).unwrap();
    let printer = &printers[0];
    assert_eq!(printer["status"], "connected");
    assert_eq!(printer["model"]["id"], model);
    assert_eq!(printer["has_token"], keyed);
    assert!(printer["cloud_connected"].is_null());
    assert!(printer["details"]["cloud_connected"].is_null());
    let requests = requests.lock().unwrap();
    if model == "other-moonraker" {
        assert!(requests.is_empty(), "unexpected metadata calls");
    } else {
        for endpoint in [SYSTEM_INFO, WEBSOCKET] {
            assert!(requests.iter().any(|(path, _)| path == endpoint));
        }
    }
    let expected = keyed.then_some("printer-secret".as_bytes());
    for (path, key) in requests.iter() {
        assert_eq!(key.as_ref().map(|h| h.as_bytes()), expected, "{path}");
    }
    printer.clone()
}

fn assert_private(listed: &str) {
    for private in [
        SERIAL,
        "dummy",
        "private",
        "printer-secret",
        "username",
        "access_code",
        "snapmaker_hardware",
    ] {
        assert!(
            !listed.contains(private),
            "public printer list exposed {private}"
        );
    }
}

async fn hardware(db: &Database) -> Option<Vec<u8>> {
    let (digest, prusa, serial): (Option<Vec<u8>>, Option<Vec<u8>>, Option<String>) =
        crate::machines_sql!(
            &db.pool,
            sqlx::query_as("select snapmaker_hardware, prusa_hardware, serial from printers"),
            fetch_one
        )
        .unwrap();
    assert_eq!(prusa, None);
    assert_eq!(serial, None);
    digest
}

fn assert_nozzles(printer: &Value, diameters: [f64; 4]) {
    let heads = printer["toolheads"].as_array().unwrap();
    assert_eq!(heads.len(), 4);
    for (label, diameter) in ["T1", "T2", "T3", "T4"].into_iter().zip(diameters) {
        let head = heads.iter().find(|head| head["label"] == label).unwrap();
        let nozzle = &head["nozzle"];
        assert_eq!(nozzle["diameter"], diameter, "{label}");
        assert_eq!(nozzle["max_temp"], 300.0, "{label}");
        match label {
            "T1" => assert_eq!(nozzle["filament"], "PLA"),
            "T2" => assert_eq!(nozzle["filament"], "PETG"),
            _ => assert!(nozzle["filament"].is_null()),
        }
    }
}

async fn check_u1(keyed: bool, link_mode: u8, configured: &str) {
    let (db, app) = common::serve_with_database().await;
    let product = json!({
        "machine_type": "Snapmaker U1", "firmware_version": "2.0.0",
        "serial_number": SERIAL, "nozzle_diameter": [0.25, 0.6, 0.8, 0.4]
    });
    let printer = observe(&app, "snapmaker-u1", keyed, metadata(product, link_mode)).await;
    assert_eq!(printer["details"]["firmware_version"], "2.0.0");
    assert_eq!(printer["details"]["configured_mode"], configured);
    assert_nozzles(&printer, [0.25, 0.6, 0.8, 0.4]);

    let digest = hardware(&db).await.unwrap();
    assert_eq!(digest.len(), 32);
    let public = printer.to_string();
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    assert!(!public.contains(&hex));
    assert!(!public.contains(&STANDARD.encode(&digest)));
    assert!(!public.contains(&json!(digest).to_string()));
}

#[tokio::test]
async fn a_keyed_u1_reports_cloud_configuration_without_disclosing_its_identity() {
    check_u1(true, 0, "cloud").await;
}

#[tokio::test]
async fn a_keyless_u1_reports_lan_configuration_without_a_snapmaker_account() {
    check_u1(false, 1, "lan").await;
}

async fn check_fallback(model: &str, extra: Router) {
    let (db, app) = common::serve_with_database().await;
    let printer = observe(&app, model, true, extra).await;
    assert!(printer["details"]["firmware_version"].is_null());
    assert!(printer["details"]["configured_mode"].is_null());
    assert_nozzles(&printer, [0.4, 0.4, 0.6, 0.4]);
    assert_eq!(hardware(&db).await, None);
}

#[tokio::test]
async fn malformed_product_info_and_unknown_mode_leave_the_job_and_configured_nozzles() {
    let malformed = json!({
        "machine_type": "Snapmaker U1", "firmware_version": {},
        "serial_number": false, "nozzle_diameter": "unknown"
    });
    check_fallback("snapmaker-u1", metadata(malformed, 99)).await;
}

#[tokio::test]
async fn a_u1_without_metadata_endpoints_still_reports_its_job_and_nozzles() {
    check_fallback("snapmaker-u1", Router::new()).await;
}

#[tokio::test]
async fn generic_moonraker_never_requests_u1_metadata() {
    check_fallback("other-moonraker", metadata(json!({}), 0)).await;
}
