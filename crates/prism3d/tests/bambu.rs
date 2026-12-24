//! A Bambu printer over its local MQTT broker: TLS, the `bblp` user with the LAN access code,
//! the report and request topics, Developer Mode, status, and controls. An in-process broker
//! with a serial-bound certificate issued by the test CA stands in for the printer's own.

#[path = "common/mod.rs"]
mod anonymous;
use anonymous::equipment as common;
#[path = "bambu/developer_mode.rs"]
mod developer_mode;
#[path = "bambu/mqtt.rs"]
mod mqtt;
#[path = "bambu/observation_order.rs"]
mod observation_order;
#[path = "common/plate_camera.rs"]
mod plate_camera;
#[path = "bambu/pre_print.rs"]
mod pre_print;
#[path = "bambu/recovery.rs"]
mod recovery;
#[path = "bambu/usage_feed.rs"]
mod usage_feed;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::App;
use common::database;
use serde_json::json;
use serde_json::{Map, Value};

const SERIAL: &str = "00M09A350100123";
const CODE: &str = "12345678";

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// What the fake printer reports, and the requests it has received.
#[derive(Clone)]
struct Printer {
    print: Arc<tokio::sync::Mutex<Map<String, Value>>>,
    sent: Arc<tokio::sync::Mutex<Vec<String>>>,
    status_requests: Arc<AtomicUsize>,
}

impl Printer {
    fn printing(developer_mode: bool) -> Self {
        let fun = if developer_mode {
            "41C18FFF"
        } else {
            "61C18FFF"
        };
        let print = [
            ("fun", json!(fun)),
            ("gcode_state", json!("RUNNING")),
            ("subtask_name", json!("Benchy")),
            ("mc_percent", json!(42)),
            ("mc_remaining_time", json!(37)),
            ("nozzle_temper", json!(219.5)),
            ("nozzle_target_temper", json!(220.0)),
            ("bed_temper", json!(55.0)),
            ("chamber_temper", json!(31.0)),
            ("lights_report", json!([{"node": "chamber_light", "mode": "off"}])),
            ("wifi_signal", json!("-56dBm")),
            ("home_flag", json!(0x0080_0000)),
            ("layer_num", json!(12)),
            ("total_layer_num", json!(240)),
            ("cooling_fan_speed", json!("15")),
            ("big_fan1_speed", json!("0")),
            ("hms", json!([{"attr": 0x0300_0100, "code": 0x0002_0001}])),
            ("ams", json!({"ams": [{"id": "0", "info": "1001", "humidity_raw": "34", "temp": "21.9", "tray": [
                {"id": "0", "tray_type": "PLA", "tray_color": "FF8800FF", "remain": 94, "tray_info_idx": "GFA00"},
                {"id": "1", "tray_type": "", "tray_color": "00000000"}
            ]}]})),
        ]
        .into_iter()
        .map(|(field, value)| (field.to_owned(), value))
        .collect();
        Self {
            print: Arc::new(tokio::sync::Mutex::new(print)),
            sent: Arc::default(),
            status_requests: Arc::default(),
        }
    }

    /// An H2-style printer instead: its fans in an air duct, set with `set_fan`, and homing and
    /// jogging by command (`fun` bits 32 and 38).
    async fn with_air_duct(self) -> Self {
        self.set_print([
            ("fun", json!("4141C18FFF")),
            ("cfg", json!("0")),
            ("aux", json!("0")),
            ("stat", json!("0")),
            (
                "device",
                json!({"airduct": {"modeCur": 0, "modeList": [
                {"modeId": 0, "ctrl": [0x10, 0x20]}, {"modeId": 1, "ctrl": [0x20]}
            ], "parts": [{"id": 0x10, "state": 0}, {"id": 0x20, "state": 40}]}}),
            ),
        ])
        .await;
        self
    }

    async fn set_print<'a>(&self, fields: impl IntoIterator<Item = (&'a str, Value)>) {
        self.print.lock().await.extend(
            fields
                .into_iter()
                .map(|(field, value)| (field.to_owned(), value)),
        );
    }

    async fn sent(&self) -> Vec<String> {
        self.sent.lock().await.clone()
    }

    /// Answers one request the way a printer does: a full report for `pushall`, after an update
    /// already on its way, and a partial report with the changed field for a control.
    /// This runs on the broker fixture's worker thread, not a Tokio executor.
    fn answer(&self, request: &Value) -> Vec<Value> {
        if request.pointer("/pushing/command") == Some(&json!("pushall")) {
            self.status_requests.fetch_add(1, Ordering::Relaxed);
            let update = json!({"print": {"mc_percent": 42}});
            let print = self.print.blocking_lock().clone();
            return vec![update, json!({"print": print})];
        }
        let Some((field, value)) = self.control(request) else {
            return Vec::new();
        };
        self.print
            .blocking_lock()
            .insert(field.to_owned(), value.clone());
        vec![json!({"print": {field: value}})]
    }

    fn control(&self, request: &Value) -> Option<(&'static str, Value)> {
        if request.pointer("/print/command") == Some(&json!("gcode_line")) {
            let line = request.pointer("/print/param").and_then(Value::as_str)?;
            self.sent.blocking_lock().push(line.trim().to_string());
            return (line.trim() == "G28").then(|| ("home_flag", json!(7)));
        }
        if let Some(command) = request.pointer("/print/command").and_then(Value::as_str) {
            let print = &request["print"];
            let shown = match command {
                "set_fan" => format!("set_fan {} {}", print["fan_index"], print["speed"]),
                "set_airduct" => format!("set_airduct {}", print["modeId"]),
                "xyz_ctrl" => format!(
                    "xyz_ctrl {} {} {}",
                    print["axis"], print["dir"], print["mode"]
                ),
                "set_extrusion_length" => format!(
                    "set_extrusion_length {} {}",
                    print["extruder_index"], print["length"]
                ),
                other => other.to_string(),
            };
            self.sent.blocking_lock().push(shown);
            if command == "back_to_center" {
                return Some(("home_flag", json!(7)));
            }
            let state = match command {
                "pause" => "PAUSE",
                "resume" => "RUNNING",
                "stop" => "FAILED",
                _ => return None,
            };
            return Some(("gcode_state", json!(state)));
        }
        let mode = request
            .pointer("/system/led_mode")
            .and_then(Value::as_str)?;
        self.sent.blocking_lock().push(format!("light {mode}"));
        Some((
            "lights_report",
            json!([{"node": "chamber_light", "mode": mode}]),
        ))
    }
}

/// Starts a TLS broker that accepts `bblp` with `CODE`, with the fake printer attached to it.
fn broker(printer: &Printer) -> String {
    let printer = printer.clone();
    mqtt::broker(SERIAL, CODE, move |request| printer.answer(request))
}

async fn post(app: &App, path: &str, body: Value) -> reqwest::Result<reqwest::Response> {
    reqwest::Client::new()
        .post(format!("{}/api/printers{path}", app.url))
        .json(&body)
        .send()
        .await
}

fn printer_draft(address: &str, serial: Option<&str>, code: Option<&str>) -> Value {
    json!({"name": "X1C", "model": "bambu-x1c", "address": address, "serial": serial, "token": code})
}

fn draft(address: &str) -> Value {
    printer_draft(address, Some(SERIAL), Some(CODE))
}

async fn start_saved(
    address: &str,
    choice: Option<&str>,
) -> reqwest::Result<(common::Database, App, String)> {
    let (db, app) = common::serve_with_database().await;
    let mut body = draft(address);
    if let Some(choice) = choice {
        body["bambu_controls"] = json!(choice);
    }
    let response = post(&app, "", body).await?;
    assert_eq!(response.status(), 201);
    #[derive(serde::Deserialize)]
    struct Created {
        id: String,
    }
    let created: Created = response.json().await?;
    Ok((db, app, created.id))
}

async fn listed_when(app: &App, ready: impl Fn(&Value) -> bool) -> Value {
    common::listed_when(app, std::time::Duration::from_secs(3), ready).await
}

/// What the fake printer has received, once it has `count` requests; MQTT delivers them a moment
/// after the service answers.
async fn received(printer: &Printer, count: usize) -> Vec<String> {
    for _ in 0..60 {
        if printer.sent().await.len() >= count {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    printer.sent().await
}

async fn control(app: &App, id: &str, control: &str) -> reqwest::Result<reqwest::Response> {
    post_control(app, id, json!({ "control": control, "automatic": false })).await
}

async fn saved(db: &common::Database) -> i64 {
    machines_sql!(
        &db.pool,
        sqlx::query_scalar("select count(*) from printers"),
        fetch_one
    )
    .unwrap()
}

#[tokio::test]
async fn an_x1c_is_saved_only_with_its_serial_and_the_right_access_code() -> TestResult {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db).await;
    let add = |serial, code| post(&app, "", printer_draft(&address, serial, code));
    assert_eq!(
        add(None, Some(CODE)).await?.text().await?,
        r#"{"error":"serial"}"#
    );
    assert_eq!(
        add(Some(SERIAL), None).await?.text().await?,
        r#"{"error":"token"}"#
    );
    let wrong = add(Some(SERIAL), Some("00000000")).await?;
    assert_eq!(wrong.status(), 422);
    assert_eq!(saved(&db).await, 0);
    let added = add(Some(SERIAL), Some(CODE)).await?;
    assert_eq!(added.status(), 201);
    let (protocol, serial): (String, Option<String>) = machines_sql!(
        &db.pool,
        sqlx::query_as("select protocol, serial from printers"),
        fetch_one
    )
    .unwrap();
    assert_eq!(
        (protocol.as_str(), serial.as_deref()),
        ("bambu", Some(SERIAL))
    );
    Ok(())
}

#[tokio::test]
async fn a_wrong_serial_fails_certificate_verification_on_check_and_save() -> TestResult {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db).await;
    let body = printer_draft(&address, Some("01P00A000000000"), Some(CODE));
    for path in ["/bambu-check", ""] {
        let refused = post(&app, path, body.clone()).await?;
        assert_eq!(refused.status(), 422);
        assert_eq!(refused.text().await?, r#"{"error":"bambu_certificate"}"#);
    }
    assert_eq!(saved(&db).await, 0);
    Ok(())
}

#[tokio::test]
async fn a_failed_certificate_check_cannot_replace_a_saved_bambu_serial() -> TestResult {
    let address = broker(&Printer::printing(true));
    let (db, app, id) = start_saved(&address, None).await?;
    let mut body = printer_draft(&address, Some("01P00A000000000"), None);
    body["bambu_controls"] = json!("monitoring_only");
    for path in [format!("/{id}/bambu-check"), format!("/{id}")] {
        let refused = post(&app, &path, body.clone()).await?;
        assert_eq!(refused.status(), 422, "{path}");
        assert_eq!(refused.text().await?, r#"{"error":"bambu_certificate"}"#);
    }
    let serial: String = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select serial from printers"),
        fetch_one
    )?;
    assert_eq!(serial, SERIAL);
    Ok(())
}

#[tokio::test]
async fn a_saved_binding_that_fails_certificate_verification_cannot_send_controls() -> TestResult {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let (db, app, id) = start_saved(&address, None).await?;
    app.state
        .printer
        .sessions()
        .stop(uuid::Uuid::parse_str(&id)?);
    // Simulate startup with an older saved serial that was never checked against the certificate.
    machines_sql!(
        &db.pool,
        sqlx::query("update printers set serial = '01P00A000000000'"),
        execute
    )?;
    app.state.printer.resume().await?;

    let refused = control(&app, &id, "light_off").await?;
    assert_eq!(refused.status(), 503);
    assert_eq!(refused.text().await?, r#"{"error":"bambu_certificate"}"#);
    assert!(printer.sent().await.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_printer_without_developer_mode_is_not_saved() -> TestResult {
    let printer = Printer::printing(false);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db).await;
    let refused = post(&app, "", draft(&address)).await?;
    assert_eq!(refused.text().await?, r#"{"error":"developer_mode"}"#);
    assert_eq!(saved(&db).await, 0);
    Ok(())
}

#[tokio::test]
async fn a_saved_x1c_reports_its_job_temperatures_trays_and_light_without_its_code() -> TestResult {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let (_db, app, _) = start_saved(&address, None).await?;
    let listed = listed_when(&app, |printer| printer["job_name"].is_string()).await;
    assert_eq!(listed["model"]["protocol"], "bambu");
    assert_eq!(listed["serial"], SERIAL);
    assert_eq!(listed["job_state"], "printing");
    assert_eq!(listed["job_name"], "Benchy");
    assert_eq!(listed["job_progress"], 0.42);
    assert_eq!(listed["remaining_seconds"], 2220.0);
    assert_eq!(listed["nozzle_temp"], 219.5);
    assert_eq!(listed["chamber_temp"], 31.0);
    assert_eq!(listed["light_on"], false);
    assert_eq!(listed["slots"][0]["material"], "PLA");
    assert_eq!(listed["slots"][1]["loaded"], false);
    let details = &listed["details"];
    assert_eq!(details["wifi_dbm"], -56);
    assert_eq!(details["door_open"], true);
    let error = &listed["errors"][0];
    assert_eq!(
        (&error["message"], &error["place"], &error["heater"]),
        (
            &json!("temperature.heater_fault"),
            &json!("heater"),
            &json!("bed")
        )
    );
    assert_eq!(
        (details["layer"].clone(), details["total_layers"].clone()),
        (json!(12), json!(240))
    );
    assert_eq!(details["units"][0]["name"], "AMS");
    assert_eq!(details["units"][0]["humidity"], 34.0);
    assert_eq!(listed["slots"][0]["unit"], 0);
    assert_eq!(listed["slots"][0]["remaining"], 94.0);
    assert_eq!(listed["slots"][0]["filament"]["id"], "GFA00");
    assert!(!listed.to_string().contains(CODE)); // allow-text-assert: the access code is absent
    Ok(())
}

#[tokio::test]
async fn a_saved_printer_records_where_it_holds_spools_for_the_filament_service() -> TestResult {
    use std::time::Duration;

    use prism3d_contracts::machines::materials_v1::{
        MaterialsReader, SlotReport, bind_filament_materials,
    };

    let printer = Printer::printing(true);
    let address = broker(&printer);
    let db = database().await;
    let (grant, access) = bind_filament_materials();
    let materials = printer_service::MaterialsPort::new(db.pool.clone(), access);
    let app = common::serve(&db).await;
    assert_eq!(post(&app, "", draft(&address)).await?.status(), 201);

    let holder = eventually(Duration::from_secs(10), async || {
        materials
            .current(&grant)
            .await
            .unwrap()
            .into_iter()
            .flat_map(|machine| machine.holders)
            .find(|holder| holder.key.as_ref() == "ams:0" && !holder.slots.is_empty())
    })
    .await
    .expect("Machines never published the AMS positions");
    let [first, second] = holder.slots.as_slice() else {
        panic!("unexpected AMS slots: {holder:?}")
    };
    assert_eq!(first.position.get(), 1);
    let SlotReport::Loaded { details, .. } = &first.report else {
        panic!("first slot was not reported loaded: {first:?}");
    };
    assert_eq!(details.material.as_deref(), Some("PLA"));
    assert_eq!(second.position.get(), 2);
    assert!(matches!(second.report, SlotReport::Empty { .. }));
    // The card is kept before the poll is saved, so it already shows this poll.
    let printers: Value = reqwest::get(format!("{}/api/printers", app.url))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        printers[0]["details"]["units"][0]["id"], 0,
        "the card names its AMS by its id, and shows it as before"
    );
    Ok(())
}

async fn eventually<T>(
    timeout: std::time::Duration,
    mut sample: impl AsyncFnMut() -> Option<T>,
) -> Result<T, tokio::time::error::Elapsed> {
    tokio::time::timeout(timeout, wait_for(&mut sample)).await
}

async fn wait_for<T>(sample: &mut impl AsyncFnMut() -> Option<T>) -> T {
    loop {
        if let Some(value) = sample().await {
            return value;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn a_dryer_history_write_failure_does_not_hide_committed_ams_positions() -> TestResult {
    use prism3d_contracts::machines::materials_v1::{MaterialsReader, bind_filament_materials};

    let printer = Printer::printing(true);
    let address = broker(&printer);
    let db = database().await;
    let (grant, access) = bind_filament_materials();
    let reader = printer_service::MaterialsPort::new(db.pool.clone(), access);
    machines_sql!(
        &db.pool,
        sqlx::query("alter table ams_drying_runs rename to unavailable_runs"),
        execute
    )?;
    let app = common::serve(&db).await;
    assert_eq!(post(&app, "", draft(&address)).await?.status(), 201);
    let slot = eventually(std::time::Duration::from_secs(10), async || {
        reader
            .current(&grant)
            .await
            .unwrap()
            .into_iter()
            .flat_map(|machine| machine.holders)
            .find(|holder| holder.key.as_ref() == "ams:0" && !holder.slots.is_empty())
    })
    .await
    .expect("the committed AMS positions remain available");
    assert_eq!(slot.slots.len(), 2);
    assert!(
        printer.sent().await.is_empty(),
        "accounting failure does not send a physical command"
    );
    Ok(())
}

#[tokio::test]
async fn pause_resume_stop_and_the_light_are_sent_and_followed() -> TestResult {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let (_db, app, id) = start_saved(&address, None).await?;
    let id = id.as_str();
    listed_when(&app, |printer| printer["job_state"] == "printing").await;
    let requests = printer.status_requests.load(Ordering::Relaxed);
    assert_eq!(control(&app, id, "pause").await?.status(), 204);
    listed_when(&app, |printer| printer["job_state"] == "paused").await;
    assert_eq!(control(&app, id, "light_on").await?.status(), 204);
    listed_when(&app, |printer| printer["light_on"] == true).await;
    assert_eq!(control(&app, id, "resume").await?.status(), 204);
    assert_eq!(control(&app, id, "stop").await?.status(), 204);
    listed_when(&app, |printer| printer["job_state"] == "error").await;
    assert_eq!(
        printer.sent().await,
        ["pause", "light on", "resume", "stop"]
    );
    assert_eq!(printer.status_requests.load(Ordering::Relaxed), requests);
    Ok(())
}

/// The events the printer's one job has recorded, in order, as `kind` or `kind message level`.
async fn job_events(db: &common::Database, printer: &str) -> Vec<String> {
    let id = printer.parse::<uuid::Uuid>().unwrap();
    machines_sql!(
        &db.pool,
        sqlx::query_scalar(
            "select kind || coalesce(' ' || message, '') || coalesce(' ' || level, '')
             from job_events
             join jobs on jobs.id = job_events.job_id
             where jobs.printer_id = $1 order by occurred_at, job_events.created_at",
        )
        .bind(id),
        fetch_all
    )
    .unwrap()
}

async fn restart_saved(
    db: &common::Database,
    app: &common::App,
    id: uuid::Uuid,
) -> prism3d::Sessions {
    app.state.printer.sessions().stop(id);
    let sessions = prism3d::Sessions::new(std::time::Duration::from_millis(50))
        .trusting_bambu(common::bambu_trust());
    prism3d::resume(&db.pool, &reqwest::Client::new(), &sessions)
        .await
        .unwrap();
    sessions
}

#[tokio::test]
async fn an_hms_error_is_shown_in_prism3ds_words_and_its_job_records_it_once() -> TestResult {
    let printer = Printer::printing(true);
    printer
        .set_print([
            ("hms", json!([{"attr": 0x0300_A100, "code": 0x0001_0001}])),
            ("home_flag", json!(0)),
        ])
        .await;
    let address = broker(&printer);
    let (db, app, id) = start_saved(&address, None).await?;
    let id = id.as_str();

    let shown = listed_when(&app, |printer| printer["errors"][0].is_object()).await;
    let error = &shown["errors"][0];
    assert_eq!(error["message"], "temperature.chamber_hot");
    assert_eq!(
        (&error["category"], &error["level"]),
        (&json!("temperature"), &json!("act"))
    );
    assert_eq!(error["place"], "job");
    assert_eq!(error["title"], "Chamber is too hot");
    assert_eq!(error["code"], "HMS 0300-A100-0001-0001");
    assert_eq!(
        error["link"],
        "https://e.bambulab.com/index.php?e=0300A10000010001&s=device_hms&lang=en"
    );
    assert!(shown["details"].get("errors").is_none());

    assert_eq!(control(&app, id, "pause").await?.status(), 204);
    let paused = ["started", "error temperature.chamber_hot act", "paused"];
    assert_eq!(events_until(&db, id, "paused").await, paused);

    // A restarted service carries on with the open job, and knows it has recorded the error.
    printer.set_print([("gcode_state", json!("RUNNING"))]).await;
    let uuid = id.parse().unwrap();
    let restarted = restart_saved(&db, &app, uuid).await;
    assert_eq!(
        events_until(&db, id, "resumed").await,
        [paused.as_slice(), &["resumed"]].concat()
    );
    restarted.stop(uuid);
    Ok(())
}

#[tokio::test]
async fn a_write_protected_card_error_offers_recovery_steps_and_a_bambu_reference() -> TestResult {
    let printer = Printer::printing(true);
    printer
        .set_print([
            ("gcode_state", json!("PAUSE")),
            ("print_error", json!("05004016")),
            ("hms", json!([])),
        ])
        .await;
    let address = broker(&printer);
    let (_db, app, _id) = start_saved(&address, None).await?;

    let paused = listed_when(&app, |printer| {
        printer["job_state"] == "paused" && printer["errors"][0].is_object()
    })
    .await;
    let error = &paused["errors"][0];
    assert_eq!(error["message"], "hardware.sd_write_protected");
    assert_eq!(
        error["recovery_steps"],
        json!(["check_card_on_computer", "replace_if_read_only"])
    );
    assert!(
        error["detail"]
            .as_str()
            .is_some_and(|text| !text.trim().is_empty())
    );
    assert_eq!(error["code"], "0500-4016");
    assert_eq!(error["level"], "act");
    assert_eq!(error["link"], "https://wiki.bambulab.com/en/hms/error-code");
    Ok(())
}

#[tokio::test]
async fn a_door_opened_during_a_print_is_a_check_with_its_time_and_act_once_the_print_pauses()
-> TestResult {
    let printer = Printer::printing(true);
    printer.set_print([("hms", json!([]))]).await;
    let address = broker(&printer);
    let (db, app, id) = start_saved(&address, None).await?;
    let id = id.as_str();

    // A door already open when the job opens is timed from the job's start, so the time is read
    // once the job has opened and recorded the door.
    let noted = ["started", "error enclosure.door_open check"];
    assert_eq!(events_until(&db, id, noted[1]).await, noted);
    let open = listed_when(&app, |printer| printer["door_opened_at"].is_number()).await;
    let error = &open["errors"][0];
    assert_eq!(
        (&error["message"], &error["level"], &error["title"]),
        (
            &json!("enclosure.door_open"),
            &json!("check"),
            &json!("Door is open")
        )
    );
    assert_eq!(control(&app, id, "pause").await?.status(), 204);
    let paused = listed_when(&app, |printer| printer["job_state"] == "paused").await;
    assert_eq!(paused["errors"][0]["level"], "act");
    assert_eq!(paused["door_opened_at"], open["door_opened_at"]);
    assert_eq!(
        events_until(&db, id, "paused").await,
        ["started", "error enclosure.door_open check", "paused"]
    );

    // The fake sends a full report only when a session connects, so a new one sees the door shut.
    printer.set_print([("home_flag", json!(0))]).await;
    let uuid = id.parse().unwrap();
    let restarted = restart_saved(&db, &app, uuid).await;
    let closed = listed_when(&app, |printer| printer["door_opened_at"].is_null()).await;
    assert_eq!(closed["errors"], json!([]));
    assert_eq!(closed["details"]["door_open"], false);
    restarted.stop(uuid);
    Ok(())
}

#[tokio::test]
async fn a_model_without_a_door_sensor_stops_raising_the_door_and_keeps_what_was_read() -> TestResult
{
    let printer = Printer::printing(true);
    printer.set_print([("hms", json!([]))]).await;
    let address = broker(&printer);
    let (_db, app, id) = start_saved(&address, None).await?;
    let id = id.as_str();
    listed_when(&app, |printer| printer["door_opened_at"].is_number()).await;
    let bed = |app: &App| {
        let url = format!("{}/api/printers/{id}/history?series=bed&range=24h", app.url);
        async move {
            reqwest::get(url)
                .await
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()
        }
    };
    assert_eq!(bed(&app).await["points"][0]["value"], 55.0);

    // The restarted session reads 70°. History keeps the samples taken before the edit, so its
    // first point is still the 55° read then.
    printer.set_print([("bed_temper", json!(70.0))]).await;
    let body = json!({"name": "P1S", "address": address, "model": "bambu-p1s"});
    let edited = post(&app, &format!("/{id}"), body).await?;
    assert_eq!(edited.status(), 204);
    let edited = listed_when(&app, |printer| printer["bed_temp"] == 70.0).await;
    assert_eq!(edited["errors"], json!([]));
    assert!(edited["door_opened_at"].is_null());
    assert_eq!(bed(&app).await["points"][0]["value"], 55.0);
    Ok(())
}

#[tokio::test]
async fn a_new_job_does_not_take_the_door_time_of_the_job_before() -> TestResult {
    let printer = Printer::printing(true);
    printer.set_print([("hms", json!([]))]).await;
    let address = broker(&printer);
    let (db, app, id) = start_saved(&address, None).await?;
    let id = id.as_str();
    // Once the job has opened, so its start does not time the door after this sets it.
    let noted = ["started", "error enclosure.door_open check"];
    assert_eq!(events_until(&db, id, noted[1]).await, noted);
    // The door has been open for an hour.
    let opened = chrono::Utc::now() - chrono::TimeDelta::hours(1);
    machines_sql!(
        &db.pool,
        |timestamp| sqlx::query("update printers set door_opened_at = $1").bind(timestamp(opened)),
        execute
    )?;
    let hour_ago = listed_when(&app, |_| true).await["door_opened_at"].clone();
    let restart = async |name: &'static str, percent: u32| {
        printer
            .set_print([
                ("subtask_name", json!(name)),
                ("mc_percent", json!(percent)),
            ])
            .await;
        restart_saved(&db, &app, id.parse().unwrap()).await
    };

    // The same job, seen again after a restart, keeps its time.
    let same = restart("Benchy", 50).await;
    let seen = listed_when(&app, |printer| printer["job_progress"] == 0.5).await;
    assert_eq!(seen["door_opened_at"], hour_ago);
    same.stop(id.parse().unwrap());

    // A new job with the door still open is timed from its start.
    let next = restart("Calibration cube", 1).await;
    let recent = |printer: &Value| {
        printer["job_name"] == "Calibration cube"
            && printer["door_opened_at"].as_f64().unwrap_or(0.0)
                > hour_ago.as_f64().unwrap() + 600.0
    };
    listed_when(&app, recent).await;
    next.stop(id.parse().unwrap());
    Ok(())
}

#[tokio::test]
async fn an_ams_runout_pauses_the_card_and_names_the_slot_it_came_from() -> TestResult {
    let printer = Printer::printing(true);
    printer
        .set_print([
            ("gcode_state", json!("PAUSE")),
            ("home_flag", json!(0)),
            ("hms", json!([{"attr": 0x0700_2100, "code": 0x0002_0001}])),
        ])
        .await;
    let address = broker(&printer);
    let (_db, app, _) = start_saved(&address, None).await?;
    let paused = listed_when(&app, |printer| printer["errors"][0].is_object()).await;
    let error = &paused["errors"][0];
    assert_eq!(
        (&error["message"], &error["level"]),
        (&json!("filament.ran_out"), &json!("act"))
    );
    assert_eq!(error["slot"], json!({"unit": 0, "index": 2}));
    assert_eq!(paused["slots"][1]["unit"], 0);
    assert_eq!(paused["slots"][1]["index"], 2);
    Ok(())
}

/// The job's events once the last is `last`, waiting a poll at a time.
async fn events_until(db: &common::Database, printer: &str, last: &str) -> Vec<String> {
    for _ in 0..60 {
        let events = job_events(db, printer).await;
        if events.last().map(String::as_str) == Some(last) {
            return events;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    job_events(db, printer).await
}

#[tokio::test]
async fn the_fleet_list_and_live_updates_describe_an_x1cs_filament_from_the_same_catalog()
-> TestResult {
    use std::io::Write;

    let catalog = r##"{"version": "test", "attribution": "", "filaments": [{"brand": "Bambu Lab",
        "name": "PLA Basic", "material": "PLA", "bambu": "GFA00", "density": 1.24, "nozzle": [190, 230],
        "bed": [35, 45], "colors": [["Orange", "#FF8A00"], ["Bambu Green", "#00AE42"]]}]}"##;
    let printer = Printer::printing(true);
    printer.set_print([("device", json!({
        "extruder": {"info": [{"id": 0, "temp": 219}]},
        "nozzle": {"tar_id": 255, "info": [
            {"id": 0, "addr_id": 0, "type": "HS01", "diameter": 0.4, "fila_id": "GFA00", "tray_type": "PLA"},
            {"id": 17, "type": "HS01", "diameter": 0.4, "fila_id": "GFX01", "tray_type": "PETG"}
        ]}
    }))]).await;
    let address = broker(&printer);
    let db = database().await;
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(catalog.as_bytes())?;
    let options = common::Options {
        filaments: Arc::new(printer_service::Catalog::load(file.path())),
        ..common::Options::default()
    };
    let app = common::serve_with(&db, options).await;
    let mut events = common::sse::Stream::open(&app).await;
    assert_eq!(post(&app, "", draft(&address)).await?.status(), 201);
    let update = events
        .next_where("printer", |printer| printer["slots"].is_array())
        .await;
    let fleet: Vec<Value> = reqwest::get(format!("{}/api/printers", app.url))
        .await?
        .error_for_status()?
        .json()
        .await?;
    let [listed] = fleet.as_slice() else {
        panic!("expected a single printer, got {}", fleet.len());
    };
    for field in ["slots", "toolheads", "details"] {
        assert_eq!(listed[field], update[field], "{field}");
    }
    let filament = &listed["slots"][0]["filament"];
    assert_eq!(filament["cataloged"], true);
    assert_eq!(filament["brand"], "Bambu Lab");
    assert_eq!(filament["color_name"], "Orange");
    assert_eq!(listed["toolheads"][0]["nozzle"]["filament"], "PLA Basic");
    let rack = &listed["details"]["nozzles"];
    assert_eq!(rack[0]["info"]["filament"], "PLA Basic");
    assert_eq!(rack[1]["info"]["filament"], "PETG");
    assert_eq!(
        (filament["bed_min"].clone(), filament["density"].clone()),
        (json!(35.0), json!(1.24))
    );
    Ok(())
}

#[tokio::test]
async fn an_idle_x1c_takes_a_nozzle_temperature_as_a_gcode_line_but_not_while_running() -> TestResult
{
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let (_db, app, id) = start_saved(&address, None).await?;
    let id = id.as_str();
    let set = |target: f64| {
        reqwest::Client::new()
            .post(format!("{}/api/printers/{id}/controls", app.url))
            .json(&json!({ "control": "set_temperature", "heater": "T1", "target": target }))
            .send()
    };
    listed_when(&app, |printer| printer["job_state"] == "printing").await;
    assert_eq!(set(220.0).await.unwrap().status(), 409);
    // Stopping ends the job: the fake reports it failed, so the printer is no longer printing.
    assert_eq!(control(&app, id, "stop").await?.status(), 204);
    listed_when(&app, |printer| printer["job_state"] == "error").await;
    assert_eq!(set(220.0).await.unwrap().status(), 204);
    assert_eq!(received(&printer, 2).await, ["stop", "M104 S220"]);
    Ok(())
}

#[tokio::test]
async fn a_bed_the_printer_reports_a_heater_fault_on_can_only_be_turned_off() -> TestResult {
    // The fake's HMS entry 0300-0100-0001-0001 is a fault on the bed heater.
    let printer = Printer::printing(true);
    printer.set_print([("gcode_state", json!("IDLE"))]).await;
    let address = broker(&printer);
    let (_db, app, id) = start_saved(&address, None).await?;
    let id = id.as_str();
    listed_when(&app, |printer| printer["errors"][0]["place"] == "heater").await;
    let set = |target: f64| {
        post_control(
            &app,
            id,
            json!({ "control": "set_temperature", "heater": "bed", "target": target }),
        )
    };
    let refused = set(60.0).await?;
    assert_eq!(refused.status(), 422);
    assert_eq!(
        refused.json::<Value>().await.unwrap()["error"],
        "heater_fault"
    );
    assert_eq!(set(0.0).await?.status(), 204);
    assert_eq!(received(&printer, 1).await, ["M140 S0"]);
    Ok(())
}

async fn post_control(app: &App, id: &str, body: Value) -> reqwest::Result<reqwest::Response> {
    post(app, &format!("/{id}/controls"), body).await
}

#[tokio::test]
async fn member_fan_uses_the_live_bambu_report_even_when_storage_says_idle() -> TestResult {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve_with(
        &db,
        common::Options {
            sessions: prism3d::Sessions::new(std::time::Duration::from_secs(120)),
            ..common::Options::default()
        },
    )
    .await;
    let created: Value = post(&app, "", draft(&address)).await?.json().await?;
    let id = created["id"].as_str().unwrap();
    listed_when(&app, |p| {
        p["job_state"] == "printing" && p["details"]["fans"][0]["id"] == "1"
    })
    .await;
    // The next poll has not persisted the live job yet.
    machines_sql!(
        &db.pool,
        sqlx::query("update printers set job_state='standby'"),
        execute
    )?;
    let cookie = common::session_cookie(&db.host_pool, common::test_provider().id).await;
    let response = common::client()
        .post(format!("{}/api/printers/{id}/controls", app.url))
        .header("cookie", cookie)
        .json(&json!({"control":"set_fan","fan":"2","percent":50}))
        .send()
        .await?;
    assert_eq!(response.status(), 403);
    assert!(received(&printer, 1).await.is_empty());
    Ok(())
}

#[tokio::test]
async fn an_x1c_fan_is_set_while_printing_with_m106() -> TestResult {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let (_db, app, id) = start_saved(&address, None).await?;
    let listed = listed_when(&app, |printer| printer["details"]["fans"][0]["id"] == "1").await;
    assert_eq!(
        listed["details"]["fans"],
        json!([
            {"label": "Part", "percent": 100.0, "id": "1"},
            {"label": "Auxiliary", "percent": 0.0, "id": "2"}
        ])
    );
    let set = json!({"control": "set_fan", "fan": "2", "percent": 50});
    assert_eq!(post_control(&app, &id, set).await?.status(), 204);
    assert_eq!(received(&printer, 1).await, ["M106 P2 S128"]);
    Ok(())
}

#[tokio::test]
async fn an_h2_sets_fans_with_set_fan_and_switches_its_air_duct_only_when_idle() -> TestResult {
    let printer = Printer::printing(true).with_air_duct().await;
    let address = broker(&printer);
    let (_db, app, id) = start_saved(&address, None).await?;
    let id = id.as_str();
    let listed = listed_when(&app, |printer| {
        printer["job_state"] == "printing" && printer["details"]["air_duct"].is_object()
    })
    .await;
    assert_eq!(
        listed["details"]["air_duct"],
        json!({"mode": 0, "modes": [0, 1]})
    );
    let fan = json!({"control": "set_fan", "fan": "1", "percent": 70});
    assert_eq!(post_control(&app, id, fan).await?.status(), 204);
    let heating = json!({"control": "set_air_duct", "mode": 1});
    let busy = post_control(&app, id, heating.clone()).await?;
    assert_eq!(busy.status(), 409);
    assert_eq!(busy.text().await.unwrap(), r#"{"error":"printing"}"#);
    assert_eq!(control(&app, id, "stop").await?.status(), 204);
    listed_when(&app, |printer| printer["job_state"] == "error").await;
    assert_eq!(post_control(&app, id, heating).await?.status(), 204);
    assert_eq!(
        received(&printer, 3).await,
        ["set_fan 1 70", "stop", "set_airduct 1"]
    );
    Ok(())
}

async fn jog(app: &App, id: &str, axis: &str, distance: f64) -> reqwest::Result<reqwest::Response> {
    post_control(
        app,
        id,
        json!({"control": "jog", "axis": axis, "distance": distance}),
    )
    .await
}

#[tokio::test]
async fn an_x1c_homes_with_g28_and_then_jogs_by_gcode_with_its_soft_limits_on() -> TestResult {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let (_db, app, id) = start_saved(&address, None).await?;
    let id = id.as_str();
    listed_when(&app, |printer| printer["job_state"] == "printing").await;
    assert_eq!(jog(&app, id, "x", 10.0).await?.status(), 409);
    assert_eq!(control(&app, id, "stop").await?.status(), 204);
    let listed = listed_when(&app, |printer| printer["job_state"] == "error").await;
    assert_eq!(listed["details"]["motion"]["homed"], "");
    assert_eq!(
        listed["details"]["motion"]["steps"],
        json!([1.0, 10.0, 50.0])
    );
    assert_eq!(listed["details"]["motion"]["can_extrude"], true);
    let not_homed = jog(&app, id, "x", 10.0).await?;
    assert_eq!(not_homed.text().await.unwrap(), r#"{"error":"not_homed"}"#);
    assert_eq!(control(&app, id, "home").await?.status(), 204);
    listed_when(&app, |printer| {
        printer["details"]["motion"]["homed"] == "xyz"
    })
    .await;
    assert_eq!(jog(&app, id, "x", 50.0).await?.status(), 204);
    assert_eq!(jog(&app, id, "e", 10.0).await?.status(), 204);
    assert_eq!(
        received(&printer, 4).await,
        [
            "stop",
            "G28",
            "M211 S \nM211 X1 Y1 Z1\nM1002 push_ref_mode\nG91 \nG1 X50.0 F3000\nM1002 pop_ref_mode\nM211 R",
            "M83 \nG0 E10.0 F900"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn an_h2_homes_and_jogs_by_command_in_1_and_10_mm_steps() -> TestResult {
    let printer = Printer::printing(true).with_air_duct().await;
    let address = broker(&printer);
    let (_db, app, id) = start_saved(&address, None).await?;
    let id = id.as_str();
    listed_when(&app, |printer| printer["job_state"] == "printing").await;
    assert_eq!(control(&app, id, "home").await?.status(), 409);
    assert_eq!(control(&app, id, "stop").await?.status(), 204);
    let listed = listed_when(&app, |printer| printer["job_state"] == "error").await;
    assert_eq!(listed["details"]["motion"]["steps"], json!([1.0, 10.0]));
    assert_eq!(control(&app, id, "home").await?.status(), 204);
    listed_when(&app, |printer| {
        printer["details"]["motion"]["homed"] == "xyz"
    })
    .await;
    assert_eq!(jog(&app, id, "y", -10.0).await?.status(), 204);
    assert_eq!(jog(&app, id, "z", 50.0).await?.status(), 422);
    assert_eq!(jog(&app, id, "e", -1.0).await?.status(), 204);
    assert_eq!(
        received(&printer, 4).await,
        [
            "stop",
            "back_to_center",
            r#"xyz_ctrl "Y" -1 1"#,
            "set_extrusion_length 0 -1"
        ]
    );
    Ok(())
}

/// The fake printer's FTPS server: implicit TLS, `bblp` with `CODE`, and passive transfers that
/// must resume the control connection's TLS session, as a Bambu printer's must.
#[derive(Clone)]
struct Files {
    files: Arc<HashMap<String, Vec<u8>>>,
    /// The offset of each transfer, and whether its data connection resumed the session.
    transfers: Arc<Mutex<Vec<(u64, bool)>>>,
}

impl Files {
    /// Serves `files` on a free port, and gives the port.
    async fn serve(files: HashMap<String, Vec<u8>>) -> (Self, u16) {
        let certificate = test_support::bambu_ca().issue(SERIAL);
        let key =
            rustls::pki_types::PrivateKeyDer::Pkcs8(certificate.signing_key.serialize_der().into());
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS12])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate.cert.der().clone()], key)
            .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = Self {
            files: Arc::new(files),
            transfers: Arc::default(),
        };
        tokio::spawn(server.clone().accept(acceptor, listener));
        (server, port)
    }

    async fn accept(self, acceptor: tokio_rustls::TlsAcceptor, listener: tokio::net::TcpListener) {
        while let Ok((tcp, _)) = listener.accept().await {
            tokio::spawn(self.clone().control(acceptor.clone(), tcp));
        }
    }

    fn transfers(&self) -> Vec<(u64, bool)> {
        self.transfers.lock().unwrap().clone()
    }

    async fn control(self, acceptor: tokio_rustls::TlsAcceptor, tcp: tokio::net::TcpStream) {
        use tokio::io::AsyncBufReadExt;
        use tokio::io::AsyncWriteExt;
        let Ok(tls) = acceptor.accept(tcp).await else {
            return;
        };
        let (read, mut write) = tokio::io::split(tls);
        let mut lines = tokio::io::BufReader::new(read).lines();
        let (mut passive, mut rest) = (None, 0_u64);
        write.write_all(b"220 Bambu FTP\r\n").await.unwrap();
        while let Ok(Some(line)) = lines.next_line().await {
            let (verb, argument) = line.split_once(' ').unwrap_or((&line, ""));
            let reply = match verb {
                "USER" if argument == "bblp" => "331 password".to_string(),
                "PASS" if argument == CODE => "230 signed in".to_string(),
                "PASS" => "530 refused".to_string(),
                "PBSZ" | "PROT" | "TYPE" => "200 ok".to_string(),
                "SIZE" => match self.files.get(argument) {
                    Some(file) => format!("213 {}", file.len()),
                    None => "550 no such file".to_string(),
                },
                "PASV" => {
                    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                    let port = listener.local_addr().unwrap().port();
                    passive = Some(listener);
                    format!(
                        "227 Entering Passive Mode (10,9,9,9,{},{})",
                        port / 256,
                        port % 256
                    )
                }
                "REST" => {
                    rest = argument.parse().unwrap();
                    "350 restarting".to_string()
                }
                "RETR" => {
                    let reply = self
                        .retrieve(&acceptor, argument, passive.take(), rest, &mut write)
                        .await;
                    rest = 0;
                    reply
                }
                _ => "502 not here".to_string(),
            };
            write
                .write_all(format!("{reply}\r\n").as_bytes())
                .await
                .unwrap();
        }
    }
}

impl Files {
    /// Sends the file from `rest` over a private data connection, after the 150 that tells the
    /// client to start TLS on it, and gives the closing reply.
    async fn retrieve(
        &self,
        acceptor: &tokio_rustls::TlsAcceptor,
        path: &str,
        passive: Option<tokio::net::TcpListener>,
        rest: u64,
        control: &mut (impl tokio::io::AsyncWrite + Unpin),
    ) -> String {
        use tokio::io::AsyncWriteExt;
        let (Some(file), Some(listener)) = (self.files.get(path), passive) else {
            return "550 no".to_string();
        };
        control.write_all(b"150 sending\r\n").await.unwrap();
        let (data, _) = listener.accept().await.unwrap();
        let Ok(mut data) = acceptor.accept(data).await else {
            return "425 no data connection".to_string();
        };
        let resumed = data.get_ref().1.handshake_kind() == Some(rustls::HandshakeKind::Resumed);
        self.transfers.lock().unwrap().push((rest, resumed));
        if !resumed {
            return "522 the data connection must resume the session".to_string();
        }
        let start = usize::try_from(rest).unwrap().min(file.len());
        let sent = data.write_all(&file[start..]).await;
        let _ = data.shutdown().await;
        match sent {
            Ok(()) => "226 sent".to_string(),
            Err(_) => "426 cut short".to_string(),
        }
    }
}

/// A zip archive of `files`, stored as they are, as a 3MF is laid out.
fn three_mf(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut archive, mut directory) = (Vec::new(), Vec::new());
    for (name, contents) in files {
        let offset = u32::try_from(archive.len()).unwrap();
        let size = u32::try_from(contents.len()).unwrap().to_le_bytes();
        let name_len = u16::try_from(name.len()).unwrap().to_le_bytes();
        archive.extend_from_slice(b"PK\x03\x04\x14\x00\x00\x00\x00\x00");
        archive.extend_from_slice(&[0; 8]);
        archive.extend_from_slice(&[size, size].concat());
        archive.extend_from_slice(&name_len);
        archive.extend_from_slice(&[0, 0]);
        archive.extend_from_slice(name.as_bytes());
        archive.extend_from_slice(contents);
        directory.extend_from_slice(b"PK\x01\x02\x14\x00\x14\x00\x00\x00\x00\x00");
        directory.extend_from_slice(&[0; 8]);
        directory.extend_from_slice(&[size, size].concat());
        directory.extend_from_slice(&name_len);
        directory.extend_from_slice(&[0; 12]);
        directory.extend_from_slice(&offset.to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
    }
    let offset = u32::try_from(archive.len()).unwrap();
    let count = u16::try_from(files.len()).unwrap().to_le_bytes();
    archive.extend_from_slice(&directory);
    archive.extend_from_slice(b"PK\x05\x06\x00\x00\x00\x00");
    archive.extend_from_slice(&[count, count].concat());
    archive.extend_from_slice(&u32::try_from(directory.len()).unwrap().to_le_bytes());
    archive.extend_from_slice(&offset.to_le_bytes());
    archive.extend_from_slice(&[0, 0]);
    archive
}

#[tokio::test]
async fn the_plate_being_printed_is_read_from_the_jobs_3mf_over_ftps_without_the_rest() -> TestResult
{
    let printer = Printer::printing(true);
    printer
        .set_print([("gcode_file", json!("/data/Metadata/plate_2.gcode"))])
        .await;
    let address = broker(&printer);
    let (first, second) = (b"\x89PNG\r\n\x1a\nfirst", b"\x89PNG\r\n\x1a\nsecond");
    let model = vec![b'm'; 2 * 1024 * 1024];
    let three_mf = three_mf(&[
        ("3D/3dmodel.model", &model),
        ("Metadata/plate_1.png", first),
        ("Metadata/plate_2.png", second),
    ]);
    let size = three_mf.len() as u64;
    let (files, port) = Files::serve(HashMap::from([(
        "/cache/Benchy.gcode.3mf".to_string(),
        three_mf,
    )]))
    .await;
    let db = database().await;
    let options = common::Options {
        sessions: prism3d::Sessions::with_bambu_files_port(
            std::time::Duration::from_millis(50),
            port,
        ),
        ..common::Options::default()
    };
    let app = common::serve_with(&db, options).await;
    assert_eq!(post(&app, "", draft(&address)).await?.status(), 201);

    let listed = listed_when(&app, |printer| printer["plate_image"].is_string()).await;
    let url = format!(
        "{}/api/printers/{}/plate-image?image={}",
        app.url,
        listed["id"].as_str().unwrap(),
        listed["plate_image"].as_str().unwrap()
    );
    let image = reqwest::get(url).await.unwrap().bytes().await.unwrap();
    assert_eq!(image.as_ref(), second);
    // The archive's end, then the one entry, which lies past the model: never the whole 3MF,
    // and every transfer private.
    let transfers = files.transfers();
    assert_eq!(transfers.len(), 2, "{transfers:?}");
    assert_eq!(transfers[0], (size - 65_557, true));
    assert!(transfers[1].0 > model.len() as u64 && transfers[1].1);
    Ok(())
}

#[tokio::test]
async fn what_the_slicer_planned_is_recorded_for_the_ams_position_the_printer_maps_it_to()
-> TestResult {
    use std::time::Duration;

    use prism3d_contracts::machines::usage_v1::{UsageReader, bind_filament_usage};

    let printer = Printer::printing(true);
    // Project filament 1 unused; filament 2 from AMS 0, tray 0.
    printer
        .set_print([
            ("gcode_file", json!("/data/Metadata/plate_2.gcode")),
            ("mapping", json!([65535, 0])),
        ])
        .await;
    let address = broker(&printer);
    let slice_info = br##"<?xml version="1.0" encoding="UTF-8"?>
<config><plate><metadata key="index" value="2"/>
<filament id="2" type="PLA" color="#FF8800" used_m="4.1" used_g="12.34"/>
</plate></config>"##;
    let three_mf = three_mf(&[("Metadata/slice_info.config", slice_info)]);
    let (_files, port) = Files::serve(HashMap::from([(
        "/cache/Benchy.gcode.3mf".to_string(),
        three_mf,
    )]))
    .await;
    let db = database().await;
    let (grant, access) = bind_filament_usage();
    let usage = printer_service::UsageFeed::new(db.pool.clone(), access);
    let options = common::Options {
        sessions: prism3d::Sessions::with_bambu_files_port(Duration::from_millis(50), port),
        ..common::Options::default()
    };
    let app = common::serve_with(&db, options).await;
    assert_eq!(post(&app, "", draft(&address)).await?.status(), 201);

    let page = eventually(Duration::from_secs(20), async || {
        let page = usage.read_changes(&grant, None).await.unwrap();
        (!page.changes().is_empty()).then_some(page)
    })
    .await
    .expect("the job's usage was never published");
    let [change] = page.changes() else {
        panic!("unexpected usage revisions: {page:?}")
    };
    assert_eq!(change.usage.position.holder.as_ref(), "ams:0");
    assert_eq!(change.usage.position.slot.get(), 1);
    assert_eq!(change.usage.planned_grams.map(f64::from), Some(12.34));
    assert_eq!(
        change.usage.percentages, None,
        "an untagged spool has no percent, only the slicer's grams"
    );
    Ok(())
}
