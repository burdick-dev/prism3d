use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::Uri;
use axum::response::IntoResponse;
use axum::routing::get;
use common::App;
use common::Database;
use printer_service::database::Pool;
use prism3d::Sessions;
use serde_json::Value;
use serde_json::json;
use uuid::Uuid;

#[path = "common/mod.rs"]
mod anonymous;
use anonymous::equipment as common;
#[path = "moonraker/fleet.rs"]
mod fleet;
#[path = "moonraker/print_faults.rs"]
mod print_faults;
#[path = "moonraker/u1_metadata.rs"]
mod u1_metadata;
#[path = "moonraker/webcams.rs"]
mod webcams;
#[path = "moonraker/webrtc.rs"]
mod webrtc;

#[derive(Clone)]
struct Moonraker {
    probes: Arc<AtomicUsize>,
    printing: bool,
    print_stats: Arc<tokio::sync::RwLock<Option<Value>>>,
    heaters: Arc<AtomicBool>,
    auth: Arc<AtomicBool>,
    trusted: Arc<AtomicBool>,
}

fn key_accepted(state: &Moonraker, headers: &HeaderMap) -> bool {
    !state.auth.load(Ordering::Relaxed)
        || state.trusted.load(Ordering::Relaxed)
        || headers
            .get("x-api-key")
            .and_then(|value| value.to_str().ok())
            == Some("printer-secret")
}

fn moonraker_router(state: Moonraker) -> axum::Router {
    axum::Router::new()
        .route(
            "/server/info",
            get(|State(state): State<Moonraker>| async move {
                state.probes.fetch_add(1, Ordering::Relaxed);
                let components: &[&str] = if state.auth.load(Ordering::Relaxed) {
                    &["database", "authorization"]
                } else {
                    &["database"]
                };
                axum::Json(serde_json::json!({
                    "result": {"klippy_state": "ready", "components": components}
                }))
                .into_response()
            }),
        )
        .route(
            "/printer/objects/list",
            get(
                |State(state): State<Moonraker>, headers: HeaderMap| async move {
                    if !key_accepted(&state, &headers) {
                        return axum::http::StatusCode::UNAUTHORIZED.into_response();
                    }
                    axum::Json(serde_json::json!({
                        "result": {"objects": [
                            "print_stats", "virtual_sdcard", "heater_bed", "toolhead",
                            "extruder", "extruder1", "extruder2", "extruder3",
                            "extruder_offset_calibration", "temperature_sensor cavity",
                            "print_task_config"
                        ]}
                    }))
                    .into_response()
                },
            ),
        )
        .route(
            "/printer/objects/query",
            get(
                |State(state): State<Moonraker>, headers: HeaderMap, uri: Uri| async move {
                    if !key_accepted(&state, &headers) {
                        return axum::http::StatusCode::UNAUTHORIZED.into_response();
                    }
                    if asks_for(&uri, "extruder") && !state.heaters.load(Ordering::Relaxed) {
                        return axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response();
                    }
                    let mut status = query_status(state.printing);
                    if let Some(stats) = state.print_stats.read().await.as_ref() {
                        status["result"]["status"]["print_stats"] = stats.clone();
                    }
                    axum::Json(status).into_response()
                },
            ),
        )
        .with_state(state)
}

/// Whether an object query names `object` among the objects it asks for.
fn asks_for(uri: &Uri, object: &str) -> bool {
    url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
        .any(|(name, _)| name == object)
}

/// What the fake answers to every object query: the job, the heaters, the slots, and the
/// configured nozzles.
fn query_status(printing: bool) -> serde_json::Value {
    let filename = if printing { "bracket.gcode" } else { "" };
    let job = if printing { "printing" } else { "standby" };
    serde_json::json!({
        "result": {
            "status": {
                "print_stats": {"state": job, "filename": filename, "print_duration": 1200.0},
                "virtual_sdcard": {"progress": if printing { 0.4 } else { 0.0 }},
                "extruder": {"temperature": 22.0, "target": 0.0},
                "extruder1": {"temperature": if printing { 210.0 } else { 23.0 }, "target": 210.0},
                "extruder2": {"temperature": 21.0, "target": 0.0},
                "extruder3": {"temperature": 21.0, "target": 0.0},
                "toolhead": {"extruder": "extruder1"},
                "heater_bed": {"temperature": 60.0},
                "temperature_sensor cavity": {"temperature": 35.0},
                "configfile": {"settings": {
                    "extruder": {"nozzle_diameter": 0.4, "max_temp": 300.0},
                    "extruder1": {"nozzle_diameter": 0.4, "max_temp": 300.0},
                    "extruder2": {"nozzle_diameter": 0.6, "max_temp": 300.0},
                    "extruder3": {"nozzle_diameter": 0.4, "max_temp": 300.0}
                }},
                "print_task_config": {
                    "filament_exist": [true, true, false, false],
                    "filament_type": ["PLA", "PETG", "NONE", "NONE"],
                    "filament_color_rgba": ["FF8800FF", "202020FF", "FFFFFFFF", "FFFFFFFF"]
                }
            }
        }
    })
}

/// A running fake Moonraker and the switches that change its answers.
struct FakeMoonraker {
    address: String,
    probes: Arc<AtomicUsize>,
    print_stats: Arc<tokio::sync::RwLock<Option<Value>>>,
    heaters: Arc<AtomicBool>,
    auth: Arc<AtomicBool>,
    trusted: Arc<AtomicBool>,
}

fn printer_fixture(printing: bool) -> Moonraker {
    Moonraker {
        probes: Arc::new(AtomicUsize::new(0)),
        printing,
        print_stats: Arc::default(),
        heaters: Arc::new(AtomicBool::new(true)),
        auth: Arc::new(AtomicBool::new(true)),
        trusted: Arc::new(AtomicBool::new(false)),
    }
}

/// A fake Moonraker that requires the key `printer-secret`.
async fn fake_moonraker(printing: bool) -> FakeMoonraker {
    let state = printer_fixture(printing);
    FakeMoonraker {
        probes: state.probes.clone(),
        print_stats: state.print_stats.clone(),
        heaters: state.heaters.clone(),
        auth: state.auth.clone(),
        trusted: state.trusted.clone(),
        address: common::serve_fake(moonraker_router(state)).await,
    }
}

/// The app with sign-in required, and a session cookie for its one provider.
async fn signed_in_app(db: &Database) -> (App, String) {
    let provider = common::test_provider();
    sqlx::query("update sign_in_policy set required = true")
        .execute(&db.host_pool)
        .await
        .unwrap();
    let options = common::Options {
        providers: vec![provider.clone()],
        ..common::Options::default()
    };
    (
        anonymous::serve_with(db, options).await,
        common::admin_cookie(&db.host_pool, provider.id).await,
    )
}

async fn add_printer(app: &App, cookie: &str, body: &Value) -> reqwest::Response {
    let request = common::client().post(format!("{}/api/printers", app.url));
    let request = if cookie.is_empty() {
        request
    } else {
        request.header("cookie", cookie)
    };
    request.json(body).send().await.unwrap()
}

async fn list_printers(app: &App, cookie: &str) -> String {
    let request = common::client().get(format!("{}/api/printers", app.url));
    let request = if cookie.is_empty() {
        request
    } else {
        request.header("cookie", cookie)
    };
    request.send().await.unwrap().text().await.unwrap()
}

async fn printers_with_address(pool: &Pool) -> i64 {
    machines_sql!(
        pool,
        sqlx::query_scalar("select count(*) from printers where address is not null"),
        fetch_one
    )
    .unwrap()
}

fn snapmaker(address: &str) -> Value {
    json!({ "name": "Snapmaker", "address": address, "token": "printer-secret", "model": "snapmaker-u1" })
}

/// The printer called Snapmaker in a printer list.
fn snapmaker_in(list: &str) -> Option<Value> {
    let printers: Vec<Value> = serde_json::from_str(list).ok()?;
    printers
        .into_iter()
        .find(|printer| printer["name"] == "Snapmaker")
}

/// Whether the printer shows the fake's job: its file, and the printing toolhead at 210 degrees.
fn shows_job(printer: &Value) -> bool {
    let hot = |toolhead: &Value| toolhead["temperature"] == 210.0;
    printer["job_name"] == "bracket.gcode"
        && printer["toolheads"]
            .as_array()
            .is_some_and(|toolheads| toolheads.iter().any(hot))
}

/// Waits until the printer list shows the fake's job, and gives every list read on the way.
async fn lists_until_job(app: &App, cookie: &str) -> Vec<String> {
    let mut lists = Vec::new();
    for _ in 0..20 {
        let list = list_printers(app, cookie).await;
        let seen = snapmaker_in(&list).is_some_and(|printer| shows_job(&printer));
        lists.push(list);
        if seen {
            return lists;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the printer list never showed the job: {lists:?}");
}

/// Waits until the printer list shows the fake's job.
async fn wait_for_job(app: &App, cookie: &str) {
    lists_until_job(app, cookie).await;
}

#[tokio::test]
async fn an_unsigned_caller_cannot_add_edit_or_remove_a_printer() {
    let db = common::database().await;
    let (app, _cookie) = signed_in_app(&db).await;
    let client = common::client();
    let unsigned = client
        .post(format!("{}/api/printers", app.url))
        .json(
            &json!({ "name": "Snapmaker", "address": "printer.local", "token": "printer-secret" }),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(unsigned.status(), 401);
    let unsigned_remove = client
        .delete(format!("{}/api/printers/{}", app.url, Uuid::new_v4()))
        .send()
        .await
        .unwrap();
    assert_eq!(unsigned_remove.status(), 401);
    let unsigned_edit = client
        .post(format!("{}/api/printers/{}", app.url, Uuid::new_v4()))
        .json(&json!({ "name": "x", "model": "snapmaker-u1", "address": "printer.local" }))
        .send()
        .await
        .unwrap();
    assert_eq!(unsigned_edit.status(), 401);
}

#[tokio::test]
async fn a_form_post_is_refused_as_a_cross_site_request() {
    let db = common::database().await;
    let (app, cookie) = signed_in_app(&db).await;
    // A form post is a cross-site request a browser sends without asking; it is refused.
    let form_post = common::client()
        .post(format!("{}/api/printers", app.url))
        .header("cookie", &cookie)
        .form(&[("name", "Snapmaker"), ("address", "127.0.0.1:9")])
        .send()
        .await
        .unwrap();
    assert_eq!(form_post.status(), 415);
}

#[tokio::test]
async fn an_unreachable_printer_is_reported_and_not_saved() {
    let db = common::database().await;
    let (app, cookie) = signed_in_app(&db).await;
    let body = json!({ "name": "Snapmaker", "address": "127.0.0.1:9", "token": "nope" });
    let json_rejected = add_printer(&app, &cookie, &body).await;
    assert_eq!(json_rejected.status(), 422);
    assert_eq!(
        json_rejected.text().await.unwrap(),
        "{\"error\":\"unreachable\"}"
    );
    assert_eq!(printers_with_address(&db.pool).await, 0);
}

#[tokio::test]
async fn an_address_that_is_not_a_printer_host_is_refused_and_not_saved() {
    let db = common::database().await;
    let (app, cookie) = signed_in_app(&db).await;
    let refused = add_printer(&app, &cookie, &snapmaker("ftp://printer.local")).await;
    assert_eq!(refused.status(), 422);
    assert_eq!(refused.json::<Value>().await.unwrap()["error"], "address");
    assert_eq!(printers_with_address(&db.pool).await, 0);
}

#[tokio::test]
async fn a_printer_that_answers_with_something_other_than_json_is_unreachable() {
    let db = common::database().await;
    let (app, cookie) = signed_in_app(&db).await;
    let page = axum::Router::new().route("/server/info", get(|| async { "<html></html>" }));
    let address = common::serve_fake(page).await;
    let refused = add_printer(&app, &cookie, &snapmaker(&address)).await;
    assert_eq!(refused.status(), 422);
    assert_eq!(
        refused.json::<Value>().await.unwrap()["error"],
        "unreachable"
    );
    assert_eq!(printers_with_address(&db.pool).await, 0);
}

#[tokio::test]
async fn a_printer_that_requires_a_key_is_not_saved_without_one() {
    let db = common::database().await;
    let moonraker = fake_moonraker(true).await;
    let (app, cookie) = signed_in_app(&db).await;
    let body = json!({ "name": "Snapmaker", "address": &moonraker.address, "token": "" });
    let needs_key = add_printer(&app, &cookie, &body).await;
    assert_eq!(needs_key.status(), 422);
    assert_eq!(needs_key.text().await.unwrap(), "{\"error\":\"token\"}");
    assert_eq!(printers_with_address(&db.pool).await, 0);
}

#[tokio::test]
async fn a_rejected_api_key_is_reported_as_refused() {
    let db = common::database().await;
    let moonraker = fake_moonraker(true).await;
    let (app, cookie) = signed_in_app(&db).await;
    let body = json!({ "name": "Snapmaker", "address": &moonraker.address, "token": "wrong" });
    let wrong_key = add_printer(&app, &cookie, &body).await;
    assert_eq!(wrong_key.status(), 422);
    assert_eq!(
        wrong_key.text().await.unwrap(),
        "{\"error\":\"token_refused\"}"
    );
}

#[tokio::test]
async fn an_unknown_printer_model_is_refused() {
    let db = common::database().await;
    let moonraker = fake_moonraker(true).await;
    let (app, cookie) = signed_in_app(&db).await;
    let mut body = snapmaker(&moonraker.address);
    body["model"] = "not-a-model".into();
    let unknown_model = add_printer(&app, &cookie, &body).await;
    assert_eq!(unknown_model.status(), 422);
}

#[tokio::test]
async fn the_printer_models_start_with_the_snapmaker_u1() {
    let db = common::database().await;
    let (app, cookie) = signed_in_app(&db).await;
    let models: Value = common::client()
        .get(format!("{}/api/printer-models", app.url))
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(models[0]["id"], "snapmaker-u1");
    assert_eq!(models[0]["drawing"], "toolchanger");
}

#[tokio::test]
async fn the_model_catalog_lists_canonical_brands_or_explicit_null() {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let models: Vec<Value> = common::client()
        .get(format!("{}/api/printer-models", app.url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    for (id, brand) in [
        ("snapmaker-u1", json!("Snapmaker")),
        ("prusa-core-one", json!("Prusa")),
        ("bambu-h2d", json!("Bambu Lab")),
        ("other-moonraker", Value::Null),
    ] {
        let model = models.iter().find(|model| model["id"] == id).unwrap();
        assert_eq!(model.get("brand"), Some(&brand), "{id}");
    }
}

#[tokio::test]
async fn a_saved_printer_reports_its_job_without_showing_its_key() {
    let db = common::database().await;
    let moonraker = fake_moonraker(true).await;
    let (app, cookie) = signed_in_app(&db).await;
    let saved = add_printer(&app, &cookie, &snapmaker(&moonraker.address)).await;
    assert_eq!(saved.status(), 201);
    for list in lists_until_job(&app, &cookie).await {
        assert!(!list.contains("printer-secret")); // allow-text-assert: proves the printer's key is absent from the listing
    }
}

#[tokio::test]
async fn a_saved_snapmaker_lists_its_toolheads_chamber_and_slots() {
    let db = common::database().await;
    let moonraker = fake_moonraker(true).await;
    let (app, cookie) = signed_in_app(&db).await;
    let saved = add_printer(&app, &cookie, &snapmaker(&moonraker.address)).await;
    assert_eq!(saved.status(), 201);
    wait_for_job(&app, &cookie).await;
    let listed: Value = serde_json::from_str(&list_printers(&app, &cookie).await).unwrap();
    let u1 = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|printer| printer["name"] == "Snapmaker")
        .unwrap();
    assert_eq!(u1["model"]["name"], "Snapmaker U1");
    assert_eq!(u1["toolheads"].as_array().unwrap().len(), 4);
    assert_eq!(u1["toolheads"][1]["active"], true);
    assert_eq!(u1["toolheads"][1]["temperature"], 210.0);
    assert_eq!(u1["toolheads"][2]["nozzle"]["diameter"], 0.6);
    assert_eq!(u1["toolheads"][0]["nozzle"]["max_temp"], 300.0);
    assert_eq!(u1["chamber_temp"], 35.0);
    assert_eq!(u1["print_duration"], 1200.0);
    assert_eq!(u1["slots"][0]["material"], "PLA");
    assert_eq!(u1["slots"][2]["loaded"], false);
}

#[tokio::test]
async fn a_printer_without_authorization_is_saved_keyless_as_a_generic_moonraker() {
    let db = common::database().await;
    let moonraker = fake_moonraker(true).await;
    let (app, cookie) = signed_in_app(&db).await;
    moonraker.auth.store(false, Ordering::Relaxed);
    let body = json!({ "name": "Open", "address": &moonraker.address, "token": "" });
    let open = add_printer(&app, &cookie, &body).await;
    assert_eq!(open.status(), 201);
    let stored: Option<String> = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select access_token from printers where name = 'Open'"),
        fetch_one
    )
    .unwrap();
    assert_eq!(stored, None);
    let generic: Option<String> = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select model from printers where name = 'Open'"),
        fetch_one
    )
    .unwrap();
    assert_eq!(generic.as_deref(), Some("other-moonraker"));
}

#[tokio::test]
async fn a_printer_that_trusts_this_client_is_saved_without_a_key() {
    let db = common::database().await;
    let moonraker = fake_moonraker(true).await;
    let (app, cookie) = signed_in_app(&db).await;
    moonraker.auth.store(true, Ordering::Relaxed);
    moonraker.trusted.store(true, Ordering::Relaxed);
    let body = json!({ "name": "Trusted", "address": &moonraker.address, "token": "" });
    let trusted_printer = add_printer(&app, &cookie, &body).await;
    assert_eq!(trusted_printer.status(), 201);
    let stored: Option<String> = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select access_token from printers where name = 'Trusted'"),
        fetch_one
    )
    .unwrap();
    assert_eq!(stored, None);
}

#[tokio::test]
async fn a_printer_keeps_its_last_readings_when_its_heaters_stop_answering() {
    let db = common::database().await;
    let moonraker = fake_moonraker(true).await;
    let (app, cookie) = signed_in_app(&db).await;
    let saved = add_printer(&app, &cookie, &snapmaker(&moonraker.address)).await;
    assert_eq!(saved.status(), 201);
    wait_for_job(&app, &cookie).await;
    moonraker.heaters.store(false, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let kept = snapmaker_in(&list_printers(&app, &cookie).await).unwrap();
    assert_eq!(kept["toolheads"][1]["temperature"], 210.0);
    assert_eq!(kept["bed_temp"], 60.0);
    assert_eq!(kept["chamber_temp"], 35.0);
    assert_eq!(kept["slots"][1]["material"], "PETG");
}

#[tokio::test]
async fn a_failed_printer_query_is_not_an_empty_workshop() {
    let db = common::database().await;
    let provider = common::test_provider();
    // Break the list query without dropping views that depend on this column.
    machines_sql!(
        &db.pool,
        sqlx::query("alter table printers rename column address to address_moved"),
        execute
    )
    .unwrap();
    let app = common::serve_with(
        &db,
        common::Options {
            sessions: Sessions::default(),
            providers: vec![provider.clone()],
            ..Default::default()
        },
    )
    .await;
    let cookie = common::session_cookie(&db.host_pool, provider.id).await;
    for path in ["/api/printers", "/"] {
        let response = common::client()
            .get(format!("{}{path}", app.url))
            .header("cookie", &cookie)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 500, "{path}");
        // An internal failure answers with no body: neither the empty workshop nor the database's words.
        assert_eq!(response.text().await.unwrap(), "", "{path}");
    }
}

/// The app with one saved Snapmaker U1, behind a fake Moonraker that requires its key.
struct Saved {
    app: App,
    moonraker: String,
    id: Uuid,
}

async fn saved_printer(db: &Database) -> Saved {
    let moonraker = fake_moonraker(false).await.address;
    let app = common::serve(db).await;
    let mut body = snapmaker(&moonraker);
    body["name"] = "U1".into();
    let created: Value = common::client()
        .post(format!("{}/api/printers", app.url))
        .json(&body)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap().parse().unwrap();
    Saved { app, moonraker, id }
}

fn edit_body(name: &str, address: &str) -> Value {
    json!({ "name": name, "model": "snapmaker-u1", "address": address })
}

async fn edit(app: &App, id: Uuid, body: &Value) -> reqwest::Response {
    common::client()
        .post(format!("{}/api/printers/{id}", app.url))
        .json(body)
        .send()
        .await
        .unwrap()
}

async fn remove(app: &App, id: Uuid) -> reqwest::Response {
    common::client()
        .delete(format!("{}/api/printers/{id}", app.url))
        .send()
        .await
        .unwrap()
}

async fn token_of(pool: &Pool, id: Uuid) -> Option<String> {
    machines_sql!(
        pool,
        sqlx::query_scalar("select access_token from printers where id = $1").bind(id),
        fetch_one
    )
    .unwrap()
}

#[tokio::test]
async fn a_saved_key_is_reported_but_never_listed() {
    let db = common::database().await;
    let saved = saved_printer(&db).await;
    let listed = common::client()
        .get(format!("{}/api/printers", saved.app.url))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let printers: Value = serde_json::from_str(&listed).unwrap();
    assert_eq!(printers[0]["has_token"], true);
    assert!(!listed.contains("printer-secret")); // allow-text-assert: proves the printer's key is absent from the listing
}

#[tokio::test]
async fn a_rename_and_a_new_model_keep_the_saved_key() {
    let db = common::database().await;
    let Saved { app, moonraker, id } = saved_printer(&db).await;
    let mut renamed = edit_body("Bench", &moonraker);
    renamed["model"] = "other-moonraker".into();
    assert_eq!(edit(&app, id, &renamed).await.status(), 204);
    let (name, model): (String, String) = machines_sql!(
        &db.pool,
        sqlx::query_as("select name, model from printers where id = $1").bind(id),
        fetch_one
    )
    .unwrap();
    assert_eq!(
        (name.as_str(), model.as_str()),
        ("Bench", "other-moonraker")
    );
    assert_eq!(
        token_of(&db.pool, id).await.as_deref(),
        Some("printer-secret")
    );
}

async fn plant_fan(pool: &Pool, id: Uuid) {
    machines_sql!(
        pool,
        sqlx::query(
            r#"update printers
               set details = '{"fans": [{"label": "Old", "percent": 0, "id": "fan_generic old"}]}'
               where id = $1"#,
        )
        .bind(id),
        execute
    )
    .unwrap();
}

async fn has_planted_fan(pool: &Pool, id: Uuid) -> bool {
    let details: Option<sqlx::types::Json<Value>> = machines_sql!(
        pool,
        sqlx::query_scalar("select details from printers where id = $1").bind(id),
        fetch_one
    )
    .unwrap();
    details
        .as_ref()
        .and_then(|details| details["fans"].as_array())
        .is_some_and(|fans| fans.iter().any(|fan| fan["id"] == "fan_generic old"))
}

/// A printer moved to a new address may be another machine, so fans read from the old one
/// cannot be set on it.
#[tokio::test]
async fn a_new_address_forgets_the_fans_read_from_the_old_one() {
    let db = common::database().await;
    let Saved { app, moonraker, id } = saved_printer(&db).await;
    plant_fan(&db.pool, id).await;
    let port = moonraker.rsplit(':').next().unwrap();
    let moved = edit(&app, id, &edit_body("Bench", &format!("localhost:{port}"))).await;
    assert_eq!(moved.status(), 204);
    assert!(!has_planted_fan(&db.pool, id).await);
}

#[tokio::test]
async fn a_new_address_is_tested_and_a_refusal_changes_nothing() {
    let db = common::database().await;
    let Saved { app, moonraker, id } = saved_printer(&db).await;
    let moved = edit(&app, id, &edit_body("Bench", "127.0.0.1:9")).await;
    assert_eq!(moved.status(), 422);
    assert_eq!(moved.text().await.unwrap(), "{\"error\":\"unreachable\"}");
    let address: String = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select address from printers where id = $1").bind(id),
        fetch_one
    )
    .unwrap();
    assert_eq!(address, format!("http://{moonraker}"));
}

#[tokio::test]
async fn an_edit_to_an_address_that_is_not_a_printer_host_is_refused_and_changes_nothing() {
    let db = common::database().await;
    let Saved { app, moonraker, id } = saved_printer(&db).await;
    let moved = edit(&app, id, &edit_body("Bench", "ftp://printer.local")).await;
    assert_eq!(moved.status(), 422);
    assert_eq!(moved.json::<Value>().await.unwrap()["error"], "address");
    let address: String = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select address from printers where id = $1").bind(id),
        fetch_one
    )
    .unwrap();
    assert_eq!(address, format!("http://{moonraker}"));
}

#[tokio::test]
async fn forgetting_the_key_is_refused_while_moonraker_requires_one() {
    let db = common::database().await;
    let Saved { app, moonraker, id } = saved_printer(&db).await;
    let mut forget = edit_body("Bench", &moonraker);
    forget["forget_token"] = true.into();
    let forgot = edit(&app, id, &forget).await;
    assert_eq!(forgot.status(), 422);
    assert_eq!(forgot.text().await.unwrap(), "{\"error\":\"token\"}");
    assert_eq!(
        token_of(&db.pool, id).await.as_deref(),
        Some("printer-secret")
    );
}

#[tokio::test]
async fn a_wrong_new_key_is_refused_and_a_right_one_is_kept() {
    let db = common::database().await;
    let Saved { app, moonraker, id } = saved_printer(&db).await;
    let mut wrong = edit_body("Bench", &moonraker);
    wrong["token"] = "nope".into();
    let refused = edit(&app, id, &wrong).await;
    assert_eq!(refused.status(), 422);
    assert_eq!(
        refused.text().await.unwrap(),
        "{\"error\":\"token_refused\"}"
    );
    let mut right = edit_body("Bench", &moonraker);
    right["token"] = "printer-secret".into();
    assert_eq!(edit(&app, id, &right).await.status(), 204);
}

#[tokio::test]
async fn an_edit_to_an_unknown_model_or_a_missing_printer_is_refused() {
    let db = common::database().await;
    let Saved { app, moonraker, id } = saved_printer(&db).await;
    let mut unknown = edit_body("Bench", &moonraker);
    unknown["model"] = "not-a-model".into();
    assert_eq!(edit(&app, id, &unknown).await.status(), 422);
    let missing = edit(&app, Uuid::new_v4(), &edit_body("Bench", &moonraker)).await;
    assert_eq!(missing.status(), 404);
}

#[tokio::test]
async fn a_printer_with_job_history_is_removed_and_its_jobs_are_kept() {
    let db = common::database().await;
    let Saved { app, id, .. } = saved_printer(&db).await;
    let job = Uuid::new_v4();
    machines_sql!(
        &db.pool,
        sqlx::query("insert into jobs (id, printer_id, printer_name) values ($1, $2, 'U1')")
            .bind(job)
            .bind(id),
        execute
    )
    .unwrap();
    let removed = remove(&app, id).await;
    assert_eq!(removed.status(), 204);
    assert!(!app.state.printer.sessions().is_watching(id));
    let kept: (Option<Uuid>, bool) = machines_sql!(
        &db.pool,
        sqlx::query_as("select printer_id, ended_at is not null from jobs"),
        fetch_one
    )
    .unwrap();
    assert_eq!(kept, (None, true));
}

#[tokio::test]
async fn a_delete_that_fails_for_another_reason_keeps_the_session() {
    let db = common::database().await;
    let Saved { app, id, .. } = saved_printer(&db).await;
    machines_sql!(
        &db.pool,
        sqlx::query("alter table printers rename to printers_moved"),
        execute
    )
    .unwrap();
    let failed = remove(&app, id).await;
    assert_eq!(failed.status(), 500);
    assert!(app.state.printer.sessions().is_watching(id));
    machines_sql!(
        &db.pool,
        sqlx::query("alter table printers_moved rename to printers"),
        execute
    )
    .unwrap();
    assert!(app.state.printer.sessions().is_watching(id));
}

#[tokio::test]
async fn removal_stops_the_session_before_it_answers() {
    let db = common::database().await;
    let Saved { app, id, .. } = saved_printer(&db).await;
    assert!(app.state.printer.sessions().is_watching(id));
    let removed = remove(&app, id).await;
    assert_eq!(removed.status(), 204);
    assert!(!app.state.printer.sessions().is_watching(id));
    let count: i64 = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select count(*) from printers"),
        fetch_one
    )
    .unwrap();
    assert_eq!(count, 0);
    let again = remove(&app, id).await;
    assert_eq!(again.status(), 404);
}

#[tokio::test]
async fn an_edit_of_a_removed_printer_is_not_saved_and_starts_no_session() {
    let db = common::database().await;
    let Saved { app, id, .. } = saved_printer(&db).await;
    assert_eq!(remove(&app, id).await.status(), 204);
    let gone = edit(&app, id, &edit_body("Bench", "127.0.0.1:9")).await;
    assert_eq!(gone.status(), 404);
    assert!(!app.state.printer.sessions().is_watching(id));
}

#[tokio::test]
async fn a_session_ends_when_its_printer_row_is_gone() {
    let db = common::database().await;
    let id = Uuid::new_v4();
    machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into printers (id, name, protocol, address, status)
             values ($1, 'Ghost', 'moonraker', 'http://127.0.0.1:9', 'connected')",
        )
        .bind(id),
        execute
    )
    .unwrap();
    let sessions = Sessions::new(Duration::from_millis(20));
    prism3d::resume(&db.pool, &reqwest::Client::new(), &sessions)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        sessions.is_watching(id),
        "a printer that still exists stays watched"
    );
    // A removal that raced an edit leaves a session with no row behind it.
    machines_sql!(
        &db.pool,
        sqlx::query("delete from printers where id = $1").bind(id),
        execute
    )
    .unwrap();
    let mut ended = false;
    for _ in 0..50 {
        if !sessions.is_watching(id) {
            ended = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(ended);
}
