//! A Bambu printer over its local MQTT broker: TLS, the `bblp` user with the LAN access code,
//! the report and request topics, Developer Mode, status, and controls. An in-process broker
//! with a freshly generated self-signed certificate stands in for the printer's own.

mod common;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::Mutex;

use common::App;
use common::database;
use rumqttd::Broker;
use rumqttd::Config;
use rumqttd::ConnectionSettings;
use rumqttd::Notification;
use rumqttd::RouterConfig;
use rumqttd::ServerSettings;
use rumqttd::TlsConfig;
use serde_json::Value;
use serde_json::json;

const SERIAL: &str = "00M09A350100123";
const CODE: &str = "12345678";

/// What the fake printer reports, and the requests it has received.
#[derive(Clone)]
struct Printer {
    report: Arc<Mutex<Value>>,
    sent: Arc<Mutex<Vec<String>>>,
}

impl Printer {
    fn printing(developer_mode: bool) -> Self {
        let fun = if developer_mode {
            "41C18FFF"
        } else {
            "61C18FFF"
        };
        let report = json!({"print": {
            "fun": fun, "gcode_state": "RUNNING", "subtask_name": "Benchy", "mc_percent": 42, "mc_remaining_time": 37,
            "nozzle_temper": 219.5, "nozzle_target_temper": 220.0, "bed_temper": 55.0, "chamber_temper": 31.0,
            "lights_report": [{"node": "chamber_light", "mode": "off"}],
            "wifi_signal": "-56dBm", "home_flag": 0x0080_0000, "layer_num": 12, "total_layer_num": 240,
            "cooling_fan_speed": "15", "big_fan1_speed": "0",
            "hms": [{"attr": 0x0300_0100, "code": 0x0002_0001}],
            "ams": {"ams": [{"id": "0", "info": "1001", "humidity_raw": "34", "temp": "21.9", "tray": [
                {"id": "0", "tray_type": "PLA", "tray_color": "FF8800FF", "remain": 94, "tray_info_idx": "GFA00"},
                {"id": "1", "tray_type": "", "tray_color": "00000000"}
            ]}]}
        }});
        Self {
            report: Arc::new(Mutex::new(report)),
            sent: Arc::default(),
        }
    }

    /// An H2-style printer instead: its fans in an air duct, set with `set_fan`, and homing and
    /// jogging by command (`fun` bits 32 and 38).
    fn with_air_duct(self) -> Self {
        {
            let mut report = self.report.lock().unwrap();
            let print = &mut report["print"];
            print["fun"] = json!("4141C18FFF");
            for key in ["cfg", "aux", "stat"] {
                print[key] = json!("0");
            }
            print["device"] = json!({"airduct": {"modeCur": 0, "modeList": [
                {"modeId": 0, "ctrl": [0x10, 0x20]}, {"modeId": 1, "ctrl": [0x20]}
            ], "parts": [{"id": 0x10, "state": 0}, {"id": 0x20, "state": 40}]}});
        }
        self
    }

    fn sent(&self) -> Vec<String> {
        self.sent.lock().unwrap().clone()
    }

    /// Answers one request the way a printer does: a full report for `pushall`, after an update
    /// already on its way, and a partial report with the changed fields for a control.
    fn answer(&self, request: &Value) -> Vec<Value> {
        if request.pointer("/pushing/command") == Some(&json!("pushall")) {
            let update = json!({"print": {"gcode_state": "RUNNING", "mc_percent": 42}});
            return vec![update, self.report.lock().unwrap().clone()];
        }
        self.control(request).into_iter().collect()
    }

    fn control(&self, request: &Value) -> Option<Value> {
        if request.pointer("/print/command") == Some(&json!("gcode_line")) {
            let line = request.pointer("/print/param").and_then(Value::as_str)?;
            self.sent.lock().unwrap().push(line.trim().to_string());
            return (line.trim() == "G28").then(|| json!({"print": {"home_flag": 7}}));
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
            self.sent.lock().unwrap().push(shown);
            if command == "back_to_center" {
                return Some(json!({"print": {"home_flag": 7}}));
            }
            let state = match command {
                "pause" => "PAUSE",
                "resume" => "RUNNING",
                "stop" => "FAILED",
                _ => return None,
            };
            return Some(json!({"print": {"gcode_state": state}}));
        }
        let mode = request
            .pointer("/system/led_mode")
            .and_then(Value::as_str)?;
        self.sent.lock().unwrap().push(format!("light {mode}"));
        Some(json!({"print": {"lights_report": [{"node": "chamber_light", "mode": mode}]}}))
    }
}

/// Starts a TLS broker that accepts `bblp` with `CODE`, with the fake printer attached to it.
fn broker(printer: &Printer) -> String {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let directory = std::env::temp_dir().join(format!("prism3d-bambu-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&directory).unwrap();
    let certificate = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let (cert, key) = (directory.join("cert.pem"), directory.join("key.pem"));
    std::fs::write(&cert, certificate.cert.pem()).unwrap();
    std::fs::write(&key, certificate.signing_key.serialize_pem()).unwrap();
    let mut broker = Broker::new(config(port, &cert, &key));
    let (mut tx, mut rx) = broker.link("printer").unwrap();
    std::thread::spawn(move || broker.start().unwrap());
    tx.subscribe(format!("device/{SERIAL}/request")).unwrap();
    let printer = printer.clone();
    std::thread::spawn(move || {
        while let Ok(notification) = rx.recv() {
            let Some(Notification::Forward(forward)) = notification else {
                continue;
            };
            let Ok(request) = serde_json::from_slice::<Value>(&forward.publish.payload) else {
                continue;
            };
            for (n, report) in printer.answer(&request).into_iter().enumerate() {
                publish(&mut tx, n, &report);
            }
        }
    });
    format!("127.0.0.1:{port}")
}

/// Publishes the `n`th report answering one request. A printer takes a moment to gather its full
/// report, so the update sent before it arrives on its own.
fn publish(tx: &mut rumqttd::local::LinkTx, n: usize, report: &Value) {
    if n > 0 {
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    tx.publish(format!("device/{SERIAL}/report"), report.to_string())
        .unwrap();
}

fn config(port: u16, cert: &std::path::Path, key: &std::path::Path) -> Config {
    let connections = ConnectionSettings {
        connection_timeout_ms: 60_000,
        max_payload_size: 5 * 1024 * 1024,
        max_inflight_count: 100,
        auth: Some(HashMap::from([("bblp".to_string(), CODE.to_string())])),
        external_auth: None,
        dynamic_filters: true,
    };
    let server = ServerSettings {
        name: "bambu".to_string(),
        listen: SocketAddr::from(([127, 0, 0, 1], port)),
        tls: Some(TlsConfig::Rustls {
            capath: None,
            certpath: cert.display().to_string(),
            keypath: key.display().to_string(),
        }),
        next_connection_delay_ms: 1,
        connections,
    };
    Config {
        id: 0,
        router: RouterConfig {
            max_connections: 16,
            max_outgoing_packet_count: 200,
            max_segment_size: 100 * 1024 * 1024,
            max_segment_count: 10,
            custom_segment: None,
            initialized_filters: None,
            shared_subscriptions_strategy: Default::default(),
        },
        v4: Some(HashMap::from([("bambu".to_string(), server)])),
        v5: None,
        ws: None,
        cluster: None,
        console: None,
        bridge: None,
        prometheus: None,
        metrics: None,
    }
}

async fn add(
    app: &App,
    address: &str,
    serial: Option<&str>,
    code: Option<&str>,
) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{}/api/printers", app.url))
        .json(&json!({"name": "X1C", "address": address, "model": "bambu-x1c", "serial": serial, "token": code}))
        .send()
        .await
        .unwrap()
}

async fn listed_when(app: &App, ready: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..60 {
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

/// What the fake printer has received, once it has `count` requests; MQTT delivers them a moment
/// after the service answers.
async fn received(printer: &Printer, count: usize) -> Vec<String> {
    for _ in 0..60 {
        if printer.sent().len() >= count {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    printer.sent()
}

async fn control(app: &App, id: &str, control: &str) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{}/api/printers/{id}/controls", app.url))
        .json(&json!({ "control": control }))
        .send()
        .await
        .unwrap()
}

async fn saved(db: &common::Database) -> i64 {
    sqlx::query_scalar("select count(*) from printers")
        .fetch_one(&db.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn an_x1c_is_saved_only_with_its_serial_and_the_right_access_code() {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let error = |response: reqwest::Response| async move { response.text().await.unwrap() };
    assert_eq!(
        error(add(&app, &address, None, Some(CODE)).await).await,
        r#"{"error":"serial"}"#
    );
    assert_eq!(
        error(add(&app, &address, Some(SERIAL), None).await).await,
        r#"{"error":"token"}"#
    );
    let wrong = add(&app, &address, Some(SERIAL), Some("00000000")).await;
    assert_eq!(wrong.status(), 422);
    assert_eq!(saved(&db).await, 0);
    let added = add(&app, &address, Some(SERIAL), Some(CODE)).await;
    assert_eq!(added.status(), 201);
    let (protocol, serial): (String, Option<String>) =
        sqlx::query_as("select protocol, serial from printers")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(
        (protocol.as_str(), serial.as_deref()),
        ("bambu", Some(SERIAL))
    );
}

#[tokio::test]
async fn a_wrong_serial_is_reported_as_a_printer_that_sent_nothing() {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let silent = add(&app, &address, Some("01P00A000000000"), Some(CODE)).await;
    assert_eq!(silent.text().await.unwrap(), r#"{"error":"silent"}"#);
    assert_eq!(saved(&db).await, 0);
}

#[tokio::test]
async fn a_printer_without_developer_mode_is_not_saved() {
    let printer = Printer::printing(false);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let refused = add(&app, &address, Some(SERIAL), Some(CODE)).await;
    assert_eq!(
        refused.text().await.unwrap(),
        r#"{"error":"developer_mode"}"#
    );
    assert_eq!(saved(&db).await, 0);
}

#[tokio::test]
async fn a_saved_x1c_reports_its_job_temperatures_trays_and_light_without_its_code() {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    add(&app, &address, Some(SERIAL), Some(CODE)).await;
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
    assert_eq!(details["notices"], 1);
    assert_eq!(
        (details["layer"].clone(), details["total_layers"].clone()),
        (json!(12), json!(240))
    );
    assert_eq!(details["units"][0]["name"], "AMS");
    assert_eq!(details["units"][0]["humidity"], 34.0);
    assert_eq!(listed["slots"][0]["unit"], 0);
    assert_eq!(listed["slots"][0]["remaining"], 94.0);
    assert_eq!(listed["slots"][0]["filament"]["id"], "GFA00");
    assert!(!listed.to_string().contains(CODE));
}

#[tokio::test]
async fn pause_resume_stop_and_the_light_are_sent_and_followed() {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let created: Value = add(&app, &address, Some(SERIAL), Some(CODE))
        .await
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap();
    listed_when(&app, |printer| printer["job_state"] == "printing").await;
    assert_eq!(control(&app, id, "pause").await.status(), 204);
    listed_when(&app, |printer| printer["job_state"] == "paused").await;
    assert_eq!(control(&app, id, "light_on").await.status(), 204);
    listed_when(&app, |printer| printer["light_on"] == true).await;
    assert_eq!(control(&app, id, "resume").await.status(), 204);
    assert_eq!(control(&app, id, "stop").await.status(), 204);
    listed_when(&app, |printer| printer["job_state"] == "error").await;
    assert_eq!(printer.sent(), ["pause", "light on", "resume", "stop"]);
}

#[tokio::test]
async fn a_saved_x1cs_spool_is_described_from_the_filament_catalogue() {
    let catalogue = r##"{"version": "test", "attribution": "", "filaments": [{"brand": "Bambu Lab",
        "name": "PLA Basic", "material": "PLA", "bambu": "GFA00", "density": 1.24, "nozzle": [190, 230],
        "bed": [35, 45], "colors": [["Orange", "#FF8A00"], ["Bambu Green", "#00AE42"]]}]}"##;
    let printer = Printer::printing(true);
    printer.report.lock().unwrap()["print"]["device"] = json!({
        "extruder": {"info": [{"id": 0, "temp": 219}]},
        "nozzle": {"tar_id": 255, "info": [
            {"id": 0, "addr_id": 0, "type": "HS01", "diameter": 0.4, "fila_id": "GFA00", "tray_type": "PLA"},
            {"id": 17, "type": "HS01", "diameter": 0.4, "fila_id": "GFX01", "tray_type": "PETG"}
        ]}
    });
    let address = broker(&printer);
    let db = database().await;
    let options = common::Options {
        filaments: std::sync::Arc::new(prism3d::Catalog::parse(catalogue).unwrap()),
        ..common::Options::default()
    };
    let app = common::serve_with(&db.pool, options).await;
    add(&app, &address, Some(SERIAL), Some(CODE)).await;
    let listed = listed_when(&app, |printer| printer["slots"].is_array()).await;
    let filament = &listed["slots"][0]["filament"];
    assert_eq!(filament["catalogued"], true);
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
}

#[tokio::test]
async fn an_idle_x1c_takes_a_nozzle_temperature_as_a_gcode_line_but_not_while_running() {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let created: Value = add(&app, &address, Some(SERIAL), Some(CODE))
        .await
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap();
    let set = |target: f64| {
        reqwest::Client::new()
            .post(format!("{}/api/printers/{id}/controls", app.url))
            .json(&json!({ "control": "set_temperature", "heater": "T1", "target": target }))
            .send()
    };
    listed_when(&app, |printer| printer["job_state"] == "printing").await;
    assert_eq!(set(220.0).await.unwrap().status(), 409);
    // Stopping ends the job: the fake reports it failed, so the printer is no longer printing.
    assert_eq!(control(&app, id, "stop").await.status(), 204);
    listed_when(&app, |printer| printer["job_state"] == "error").await;
    assert_eq!(set(220.0).await.unwrap().status(), 204);
    assert_eq!(received(&printer, 2).await, ["stop", "M104 S220"]);
}

async fn post(app: &App, id: &str, body: Value) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{}/api/printers/{id}/controls", app.url))
        .json(&body)
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn an_x1c_fan_is_set_while_printing_with_m106() {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let created: Value = add(&app, &address, Some(SERIAL), Some(CODE))
        .await
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap();
    let listed = listed_when(&app, |printer| printer["details"]["fans"][0]["id"] == "1").await;
    assert_eq!(
        listed["details"]["fans"],
        json!([
            {"label": "Part", "percent": 100.0, "id": "1"},
            {"label": "Auxiliary", "percent": 0.0, "id": "2"}
        ])
    );
    let set = json!({"control": "set_fan", "fan": "2", "percent": 50});
    assert_eq!(post(&app, id, set).await.status(), 204);
    assert_eq!(received(&printer, 1).await, ["M106 P2 S128"]);
}

#[tokio::test]
async fn an_h2_sets_fans_with_set_fan_and_switches_its_air_duct_only_when_idle() {
    let printer = Printer::printing(true).with_air_duct();
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let created: Value = add(&app, &address, Some(SERIAL), Some(CODE))
        .await
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap();
    let listed = listed_when(&app, |printer| {
        printer["job_state"] == "printing" && printer["details"]["air_duct"].is_object()
    })
    .await;
    assert_eq!(
        listed["details"]["air_duct"],
        json!({"mode": 0, "modes": [0, 1]})
    );
    let fan = json!({"control": "set_fan", "fan": "1", "percent": 70});
    assert_eq!(post(&app, id, fan).await.status(), 204);
    let heating = json!({"control": "set_air_duct", "mode": 1});
    let busy = post(&app, id, heating.clone()).await;
    assert_eq!(busy.status(), 409);
    assert_eq!(busy.text().await.unwrap(), r#"{"error":"printing"}"#);
    assert_eq!(control(&app, id, "stop").await.status(), 204);
    listed_when(&app, |printer| printer["job_state"] == "error").await;
    assert_eq!(post(&app, id, heating).await.status(), 204);
    assert_eq!(
        received(&printer, 3).await,
        ["set_fan 1 70", "stop", "set_airduct 1"]
    );
}

async fn jog(app: &App, id: &str, axis: &str, distance: f64) -> reqwest::Response {
    post(
        app,
        id,
        json!({"control": "jog", "axis": axis, "distance": distance}),
    )
    .await
}

#[tokio::test]
async fn an_x1c_homes_with_g28_and_then_jogs_by_gcode_with_its_soft_limits_on() {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let created: Value = add(&app, &address, Some(SERIAL), Some(CODE))
        .await
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap();
    listed_when(&app, |printer| printer["job_state"] == "printing").await;
    assert_eq!(jog(&app, id, "x", 10.0).await.status(), 409);
    assert_eq!(control(&app, id, "stop").await.status(), 204);
    let listed = listed_when(&app, |printer| printer["job_state"] == "error").await;
    assert_eq!(listed["details"]["motion"]["homed"], "");
    assert_eq!(
        listed["details"]["motion"]["steps"],
        json!([1.0, 10.0, 50.0])
    );
    assert_eq!(listed["details"]["motion"]["can_extrude"], true);
    let not_homed = jog(&app, id, "x", 10.0).await;
    assert_eq!(not_homed.text().await.unwrap(), r#"{"error":"not_homed"}"#);
    assert_eq!(control(&app, id, "home").await.status(), 204);
    listed_when(&app, |printer| {
        printer["details"]["motion"]["homed"] == "xyz"
    })
    .await;
    assert_eq!(jog(&app, id, "x", 50.0).await.status(), 204);
    assert_eq!(jog(&app, id, "e", 10.0).await.status(), 204);
    assert_eq!(
        received(&printer, 4).await,
        [
            "stop",
            "G28",
            "M211 S \nM211 X1 Y1 Z1\nM1002 push_ref_mode\nG91 \nG1 X50.0 F3000\nM1002 pop_ref_mode\nM211 R",
            "M83 \nG0 E10.0 F900"
        ]
    );
}

#[tokio::test]
async fn an_h2_homes_and_jogs_by_command_in_1_and_10_mm_steps() {
    let printer = Printer::printing(true).with_air_duct();
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let created: Value = add(&app, &address, Some(SERIAL), Some(CODE))
        .await
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap();
    listed_when(&app, |printer| printer["job_state"] == "printing").await;
    assert_eq!(control(&app, id, "home").await.status(), 409);
    assert_eq!(control(&app, id, "stop").await.status(), 204);
    let listed = listed_when(&app, |printer| printer["job_state"] == "error").await;
    assert_eq!(listed["details"]["motion"]["steps"], json!([1.0, 10.0]));
    assert_eq!(control(&app, id, "home").await.status(), 204);
    listed_when(&app, |printer| {
        printer["details"]["motion"]["homed"] == "xyz"
    })
    .await;
    assert_eq!(jog(&app, id, "y", -10.0).await.status(), 204);
    assert_eq!(jog(&app, id, "z", 50.0).await.status(), 422);
    assert_eq!(jog(&app, id, "e", -1.0).await.status(), 204);
    assert_eq!(
        received(&printer, 4).await,
        [
            "stop",
            "back_to_center",
            r#"xyz_ctrl "Y" -1 1"#,
            "set_extrusion_length 0 -1"
        ]
    );
}
