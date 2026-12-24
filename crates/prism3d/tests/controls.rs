//! Pause, resume, stop, and the light, sent through the printer's session to a fake Moonraker.

#[path = "common/mod.rs"]
mod anonymous;
use anonymous::equipment as common;

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::routing::post;
use common::App;
use common::database;
use serde_json::Value;
use serde_json::json;
use uuid::Uuid;

/// A Moonraker that records each control it receives. Its switches decide how it answers.
#[derive(Clone, Default)]
struct Printer {
    sent: Arc<Mutex<Vec<String>>>,
    has_light: Arc<AtomicBool>,
    light_on: Arc<AtomicBool>,
    refuses: Arc<AtomicBool>,
    broken: Arc<AtomicBool>,
    /// The object list comes back as something other than JSON.
    garbled: Arc<AtomicBool>,
    idle: Arc<AtomicBool>,
    live_print: Arc<AtomicBool>,
    preparing: Arc<AtomicBool>,
    /// Homed once `G28` arrives.
    homed: Arc<AtomicBool>,
    /// The extruder is hot enough to extrude.
    hot: Arc<AtomicBool>,
}

impl Printer {
    fn sent(&self) -> Vec<String> {
        self.sent.lock().unwrap().clone()
    }

    fn answer(&self, sent: String) -> StatusCode {
        self.sent.lock().unwrap().push(sent);
        if self.broken.load(Ordering::Relaxed) {
            StatusCode::INTERNAL_SERVER_ERROR
        } else if self.refuses.load(Ordering::Relaxed) {
            StatusCode::BAD_REQUEST
        } else {
            StatusCode::OK
        }
    }
}

fn moonraker(printer: Printer) -> axum::Router {
    axum::Router::new()
        .route(
            "/server/info",
            get(|| async { axum::Json(json!({"result": {"components": ["database"]}})) }),
        )
        .route("/printer/objects/list", get(objects))
        .route("/printer/objects/query", get(query))
        .route(
            "/printer/print/{action}",
            post(
                |State(printer): State<Printer>, Path(action): Path<String>| async move {
                    printer.answer(action)
                },
            ),
        )
        .route("/printer/gcode/script", post(script))
        .with_state(printer)
}

async fn objects(State(printer): State<Printer>) -> axum::response::Response {
    if printer.garbled.load(Ordering::Relaxed) {
        return "<html></html>".into_response();
    }
    let mut objects = vec![
        "print_stats",
        "virtual_sdcard",
        "extruder",
        "heater_bed",
        "toolhead",
        "fan",
        "fan_generic exhaust_fan",
    ];
    if printer.has_light.load(Ordering::Relaxed) {
        objects.push("led cavity_led");
    }
    axum::Json(json!({"result": {"objects": objects}})).into_response()
}

async fn query(State(printer): State<Printer>, uri: axum::http::Uri) -> axum::Json<Value> {
    let level = if printer.light_on.load(Ordering::Relaxed) {
        1.0
    } else {
        0.0
    };
    let job = if uri.query() == Some("print_stats") && printer.live_print.load(Ordering::Relaxed) {
        "printing"
    } else if printer.preparing.load(Ordering::Relaxed) {
        "preparing"
    } else if printer.idle.load(Ordering::Relaxed) {
        "standby"
    } else {
        "printing"
    };
    let mut status = json!({
        "print_stats": {"state": job, "filename": "bracket.gcode"},
        "virtual_sdcard": {"progress": 0.5},
        "extruder": {"temperature": 210.0},
        "heater_bed": {"temperature": 60.0},
        "fan": {"speed": 0.0},
        "fan_generic exhaust_fan": {"speed": 0.25},
        "toolhead": {
            "homed_axes": if printer.homed.load(Ordering::Relaxed) { "xyz" } else { "" },
            "extruder": "extruder",
            "position": [100.0, 100.0, 10.0, 0.0],
            "axis_minimum": [0.0, 0.0, 0.0, 0.0],
            "axis_maximum": [270.0, 270.0, 250.0, 0.0]
        }
    });
    status["extruder"]["can_extrude"] = json!(printer.hot.load(Ordering::Relaxed));
    if printer.has_light.load(Ordering::Relaxed) {
        status["led cavity_led"] = json!({"color_data": [[0.0, 0.0, 0.0, level]]});
    }
    axum::Json(json!({"result": {"status": status}}))
}

/// What Klipper is sent to turn every channel of the chamber light on.
const LIGHT_ON: &str = "SET_LED LED=cavity_led RED=1 GREEN=1 BLUE=1 WHITE=1";

async fn script(
    State(printer): State<Printer>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> StatusCode {
    let script = params.get("script").cloned().unwrap_or_default();
    printer
        .light_on
        .store(script == LIGHT_ON, Ordering::Relaxed);
    if script == "G28" {
        printer.homed.store(true, Ordering::Relaxed);
    }
    printer.answer(script)
}

/// The app with one saved U1 pointed at a fake Moonraker.
async fn workshop(db: &common::Database, printer: &Printer) -> (App, Uuid) {
    let address = common::serve_fake(moonraker(printer.clone())).await;
    let app = common::serve(db).await;
    let created: Value = reqwest::Client::new()
        .post(format!("{}/api/printers", app.url))
        .json(&json!({"name": "U1", "address": address, "model": "snapmaker-u1"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap().parse().unwrap();
    (app, id)
}

async fn control(app: &App, id: Uuid, control: &str) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{}/api/printers/{id}/controls", app.url))
        .json(&json!({ "control": control }))
        .send()
        .await
        .unwrap()
}

async fn listed_when(app: &App, ready: impl Fn(&Value) -> bool) -> Value {
    common::listed_when(app, std::time::Duration::from_secs(2), ready).await
}

#[tokio::test]
async fn unfamiliar_job_states_do_not_grant_member_control() {
    let db = database().await;
    let printer = Printer::default();
    printer.has_light.store(true, Ordering::Relaxed);
    printer.preparing.store(true, Ordering::Relaxed);
    let (app, id) = workshop(&db, &printer).await;
    listed_when(&app, |p| p["job_state"] == "preparing").await;
    let cookie = common::session_cookie(&db.host_pool, common::test_provider().id).await;
    let reply = common::client()
        .post(format!("{}/api/printers/{id}/controls", app.url))
        .header("cookie", cookie)
        .json(&json!({"control":"light_on"}))
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), 403);
    assert!(printer.sent().is_empty());
}

#[tokio::test]
async fn guest_and_restricted_controls_never_reach_the_machine() {
    let db = database().await;
    let printer = Printer::default();
    printer.has_light.store(true, Ordering::Relaxed);
    let (app, id) = workshop(&db, &printer).await;
    let provider = common::test_provider();
    let grace = common::add_profile(&db.host_pool, "Grace").await;
    let cookie = common::profile_cookie(&db.host_pool, provider.id, grace).await;
    let send = |session: &str, action: &str| {
        common::client()
            .post(format!("{}/api/printers/{id}/controls", app.url))
            .header("cookie", session)
            .header("X-Prism3D-Role", "admin")
            .json(&json!({"control":action}))
            .send()
    };
    listed_when(&app, |p| p["job_state"] == "printing").await;
    assert_eq!(send("invalid", "light_on").await.unwrap().status(), 401);
    assert_eq!(send(&cookie, "light_on").await.unwrap().status(), 403);
    assert_eq!(send(&cookie, "pause").await.unwrap().status(), 403);
    let edit = common::client()
        .delete(format!("{}/api/printers/{id}", app.url))
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(edit.status(), 403);
    printer.idle.store(true, Ordering::Relaxed);
    listed_when(&app, |p| p["job_state"] == "standby").await;
    sqlx::query("update profiles set printer_ids='{}' where id=$1")
        .bind(grace)
        .execute(&db.host_pool)
        .await
        .unwrap();
    assert_eq!(send(&cookie, "light_on").await.unwrap().status(), 403);
    assert!(printer.sent().is_empty());
    sqlx::query("update profiles set printer_ids=array[$2::uuid] where id=$1")
        .bind(grace)
        .bind(id)
        .execute(&db.host_pool)
        .await
        .unwrap();
    assert_eq!(send(&cookie, "light_on").await.unwrap().status(), 204);
    assert_eq!(printer.sent().len(), 1);
}

#[tokio::test]
async fn pause_resume_and_stop_each_send_their_print_action() {
    let db = database().await;
    let printer = Printer::default();
    let (app, id) = workshop(&db, &printer).await;
    for name in ["pause", "resume", "stop"] {
        assert_eq!(control(&app, id, name).await.status(), 204, "{name}");
    }
    assert_eq!(printer.sent(), ["pause", "resume", "cancel"]);
}

#[tokio::test]
async fn automatic_moonraker_controls_do_not_require_bambu_permission() {
    let db = database().await;
    let printer = Printer::default();
    let (app, id) = workshop(&db, &printer).await;
    let response = reqwest::Client::new()
        .post(format!("{}/api/printers/{id}/controls", app.url))
        .json(&json!({"control": "pause", "automatic": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 204);
    assert_eq!(printer.sent(), ["pause"]);
    let listed = listed_when(&app, |printer| printer["job_state"] == "printing").await;
    assert!(listed.get("developer_mode").is_none());
    assert!(listed.get("bambu_controls").is_none());
    assert!(listed.get("connection_revision").is_none());
}

#[tokio::test]
async fn a_control_the_printer_refuses_is_a_conflict() {
    let db = database().await;
    let printer = Printer::default();
    let (app, id) = workshop(&db, &printer).await;
    printer.refuses.store(true, Ordering::Relaxed);
    let refused = control(&app, id, "pause").await;
    assert_eq!(refused.status(), 409);
    assert_eq!(refused.text().await.unwrap(), r#"{"error":"refused"}"#);
}

#[tokio::test]
async fn a_printer_that_fails_to_answer_is_reported_unavailable() {
    let db = database().await;
    let printer = Printer::default();
    let (app, id) = workshop(&db, &printer).await;
    printer.broken.store(true, Ordering::Relaxed);
    let failed = control(&app, id, "stop").await;
    assert_eq!(failed.status(), 503);
    assert_eq!(failed.text().await.unwrap(), r#"{"error":"unreachable"}"#);
}

#[tokio::test]
async fn the_light_switches_the_chamber_led_and_the_card_shows_it() {
    let db = database().await;
    let printer = Printer::default();
    printer.has_light.store(true, Ordering::Relaxed);
    let (app, id) = workshop(&db, &printer).await;
    listed_when(&app, |printer| printer["light_on"] == false).await;
    assert_eq!(control(&app, id, "light_on").await.status(), 204);
    assert_eq!(
        printer.sent(),
        ["SET_LED LED=cavity_led RED=1 GREEN=1 BLUE=1 WHITE=1"]
    );
    listed_when(&app, |printer| printer["light_on"] == true).await;
    assert_eq!(control(&app, id, "light_off").await.status(), 204);
    listed_when(&app, |printer| printer["light_on"] == false).await;
}

#[tokio::test]
async fn the_light_is_unreachable_when_the_printer_lists_its_objects_unreadably() {
    let db = database().await;
    let printer = Printer::default();
    printer.has_light.store(true, Ordering::Relaxed);
    let (app, id) = workshop(&db, &printer).await;
    printer.garbled.store(true, Ordering::Relaxed);
    let failed = control(&app, id, "light_on").await;
    assert_eq!(failed.status(), 503);
    assert_eq!(
        failed.json::<Value>().await.unwrap()["error"],
        "unreachable"
    );
    assert!(printer.sent().is_empty());
}

#[tokio::test]
async fn a_printer_without_a_light_refuses_light_controls_and_shows_no_light() {
    let db = database().await;
    let printer = Printer::default();
    let (app, id) = workshop(&db, &printer).await;
    let listed = listed_when(&app, |printer| {
        printer["toolheads"]
            .as_array()
            .is_some_and(|t| !t.is_empty())
    })
    .await;
    assert_eq!(listed["light_on"], Value::Null);
    let refused = control(&app, id, "light_on").await;
    assert_eq!(refused.status(), 409);
    assert_eq!(refused.text().await.unwrap(), r#"{"error":"unsupported"}"#);
    assert!(printer.sent().is_empty());
}

#[tokio::test]
async fn an_unknown_control_or_a_printer_without_a_session_is_refused() {
    let db = database().await;
    let printer = Printer::default();
    let (app, id) = workshop(&db, &printer).await;
    assert_eq!(control(&app, id, "explode").await.status(), 422);
    assert_eq!(control(&app, Uuid::new_v4(), "pause").await.status(), 404);
    let removed = reqwest::Client::new()
        .delete(format!("{}/api/printers/{id}", app.url))
        .send()
        .await
        .unwrap();
    assert_eq!(removed.status(), 204);
    assert_eq!(control(&app, id, "pause").await.status(), 404);
    assert!(printer.sent().is_empty());
}

#[tokio::test]
async fn an_unsigned_caller_cannot_send_a_control_once_sign_in_is_required() {
    let db = database().await;
    let printer = Printer::default();
    let (_admin, id) = workshop(&db, &printer).await;
    let app = anonymous::serve(&db).await;
    sqlx::query("update sign_in_policy set required = true")
        .execute(&db.host_pool)
        .await
        .unwrap();
    assert_eq!(control(&app, id, "pause").await.status(), 401);
    assert!(printer.sent().is_empty());
}

async fn set_temperature(app: &App, id: Uuid, heater: &str, target: f64) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{}/api/printers/{id}/controls", app.url))
        .json(&json!({ "control": "set_temperature", "heater": heater, "target": target }))
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn a_temperature_is_not_set_while_the_printer_is_printing() {
    let db = database().await;
    let printer = Printer::default();
    let (app, id) = workshop(&db, &printer).await;
    listed_when(&app, |printer| printer["job_state"] == "printing").await;
    let refused = set_temperature(&app, id, "T1", 210.0).await;
    assert_eq!(refused.status(), 409);
    assert_eq!(refused.text().await.unwrap(), r#"{"error":"printing"}"#);
    assert!(printer.sent().is_empty());
}

#[tokio::test]
async fn an_idle_printer_takes_nozzle_and_bed_temperatures_within_their_limits() {
    let db = database().await;
    let printer = Printer::default();
    printer.idle.store(true, Ordering::Relaxed);
    let (app, id) = workshop(&db, &printer).await;
    let listed = listed_when(&app, |printer| printer["job_state"] == "standby").await;
    assert_eq!(listed["settable"], json!(["T1", "bed"]));
    assert_eq!(set_temperature(&app, id, "T1", 210.0).await.status(), 204);
    assert_eq!(set_temperature(&app, id, "bed", 0.0).await.status(), 204);
    let hot = set_temperature(&app, id, "T1", 999.0).await;
    assert_eq!(hot.text().await.unwrap(), r#"{"error":"out_of_range"}"#);
    let chamber = set_temperature(&app, id, "chamber", 40.0).await;
    assert_eq!(chamber.text().await.unwrap(), r#"{"error":"heater"}"#);
    assert_eq!(
        printer.sent(),
        [
            "SET_HEATER_TEMPERATURE HEATER=extruder TARGET=210",
            "SET_HEATER_TEMPERATURE HEATER=heater_bed TARGET=0"
        ]
    );
}

#[tokio::test]
async fn a_print_that_starts_after_the_last_poll_still_stops_a_temperature() {
    let db = database().await;
    let printer = Printer::default();
    printer.idle.store(true, Ordering::Relaxed);
    let address = common::serve_fake(moonraker(printer.clone())).await;
    // Polls an hour apart, so the saved state stays at the first poll's idle.
    let options = common::Options {
        sessions: prism3d::Sessions::new(std::time::Duration::from_secs(3600)),
        ..common::Options::default()
    };
    let app = common::serve_with(&db, options).await;
    let created: Value = reqwest::Client::new()
        .post(format!("{}/api/printers", app.url))
        .json(&json!({"name": "U1", "address": address, "model": "snapmaker-u1"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    listed_when(&app, |printer| printer["job_state"] == "standby").await;
    printer.idle.store(false, Ordering::Relaxed);
    let refused = set_temperature(&app, id, "T1", 210.0).await;
    assert_eq!(refused.status(), 409);
    assert_eq!(refused.text().await.unwrap(), r#"{"error":"printing"}"#);
    assert!(printer.sent().is_empty());
}

async fn set_fan(app: &App, id: Uuid, fan: &str, percent: f64) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{}/api/printers/{id}/controls", app.url))
        .json(&json!({ "control": "set_fan", "fan": fan, "percent": percent }))
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn member_fan_requires_a_live_idle_reading() {
    let db = database().await;
    let printer = Printer::default();
    printer.idle.store(true, Ordering::Relaxed);
    let (app, id) = workshop(&db, &printer).await;
    listed_when(&app, |p| {
        p["job_state"] == "standby" && p["details"]["fans"][0]["id"] == "fan"
    })
    .await;
    let cookie = common::session_cookie(&db.host_pool, common::test_provider().id).await;
    let set = || {
        common::client()
            .post(format!("{}/api/printers/{id}/controls", app.url))
            .header("cookie", &cookie)
            .json(&json!({"control":"set_fan","fan":"fan","percent":50}))
            .send()
    };
    printer.live_print.store(true, Ordering::Relaxed);
    assert_eq!(set().await.unwrap().status(), 403);
    assert!(printer.sent().is_empty());
    printer.live_print.store(false, Ordering::Relaxed);
    assert_eq!(set().await.unwrap().status(), 204);
    assert_eq!(printer.sent(), ["M106 S128"]);
}

#[tokio::test]
async fn fans_are_set_while_printing_by_the_ids_the_card_lists() {
    let db = database().await;
    let printer = Printer::default();
    let (app, id) = workshop(&db, &printer).await;
    let listed = listed_when(&app, |printer| {
        printer["job_state"] == "printing" && printer["details"]["fans"][0]["id"] == "fan"
    })
    .await;
    assert_eq!(
        listed["details"]["fans"],
        json!([
            {"label": "Part", "percent": 0.0, "id": "fan"},
            {"label": "Exhaust", "percent": 25.0, "id": "fan_generic exhaust_fan"}
        ])
    );
    assert_eq!(set_fan(&app, id, "fan", 50.0).await.status(), 204);
    assert_eq!(
        set_fan(&app, id, "fan_generic exhaust_fan", 100.0)
            .await
            .status(),
        204
    );
    assert_eq!(
        printer.sent(),
        ["M106 S128", "SET_FAN_SPEED FAN=exhaust_fan SPEED=1"]
    );
}

#[tokio::test]
async fn a_fan_the_printer_did_not_list_or_a_speed_past_100_is_refused() {
    let db = database().await;
    let printer = Printer::default();
    let (app, id) = workshop(&db, &printer).await;
    listed_when(&app, |printer| printer["details"]["fans"][0]["id"] == "fan").await;
    let unknown = set_fan(&app, id, "heater_fan hotend", 50.0).await;
    assert_eq!(unknown.status(), 422);
    assert_eq!(unknown.text().await.unwrap(), r#"{"error":"fan"}"#);
    let fast = set_fan(&app, id, "fan", 101.0).await;
    assert_eq!(fast.text().await.unwrap(), r#"{"error":"out_of_range"}"#);
    assert!(printer.sent().is_empty());
}

/// A session still polling a printer's old address once the printer points elsewhere saves
/// nothing more, so the old machine's fans cannot be written back, and the session ends.
#[tokio::test]
async fn a_session_for_an_address_the_printer_no_longer_has_saves_nothing_and_ends() {
    let db = database().await;
    let printer = Printer::default();
    let (app, id) = workshop(&db, &printer).await;
    listed_when(&app, |printer| printer["details"]["fans"][0]["id"] == "fan").await;
    machines_sql!(
        &db.pool,
        sqlx::query(
            r#"update printers set address = 'http://127.0.0.1:9',
               details = '{"fans": [{"label": "Other", "percent": 0, "id": "fan_generic other"}]}'
               where id = $1"#,
        )
        .bind(id),
        execute
    )
    .unwrap();
    for _ in 0..40 {
        if set_fan(&app, id, "fan_generic other", 50.0).await.status() == 404 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(
        set_fan(&app, id, "fan_generic other", 50.0).await.status(),
        404
    );
    let listed = listed_when(&app, |_| true).await;
    assert_eq!(listed["details"]["fans"][0]["id"], "fan_generic other");
}

async fn jog(app: &App, id: Uuid, axis: &str, distance: f64) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{}/api/printers/{id}/controls", app.url))
        .json(&json!({ "control": "jog", "axis": axis, "distance": distance }))
        .send()
        .await
        .unwrap()
}

async fn refusal(response: reqwest::Response) -> (u16, String) {
    (response.status().as_u16(), response.text().await.unwrap())
}

#[tokio::test]
async fn until_it_is_homed_an_idle_printer_takes_only_home_and_then_moves_by_a_step() {
    let db = database().await;
    let printer = Printer::default();
    printer.idle.store(true, Ordering::Relaxed);
    let (app, id) = workshop(&db, &printer).await;
    listed_when(&app, |printer| printer["details"]["motion"]["homed"] == "").await;
    assert_eq!(
        refusal(jog(&app, id, "x", 10.0).await).await,
        (409, r#"{"error":"not_homed"}"#.to_string())
    );
    assert_eq!(control(&app, id, "home").await.status(), 204);
    listed_when(&app, |printer| {
        printer["details"]["motion"]["homed"] == "xyz"
    })
    .await;
    assert_eq!(jog(&app, id, "x", -10.0).await.status(), 204);
    assert_eq!(jog(&app, id, "z", 1.0).await.status(), 204);
    assert_eq!(
        printer.sent(),
        [
            "G28",
            "SAVE_GCODE_STATE NAME=prism3d_jog\nG91\nG1 X-10 F6000\nRESTORE_GCODE_STATE NAME=prism3d_jog",
            "SAVE_GCODE_STATE NAME=prism3d_jog\nG91\nG1 Z1 F600\nRESTORE_GCODE_STATE NAME=prism3d_jog"
        ]
    );
}

#[tokio::test]
async fn a_move_past_the_build_volume_an_odd_step_or_a_cold_extrude_is_refused() {
    let db = database().await;
    let printer = Printer::default();
    printer.idle.store(true, Ordering::Relaxed);
    printer.homed.store(true, Ordering::Relaxed);
    let (app, id) = workshop(&db, &printer).await;
    listed_when(&app, |printer| {
        printer["details"]["motion"]["homed"] == "xyz"
    })
    .await;
    let out_of_range = (422, r#"{"error":"out_of_range"}"#.to_string());
    assert_eq!(refusal(jog(&app, id, "z", -50.0).await).await, out_of_range);
    assert_eq!(refusal(jog(&app, id, "x", 5.0).await).await, out_of_range);
    assert_eq!(
        refusal(jog(&app, id, "e", 10.0).await).await,
        (409, r#"{"error":"cold"}"#.to_string())
    );
    assert_eq!(
        refusal(jog(&app, id, "w", 10.0).await).await,
        (422, r#"{"error":"axis"}"#.to_string())
    );
    assert!(printer.sent().is_empty());
    printer.hot.store(true, Ordering::Relaxed);
    listed_when(&app, |printer| {
        printer["details"]["motion"]["can_extrude"] == true
    })
    .await;
    assert_eq!(jog(&app, id, "e", -10.0).await.status(), 204);
    assert_eq!(
        printer.sent()[0].lines().collect::<Vec<_>>(),
        [
            "SAVE_GCODE_STATE NAME=prism3d_jog",
            "G91",
            "G1 E-10 F300",
            "RESTORE_GCODE_STATE NAME=prism3d_jog"
        ]
    );
}

#[tokio::test]
async fn nothing_moves_or_homes_while_printing() {
    let db = database().await;
    let printer = Printer::default();
    printer.homed.store(true, Ordering::Relaxed);
    let (app, id) = workshop(&db, &printer).await;
    listed_when(&app, |printer| {
        printer["job_state"] == "printing" && printer["details"]["motion"]["homed"] == "xyz"
    })
    .await;
    let printing = (409, r#"{"error":"printing"}"#.to_string());
    assert_eq!(refusal(jog(&app, id, "y", 1.0).await).await, printing);
    assert_eq!(refusal(control(&app, id, "home").await).await, printing);
    assert!(printer.sent().is_empty());
}

/// Klipper stops a script at its first error, so after a refused move the saved G-code state is
/// put back on its own and the printer is not left moving relative to where it stopped.
#[tokio::test]
async fn a_move_klipper_refuses_still_restores_the_printers_gcode_state() {
    let db = database().await;
    let printer = Printer::default();
    printer.idle.store(true, Ordering::Relaxed);
    printer.homed.store(true, Ordering::Relaxed);
    let (app, id) = workshop(&db, &printer).await;
    listed_when(&app, |printer| {
        printer["details"]["motion"]["homed"] == "xyz"
    })
    .await;
    printer.refuses.store(true, Ordering::Relaxed);
    assert_eq!(
        refusal(jog(&app, id, "x", 10.0).await).await,
        (409, r#"{"error":"refused"}"#.to_string())
    );
    let sent = printer.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(
        sent[0].lines().collect::<Vec<_>>(),
        [
            "SAVE_GCODE_STATE NAME=prism3d_jog",
            "G91",
            "G1 X10 F6000",
            "RESTORE_GCODE_STATE NAME=prism3d_jog"
        ]
    );
    assert_eq!(sent[1], "RESTORE_GCODE_STATE NAME=prism3d_jog");
}
