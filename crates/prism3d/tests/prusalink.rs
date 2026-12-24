//! A Prusa over PrusaLink: Digest sign-in, status, the current job, and its controls.
//! The fake follows the examples in Prusa's published PrusaLink OpenAPI specification.

#[path = "common/mod.rs"]
mod anonymous;
use anonymous::equipment as common;

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::extract::Path;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::Method;
use axum::http::StatusCode;
use axum::http::Uri;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::any;
use common::App;
use common::database;
use serde_json::Value;
use serde_json::json;
use sha2::Digest as _;

const REALM: &str = "Printer API";
const SERIAL: &str = "CZPX0422X003XC01234";

fn hardware_digest() -> String {
    let mut hash = sha2::Sha256::new();
    hash.update(b"prism3d:prusa:hardware:v1\0");
    hash.update(SERIAL.as_bytes());
    hex::encode(hash.finalize())
}

/// How a printer checks its API key. Newer firmware takes `X-Api-Key`; some wants HTTP Digest,
/// as the user `maker` with the API key as the password.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Auth {
    ApiKey,
    Digest,
    Open,
}

/// A PrusaLink printer that checks every request as `auth` specifies.
#[derive(Clone)]
struct Prusa {
    auth: Auth,
    nonce: uuid::Uuid,
    password: &'static str,
    state: Arc<Mutex<&'static str>>,
    sent: Arc<Mutex<Vec<String>>>,
    job_fails: Arc<AtomicBool>,
    info: Value,
    info_fails: Arc<AtomicBool>,
    info_requests: Arc<Mutex<Vec<Auth>>>,
}

impl Prusa {
    fn new(state: &'static str) -> Self {
        Self::with(Auth::ApiKey, state)
    }

    fn with(auth: Auth, state: &'static str) -> Self {
        Self {
            auth,
            nonce: uuid::Uuid::new_v4(),
            password: "printer-password",
            state: Arc::new(Mutex::new(state)),
            sent: Arc::default(),
            job_fails: Arc::default(),
            info: json!({"nozzle_diameter": 0.4, "mmu": false, "hostname": "core-one"}),
            info_fails: Arc::default(),
            info_requests: Arc::default(),
        }
    }

    fn sent(&self) -> Vec<String> {
        self.sent.lock().unwrap().clone()
    }

    fn printing(&self) -> bool {
        matches!(*self.state.lock().unwrap(), "PRINTING" | "PAUSED")
    }
}

fn signed_in(prusa: &Prusa, headers: &HeaderMap, method: &Method, uri: &Uri) -> bool {
    match prusa.auth {
        Auth::ApiKey => {
            headers
                .get("x-api-key")
                .and_then(|value| value.to_str().ok())
                == Some(prusa.password)
        }
        Auth::Digest => digest_answered(prusa, headers, method, uri),
        Auth::Open => true,
    }
}

/// Verify the challenge and actual request before checking the Digest response.
fn digest_answered(prusa: &Prusa, headers: &HeaderMap, method: &Method, uri: &Uri) -> bool {
    let Some(header) = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Digest "))
    else {
        return false;
    };
    let Ok(mut answer) = digest_auth::AuthorizationHeader::parse(header) else {
        return false;
    };
    if answer.realm != REALM || answer.nonce != prusa.nonce.to_string() {
        return false;
    }
    if answer.algorithm.to_string() != "SHA-256"
        || answer.username != "maker"
        || answer.uri != uri.path()
    {
        return false;
    }
    let context = digest_auth::AuthContext::new_with_method(
        "maker",
        prusa.password,
        uri.path(),
        None::<&[u8]>,
        digest_auth::HttpMethod::from(method.as_str()),
    );
    let received = std::mem::take(&mut answer.response);
    answer.digest(&context);
    answer.response == received
}

fn challenge(prusa: &Prusa) -> Response {
    if prusa.auth == Auth::ApiKey {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let header = format!(
        r#"Digest realm="{REALM}", nonce="{}", algorithm=SHA-256, stale=FALSE"#,
        prusa.nonce
    );
    (StatusCode::UNAUTHORIZED, [("www-authenticate", header)]).into_response()
}

async fn api(State(prusa): State<Prusa>, method: Method, uri: Uri, headers: HeaderMap) -> Response {
    if uri.path() == "/api/v1/info" {
        let supplied = if headers.contains_key("x-api-key") {
            Auth::ApiKey
        } else if headers.contains_key("authorization") {
            Auth::Digest
        } else {
            Auth::Open
        };
        prusa.info_requests.lock().unwrap().push(supplied);
    }
    if !signed_in(&prusa, &headers, &method, &uri) {
        return challenge(&prusa);
    }
    match (method.as_str(), uri.path()) {
        ("GET", "/api/version") => axum::Json(json!({"api": "1.0.0", "version": "0.7.0", "printer": "1.3.1", "text": "PrusaLink", "firmware": "6.2.0"})).into_response(),
        ("GET", "/api/v1/status") if *prusa.state.lock().unwrap() == "OFFLINE" => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        ("GET", "/api/v1/status") => axum::Json(status(&prusa)).into_response(),
        ("GET", "/api/v1/info") if prusa.info_fails.load(Ordering::Relaxed) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        ("GET", "/api/v1/info") => axum::Json(prusa.info).into_response(),
        ("GET", "/api/v1/job") if prusa.job_fails.load(Ordering::Relaxed) => {
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
        ("GET", "/api/v1/job") if prusa.printing() => axum::Json(json!({
            "id": 420, "state": *prusa.state.lock().unwrap(), "progress": 42.0, "time_printing": 526,
            "file": {"name": "SPICE~1.GCO", "display_name": "Spice_Harvester_0.3mm_PLA.gcode", "path": "/usb",
                     "refs": {"thumbnail": "/thumb/l/usb/SPICE~1.GCO"}}
        }))
        .into_response(),
        ("GET", "/api/v1/job") => StatusCode::NO_CONTENT.into_response(),
        ("GET", "/thumb/l/usb/SPICE~1.GCO") => b"\x89PNG\r\n\x1a\nspice".as_slice().into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn status(prusa: &Prusa) -> Value {
    let state = *prusa.state.lock().unwrap();
    let mut status = json!({"printer": {"state": state, "temp_nozzle": 214.9, "target_nozzle": 215.0, "temp_bed": 59.5}});
    if prusa.printing() {
        status["printer"]["target_bed"] = json!(60);
        status["job"] =
            json!({"id": 420, "progress": 42.0, "time_remaining": 520, "time_printing": 526});
    } else if state == "IDLE" {
        status["printer"]["target_bed"] = json!(0);
    }
    status
}

/// PUT /api/v1/job/{id}/{action} and DELETE /api/v1/job/{id}, recorded as the printer saw them.
async fn job(
    State(prusa): State<Prusa>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    Path(rest): Path<String>,
) -> Response {
    if !signed_in(&prusa, &headers, &method, &uri) {
        return challenge(&prusa);
    }
    prusa.sent.lock().unwrap().push(format!("{method} {rest}"));
    let next = match (method.as_str(), rest.as_str()) {
        ("PUT", "420/pause") => "PAUSED",
        ("PUT", "420/resume") => "PRINTING",
        ("DELETE", "420") => "STOPPED",
        _ => return StatusCode::CONFLICT.into_response(),
    };
    *prusa.state.lock().unwrap() = next;
    StatusCode::NO_CONTENT.into_response()
}

fn fake(prusa: &Prusa) -> axum::Router {
    axum::Router::new()
        .route("/api/v1/job/{*rest}", any(job))
        .fallback(api)
        .with_state(prusa.clone())
}

async fn workshop(prusa: &Prusa) -> (common::Database, App, String) {
    let address = common::serve_fake(fake(prusa)).await;
    let db = database().await;
    let app = common::serve(&db).await;
    (db, app, address)
}

async fn add(app: &App, body: Value) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{}/api/printers", app.url))
        .json(&body)
        .send()
        .await
        .unwrap()
}

/// Adds a CORE One with the right password and returns its id.
async fn core_one(app: &App, address: &str) -> String {
    let created: Value = add(app, json!({"name": "Core", "address": address, "model": "prusa-core-one", "token": "printer-password"}))
        .await
        .json()
        .await
        .unwrap();
    created["id"].as_str().unwrap().to_string()
}

async fn edit(app: &App, id: &str, mut body: Value) -> reqwest::Response {
    body["name"] = json!("Renamed");
    body["model"] = json!("prusa-core-one");
    reqwest::Client::new()
        .post(format!("{}/api/printers/{id}", app.url))
        .json(&body)
        .send()
        .await
        .unwrap()
}

async fn listed_when(app: &App, ready: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..40 {
        let printers: Value = reqwest::get(format!("{}/api/printers", app.url))
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if ready(&printers[0]) {
            return printers[0].clone();
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the printer never reached the expected state");
}

async fn control(app: &App, id: &str, control: &str) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{}/api/printers/{id}/controls", app.url))
        .json(&json!({ "control": control }))
        .send()
        .await
        .unwrap()
}

async fn hardware(db: &common::Database) -> Option<String> {
    let digest: Option<Vec<u8>> = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select prusa_hardware from printers"),
        fetch_one
    )
    .unwrap();
    digest.map(hex::encode)
}

#[tokio::test]
async fn the_nozzle_lookup_also_identifies_the_printer_without_disclosing_its_serial() {
    let mut prusa = Prusa::new("IDLE");
    prusa.info["serial"] = json!(SERIAL);
    let (db, app, address) = workshop(&prusa).await;
    let id = core_one(&app, &address).await;
    let listed = listed_when(&app, |p| p["job_state"] == "standby").await;
    assert_eq!(listed["toolheads"][0]["nozzle"]["diameter"], 0.4);
    assert!(!listed.to_string().contains(SERIAL)); // allow-text-assert: the serial is absent
    assert!(listed.get("prusa_hardware").is_none());
    let stored_serial: Option<String> = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select serial from printers"),
        fetch_one
    )
    .unwrap();
    assert_eq!(stored_serial, None);
    assert_eq!(hardware(&db).await, Some(hardware_digest()));

    let same = edit(&app, &id, json!({"address": format!("http://{address}/")})).await;
    assert_eq!(same.status(), 204);
    *prusa.state.lock().unwrap() = "PRINTING";
    listed_when(&app, |p| p["job_state"] == "printing").await;
    // One unauthenticated rejection and one successful read, not another pair per poll.
    assert_eq!(
        *prusa.info_requests.lock().unwrap(),
        [Auth::Open, Auth::ApiKey]
    );
    assert_eq!(hardware(&db).await, Some(hardware_digest()));

    // A successful probe but no readings: the edit itself must forget the old identity.
    let mut replacement = Prusa::new("IDLE");
    replacement.password = "replacement-key";
    let other = fake(&replacement).route(
        "/api/v1/status",
        any(|| async { StatusCode::SERVICE_UNAVAILABLE }),
    );
    let other = common::serve_fake(other).await;
    let changed = edit(
        &app,
        &id,
        json!({"address":other, "token":replacement.password}),
    )
    .await;
    assert_eq!(changed.status(), 204);
    listed_when(&app, |p| p["status"] == "unavailable").await;
    assert_eq!(hardware(&db).await, None);
}

#[tokio::test]
async fn changing_address_never_probes_with_the_saved_key() {
    let (_db, app, address) = workshop(&Prusa::new("IDLE")).await;
    let id = core_one(&app, &address).await;
    let probes = Arc::new(Mutex::new(Vec::new()));
    let seen = probes.clone();
    let open = Prusa::with(Auth::Open, "IDLE");
    let other = fake(&open).route(
        "/api/version",
        any(move |headers: HeaderMap| async move {
            seen.lock().unwrap().push(headers);
            StatusCode::OK
        }),
    );
    let other = common::serve_fake(other).await;
    for body in [
        json!({"address":other}),
        json!({"address":other, "token":"  "}),
    ] {
        let refused = edit(&app, &id, body).await;
        assert_eq!(refused.status(), 422);
        assert_eq!(
            refused.text().await.unwrap(),
            r#"{"error":"new_prusalink_key"}"#
        );
    }
    assert!(probes.lock().unwrap().is_empty());
    let saved = listed_when(&app, |p| p["job_state"] == "standby").await;
    assert_eq!(saved["address"], format!("http://{address}"));
    assert_eq!(saved["has_token"], true);

    let refused = edit(&app, &id, json!({"address":address, "forget_token":true})).await;
    assert_eq!(refused.status(), 422);
    assert_eq!(
        refused.text().await.unwrap(),
        r#"{"error":"prusalink_key_required"}"#
    );
    let protected = fake(&open).route("/api/version", any(|| async { StatusCode::FORBIDDEN }));
    let protected = common::serve_fake(protected).await;
    let refused = edit(&app, &id, json!({"address":protected, "forget_token":true})).await;
    assert_eq!(
        refused.text().await.unwrap(),
        r#"{"error":"prusalink_key_required"}"#
    );

    let forgotten = edit(&app, &id, json!({"address":other, "forget_token":true})).await;
    assert_eq!(forgotten.status(), 204);
    let saved = listed_when(&app, |p| p["address"] == format!("http://{other}")).await;
    assert_eq!(saved["has_token"], false);
    {
        let probes = probes.lock().unwrap();
        assert_eq!(probes.len(), 1);
        assert!(!probes[0].contains_key("x-api-key"));
        assert!(!probes[0].contains_key("authorization"));
    }

    // With no key left to protect, a further move needs no explicit forget.
    let next = common::serve_fake(fake(&open)).await;
    let moved = edit(&app, &id, json!({"address":next})).await;
    assert_eq!(moved.status(), 204);
}

#[tokio::test]
async fn reconnecting_without_authenticated_info_does_not_reuse_a_hardware_match() {
    let mut prusa = Prusa::new("IDLE");
    prusa.info["serial"] = json!(SERIAL);
    let (db, app, address) = workshop(&prusa).await;
    core_one(&app, &address).await;
    listed_when(&app, |p| p["job_state"] == "standby").await;
    assert_eq!(hardware(&db).await, Some(hardware_digest()));

    *prusa.state.lock().unwrap() = "OFFLINE";
    listed_when(&app, |p| p["status"] == "unavailable").await;
    assert_eq!(hardware(&db).await, Some(hardware_digest()));
    prusa.info_fails.store(true, Ordering::Relaxed);
    *prusa.state.lock().unwrap() = "PRINTING";
    let recovered = listed_when(&app, |p| p["job_state"] == "printing").await;
    assert_eq!(prusa.info_requests.lock().unwrap().len(), 4);
    assert_eq!(hardware(&db).await, None);
    assert!(recovered.get("connection_revision").is_none());

    *prusa.state.lock().unwrap() = "OFFLINE";
    listed_when(&app, |p| p["status"] == "unavailable").await;
    prusa.info_fails.store(false, Ordering::Relaxed);
    *prusa.state.lock().unwrap() = "IDLE";
    listed_when(&app, |p| p["connection_revision"].is_string()).await;
    assert_eq!(hardware(&db).await, Some(hardware_digest()));
}

#[tokio::test]
async fn open_info_ignoring_a_supplied_key_reports_only_the_nozzle() {
    // Version and status require the saved key, but info accepts anyone.
    let router = fake(&Prusa::new("IDLE")).route(
        "/api/v1/info",
        any(|| async { axum::Json(json!({"serial": SERIAL, "nozzle_diameter": 0.6})) }),
    );
    let address = common::serve_fake(router).await;
    let (db, app) = common::serve_with_database().await;
    core_one(&app, &address).await;
    let listed = listed_when(&app, |p| p["job_state"] == "standby").await;
    assert_eq!(listed["has_token"], true);
    assert_eq!(listed["toolheads"][0]["nozzle"]["diameter"], 0.6);
    assert_eq!(hardware(&db).await, None);
}

#[tokio::test]
async fn a_redirected_info_reply_does_not_identify_the_saved_printer() {
    let router = fake(&Prusa::new("IDLE"))
        .route(
            "/api/v1/info",
            any(|| async { axum::response::Redirect::temporary("/other") }),
        )
        .route(
            "/other",
            any(|headers: HeaderMap| async move {
                if headers.contains_key("x-api-key") || headers.contains_key("authorization") {
                    return StatusCode::FORBIDDEN.into_response();
                }
                axum::Json(json!({"serial": SERIAL, "nozzle_diameter": 0.6})).into_response()
            }),
        );
    let address = common::serve_fake(router).await;
    let (db, app) = common::serve_with_database().await;
    core_one(&app, &address).await;
    let listed = listed_when(&app, |p| p["job_state"] == "standby").await;
    assert_eq!(listed["toolheads"][0]["nozzle"]["diameter"], 0.6);
    assert_eq!(hardware(&db).await, None);
}

#[tokio::test]
async fn neither_a_keyed_probe_nor_a_live_poll_follows_a_redirect_to_another_origin() {
    let contacted = Arc::new(AtomicBool::new(false));
    let seen = contacted.clone();
    let other = common::serve_fake(axum::Router::new().fallback(move || async move {
        seen.store(true, Ordering::Relaxed);
        StatusCode::OK
    }))
    .await;
    let redirect = move || async move {
        axum::response::Redirect::temporary(&format!("http://{other}/other"))
    };
    // A challenge must not switch the signed retry back to the shared client.
    let signed = redirect.clone();
    let challenge_then_redirect = move |headers: HeaderMap| async move {
        if headers.contains_key("authorization") {
            signed().await.into_response()
        } else {
            challenge(&Prusa::with(Auth::Digest, "IDLE"))
        }
    };
    let printer = Prusa::new("IDLE");
    let (_db, app) = common::serve_with_database().await;
    for probe in [any(redirect.clone()), any(challenge_then_redirect)] {
        let address = common::serve_fake(fake(&printer).route("/api/version", probe)).await;
        let body = json!({
            "name":"Core", "address":address, "model":"prusa-core-one", "token":printer.password
        });
        let refused = add(&app, body).await;
        assert_eq!(refused.status(), 422);
        assert_eq!(refused.text().await.unwrap(), r#"{"error":"unreachable"}"#);
        assert!(!contacted.load(Ordering::Relaxed));
    }

    let address = common::serve_fake(fake(&printer).route("/api/v1/status", any(redirect))).await;
    core_one(&app, &address).await;
    listed_when(&app, |p| p["status"] == "unavailable").await;
    assert!(!contacted.load(Ordering::Relaxed));
}

#[tokio::test]
async fn a_redirect_back_to_info_after_a_challenge_cannot_prove_hardware() {
    async fn info(State(seen): State<Arc<AtomicBool>>, headers: HeaderMap) -> Response {
        if !headers.contains_key("x-api-key") {
            return StatusCode::FORBIDDEN.into_response();
        }
        if !seen.swap(true, Ordering::Relaxed) {
            return axum::response::Redirect::temporary("/api/v1/info").into_response();
        }
        axum::Json(json!({"serial": SERIAL})).into_response()
    }

    let redirected = Arc::new(AtomicBool::new(false));
    let router =
        fake(&Prusa::new("IDLE")).route("/api/v1/info", any(info).with_state(redirected.clone()));
    let address = common::serve_fake(router).await;
    let (db, app) = common::serve_with_database().await;
    core_one(&app, &address).await;
    listed_when(&app, |p| p["job_state"] == "standby").await;
    assert!(redirected.load(Ordering::Relaxed));
    assert_eq!(hardware(&db).await, None);
}

#[tokio::test]
async fn neither_a_draft_serial_nor_an_open_endpoint_proves_hardware() {
    for auth in [Auth::ApiKey, Auth::Open] {
        let mut prusa = Prusa::with(auth, "IDLE");
        if auth == Auth::Open {
            prusa.info["serial"] = json!(SERIAL);
        }
        let (db, app, address) = workshop(&prusa).await;
        let token = (auth == Auth::ApiKey).then_some(prusa.password);
        let saved = add(
            &app,
            json!({"name":"Core", "model":"prusa-core-one", "address":address,
                   "serial":SERIAL, "token":token}),
        )
        .await;
        assert_eq!(saved.status(), 201);
        let listed = listed_when(&app, |p| p["job_state"] == "standby").await;
        assert_eq!(listed["toolheads"][0]["nozzle"]["diameter"], 0.4);
        assert_eq!(hardware(&db).await, None);
    }
}

#[tokio::test]
async fn a_shared_prusalink_camera_can_be_configured_at_creation_without_listing_its_token() {
    let (_db, app, address) = workshop(&Prusa::new("IDLE")).await;
    let saved = add(
        &app,
        json!({
            "name":"Core","address":address,"model":"prusa-core-one","token":"printer-password",
            "snapshot_url":"https://camera.invalid/frame?token=hidden"
        }),
    )
    .await;
    assert_eq!(saved.status(), 201);
    let printer = listed_when(&app, |_| true).await;
    assert_eq!(printer["camera"]["kind"], "snapshot");
    assert_eq!(printer["camera"]["shown"], "https://camera.invalid");
    assert!(!printer.to_string().contains("hidden")); // allow-text-assert: the token is absent
}

#[tokio::test]
async fn a_core_one_is_saved_only_once_prusalink_accepts_its_api_key() {
    let prusa = Prusa::new("PRINTING");
    let (db, app, address) = workshop(&prusa).await;
    let base = json!({"name": "Core", "address": address, "model": "prusa-core-one"});
    let missing = add(&app, base.clone()).await;
    assert_eq!(missing.status(), 422);
    assert_eq!(missing.text().await.unwrap(), r#"{"error":"token"}"#);
    let mut wrong = base.clone();
    wrong["token"] = json!("not-it");
    let refused = add(&app, wrong).await;
    assert_eq!(refused.status(), 422);
    assert_eq!(
        refused.text().await.unwrap(),
        r#"{"error":"token_refused"}"#
    );
    let saved: i64 = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select count(*) from printers"),
        fetch_one
    )
    .unwrap();
    assert_eq!(saved, 0);
    core_one(&app, &address).await;
    let protocol: String = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select protocol from printers"),
        fetch_one
    )
    .unwrap();
    assert_eq!(protocol, "prusalink");
}

#[tokio::test]
async fn a_saved_core_one_reports_its_job_and_temperatures_without_its_api_key() {
    let prusa = Prusa::new("PRINTING");
    let (_db, app, address) = workshop(&prusa).await;
    core_one(&app, &address).await;
    let listed = listed_when(&app, |printer| printer["job_name"].is_string()).await;
    assert_eq!(listed["model"]["name"], "Prusa CORE One");
    assert_eq!(listed["model"]["protocol"], "prusalink");
    assert_eq!(listed["job_state"], "printing");
    assert_eq!(listed["job_name"], "Spice_Harvester_0.3mm_PLA.gcode");
    assert_eq!(listed["job_progress"], 0.42);
    assert_eq!(listed["print_duration"], 526.0);
    assert_eq!(listed["nozzle_temp"], 214.9);
    assert_eq!(listed["bed_temp"], 59.5);
    assert_eq!(listed["light_on"], Value::Null);
    assert_eq!(listed["toolheads"][0]["nozzle"]["diameter"], 0.4);
    assert_eq!(listed["has_token"], true);
    assert!(!listed.to_string().contains("printer-password")); // allow-text-assert: the key is absent
}

#[tokio::test]
async fn the_listed_bed_target_keeps_zero_and_clears_when_no_longer_reported() {
    let prusa = Prusa::new("PRINTING");
    let (_db, app, address) = workshop(&prusa).await;
    core_one(&app, &address).await;
    let printing = listed_when(&app, |printer| printer["job_state"] == "printing").await;
    assert_eq!(printing["details"]["bed_target"], 60.0);

    *prusa.state.lock().unwrap() = "IDLE";
    let idle = listed_when(&app, |printer| printer["job_state"] == "standby").await;
    assert_eq!(idle["details"]["bed_target"], 0.0);

    *prusa.state.lock().unwrap() = "ERROR";
    let failed = listed_when(&app, |printer| printer["job_state"] == "error").await;
    assert_eq!(failed["bed_temp"], 59.5);
    assert_eq!(failed["details"]["bed_target"], Value::Null);
}

#[tokio::test]
async fn a_failed_job_name_lookup_keeps_the_rest_of_the_status() {
    let prusa = Prusa::new("PRINTING");
    prusa.job_fails.store(true, Ordering::Relaxed);
    let (_db, app, address) = workshop(&prusa).await;
    core_one(&app, &address).await;
    let listed = listed_when(&app, |printer| printer["job_state"] == "printing").await;
    assert_eq!(listed["status"], "connected");
    assert_eq!(listed["job_name"], Value::Null);
    assert_eq!(listed["job_progress"], 0.42);
    assert_eq!(listed["nozzle_temp"], 214.9);
}

#[tokio::test]
async fn a_prusa_waiting_for_a_person_or_stopped_on_an_error_shows_a_general_message_without_a_code()
 {
    let prusa = Prusa::new("ATTENTION");
    let (_db, app, address) = workshop(&prusa).await;
    core_one(&app, &address).await;
    let waiting = listed_when(&app, |printer| printer["errors"][0].is_object()).await;
    let error = &waiting["errors"][0];
    assert_eq!(waiting["job_state"], "paused");
    assert_eq!(
        (&error["message"], &error["level"]),
        (&json!("printer.needs_person"), &json!("act"))
    );
    assert!(error.get("code").is_none() && error.get("link").is_none());

    *prusa.state.lock().unwrap() = "ERROR";
    let failed = listed_when(&app, |printer| printer["job_state"] == "error").await;
    let error = &failed["errors"][0];
    assert_eq!(
        (&error["message"], &error["level"]),
        (&json!("printer.failed"), &json!("stop"))
    );
    assert!(error.get("code").is_none() && error.get("link").is_none());
}

#[tokio::test]
async fn an_idle_prusa_has_no_job() {
    let prusa = Prusa::new("IDLE");
    let (_db, app, address) = workshop(&prusa).await;
    core_one(&app, &address).await;
    let listed = listed_when(&app, |printer| printer["job_state"] == "standby").await;
    assert_eq!(listed["job_name"], Value::Null);
}

#[tokio::test]
async fn a_printer_that_wants_sha256_digest_signs_in_as_maker_with_the_api_key() {
    let mut prusa = Prusa::with(Auth::Digest, "PRINTING");
    prusa.info["serial_number"] = json!(SERIAL);
    let (db, app, address) = workshop(&prusa).await;
    let wrong = add(
        &app,
        json!({"name": "XL", "address": address, "model": "prusa-xl", "token": "not-it"}),
    )
    .await;
    assert_eq!(wrong.text().await.unwrap(), r#"{"error":"token_refused"}"#);
    let id = core_one(&app, &address).await;
    let listed = listed_when(&app, |printer| printer["job_name"].is_string()).await;
    assert_eq!(listed["job_state"], "printing");
    assert_eq!(
        prusa.info_requests.lock().unwrap().first(),
        Some(&Auth::Open)
    );
    assert_eq!(hardware(&db).await, Some(hardware_digest()));
    assert_eq!(control(&app, &id, "pause").await.status(), 204);
    assert_eq!(prusa.sent(), ["PUT 420/pause"]);
}

#[tokio::test]
async fn the_jobs_thumbnail_is_signed_for_like_any_other_request() {
    let prusa = Prusa::with(Auth::Digest, "PRINTING");
    let (_db, app, address) = workshop(&prusa).await;
    let id = core_one(&app, &address).await;
    let listed = listed_when(&app, |printer| printer["plate_image"].is_string()).await;
    let key = listed["plate_image"].as_str().unwrap();
    let url = format!("{}/api/printers/{id}/plate-image?image={key}", app.url);
    let image = reqwest::get(url).await.unwrap().bytes().await.unwrap();
    assert_eq!(image.as_ref(), b"\x89PNG\r\n\x1a\nspice");
}

#[tokio::test]
async fn pause_resume_and_stop_act_on_the_current_job() {
    let prusa = Prusa::new("PRINTING");
    let (_db, app, address) = workshop(&prusa).await;
    let id = core_one(&app, &address).await;
    for name in ["pause", "resume", "stop"] {
        assert_eq!(control(&app, &id, name).await.status(), 204, "{name}");
    }
    assert_eq!(
        prusa.sent(),
        ["PUT 420/pause", "PUT 420/resume", "DELETE 420"]
    );
    listed_when(&app, |printer| printer["job_state"] == "cancelled").await;
}

#[tokio::test]
async fn a_prusa_has_no_light_and_nothing_to_pause_when_idle() {
    let prusa = Prusa::new("IDLE");
    let (_db, app, address) = workshop(&prusa).await;
    let id = core_one(&app, &address).await;
    let light = control(&app, &id, "light_on").await;
    assert_eq!(light.status(), 409);
    assert_eq!(light.text().await.unwrap(), r#"{"error":"unsupported"}"#);
    let pause = control(&app, &id, "pause").await;
    assert_eq!(pause.status(), 409);
    assert_eq!(pause.text().await.unwrap(), r#"{"error":"refused"}"#);
    assert!(prusa.sent().is_empty());
}

#[tokio::test]
async fn a_new_api_key_is_tested_before_it_is_saved() {
    let prusa = Prusa::new("IDLE");
    let (db, app, address) = workshop(&prusa).await;
    let id = core_one(&app, &address).await;
    let edit = |token: &str| {
        reqwest::Client::new()
            .post(format!("{}/api/printers/{id}", app.url))
            .json(&json!({"name": "Core", "model": "prusa-core-one", "address": address, "token": token}))
            .send()
    };
    let refused = edit("not-it").await.unwrap();
    assert_eq!(
        refused.text().await.unwrap(),
        r#"{"error":"token_refused"}"#
    );
    let token: Option<String> = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select access_token from printers"),
        fetch_one
    )
    .unwrap();
    assert_eq!(token.as_deref(), Some("printer-password"));
    let moonraker_model = reqwest::Client::new()
        .post(format!("{}/api/printers/{id}", app.url))
        .json(&json!({"name": "Core", "model": "snapmaker-u1", "address": address}))
        .send()
        .await
        .unwrap();
    assert_eq!(moonraker_model.status(), 422);
}
