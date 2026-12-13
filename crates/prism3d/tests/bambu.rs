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
    assert!(!listed.to_string().contains(CODE));
}

/// Wakes the test when the session writes `printer_positions`: the writer notifies on commit, as
/// it does for the filament service, so the test awaits the write instead of polling for it.
async fn positions_written(db: &common::Database) -> sqlx::postgres::PgListener {
    let mut listener = sqlx::postgres::PgListener::connect_with(&db.pool)
        .await
        .unwrap();
    listener.listen("printer_positions").await.unwrap();
    listener
}

#[tokio::test]
async fn a_saved_printer_records_where_it_holds_spools_for_the_filament_service() {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let db = database().await;
    let mut written = positions_written(&db).await;
    let app = common::serve(&db.pool).await;
    add(&app, &address, Some(SERIAL), Some(CODE)).await;
    tokio::time::timeout(std::time::Duration::from_secs(10), written.recv())
        .await
        .expect("the session never wrote its positions")
        .unwrap();
    let rows: Vec<(String, i32, bool, Option<String>)> = sqlx::query_as(
        "select holder, position, loaded, material from printer_positions \
         order by holder, position",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        [
            ("ams:0".to_string(), 1, true, Some("PLA".to_string())),
            ("ams:0".to_string(), 2, false, None),
        ]
    );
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

/// The events the printer's one job has recorded, in order, as `kind` or `kind message level`.
async fn job_events(db: &common::Database, printer: &str) -> Vec<String> {
    sqlx::query_scalar(
        "select concat_ws(' ', kind, message, level) from job_events
         join jobs on jobs.id = job_events.job_id
         where jobs.printer_id = $1::uuid order by occurred_at, job_events.created_at",
    )
    .bind(printer)
    .fetch_all(&db.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn an_hms_error_is_shown_in_prism3ds_words_and_its_job_records_it_once() {
    let printer = Printer::printing(true);
    {
        let print = &mut printer.report.lock().unwrap()["print"];
        print["hms"] = json!([{"attr": 0x0300_A100, "code": 0x0001_0001}]);
        print["home_flag"] = json!(0);
    }
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let created: Value = add(&app, &address, Some(SERIAL), Some(CODE))
        .await
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap();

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

    assert_eq!(control(&app, id, "pause").await.status(), 204);
    let paused = ["started", "error temperature.chamber_hot act", "paused"];
    assert_eq!(events_until(&db, id, "paused").await, paused);

    // A restarted service carries on with the open job, and knows it has recorded the error.
    let uuid = id.parse().unwrap();
    app.state.sessions.stop(uuid);
    let restarted = prism3d::Sessions::new(std::time::Duration::from_millis(50));
    prism3d::resume(&db.pool, &reqwest::Client::new(), &restarted)
        .await
        .unwrap();
    assert_eq!(
        events_until(&db, id, "resumed").await,
        [paused.as_slice(), &["resumed"]].concat()
    );
    restarted.stop(uuid);
}

#[tokio::test]
async fn a_door_opened_during_a_print_is_a_check_with_its_time_and_act_once_the_print_pauses() {
    let printer = Printer::printing(true);
    printer.report.lock().unwrap()["print"]["hms"] = json!([]);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let created: Value = add(&app, &address, Some(SERIAL), Some(CODE))
        .await
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap();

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
    assert_eq!(control(&app, id, "pause").await.status(), 204);
    let paused = listed_when(&app, |printer| printer["job_state"] == "paused").await;
    assert_eq!(paused["errors"][0]["level"], "act");
    assert_eq!(paused["door_opened_at"], open["door_opened_at"]);
    assert_eq!(
        events_until(&db, id, "paused").await,
        ["started", "error enclosure.door_open check", "paused"]
    );

    // The fake sends a full report only when a session connects, so a new one sees the door shut.
    printer.report.lock().unwrap()["print"]["home_flag"] = json!(0);
    let uuid = id.parse().unwrap();
    app.state.sessions.stop(uuid);
    let restarted = prism3d::Sessions::new(std::time::Duration::from_millis(50));
    prism3d::resume(&db.pool, &reqwest::Client::new(), &restarted)
        .await
        .unwrap();
    let closed = listed_when(&app, |printer| printer["door_opened_at"].is_null()).await;
    assert_eq!(closed["errors"], json!([]));
    assert_eq!(closed["details"]["door_open"], false);
    restarted.stop(uuid);
}

#[tokio::test]
async fn a_model_without_a_door_sensor_stops_raising_the_door_and_keeps_what_was_read() {
    let printer = Printer::printing(true);
    printer.report.lock().unwrap()["print"]["hms"] = json!([]);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let created: Value = add(&app, &address, Some(SERIAL), Some(CODE))
        .await
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap();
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
    printer.report.lock().unwrap()["print"]["bed_temper"] = json!(70.0);
    let edited = reqwest::Client::new()
        .post(format!("{}/api/printers/{id}", app.url))
        .json(&json!({"name": "P1S", "address": address, "model": "bambu-p1s"}))
        .send()
        .await
        .unwrap();
    assert_eq!(edited.status(), 204);
    let edited = listed_when(&app, |printer| printer["bed_temp"] == 70.0).await;
    assert_eq!(edited["errors"], json!([]));
    assert!(edited["door_opened_at"].is_null());
    assert_eq!(bed(&app).await["points"][0]["value"], 55.0);
}

#[tokio::test]
async fn a_new_job_does_not_take_the_door_time_of_the_job_before() {
    let printer = Printer::printing(true);
    printer.report.lock().unwrap()["print"]["hms"] = json!([]);
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let created: Value = add(&app, &address, Some(SERIAL), Some(CODE))
        .await
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap();
    // Once the job has opened, so its start does not time the door after this sets it.
    let noted = ["started", "error enclosure.door_open check"];
    assert_eq!(events_until(&db, id, noted[1]).await, noted);
    // The door has been open for an hour.
    sqlx::query("update printers set door_opened_at = now() - interval '1 hour'")
        .execute(&db.pool)
        .await
        .unwrap();
    let hour_ago = listed_when(&app, |_| true).await["door_opened_at"].clone();
    let restart = |name: &'static str, percent: u32| {
        let print = &mut printer.report.lock().unwrap()["print"];
        print["subtask_name"] = json!(name);
        print["mc_percent"] = json!(percent);
        let uuid = id.parse().unwrap();
        app.state.sessions.stop(uuid);
        let restarted = prism3d::Sessions::new(std::time::Duration::from_millis(50));
        let pool = db.pool.clone();
        async move {
            prism3d::resume(&pool, &reqwest::Client::new(), &restarted)
                .await
                .unwrap();
            restarted
        }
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
}

#[tokio::test]
async fn an_ams_runout_pauses_the_card_and_names_the_slot_it_came_from() {
    let printer = Printer::printing(true);
    {
        let print = &mut printer.report.lock().unwrap()["print"];
        print["gcode_state"] = json!("PAUSE");
        print["home_flag"] = json!(0);
        print["hms"] = json!([{"attr": 0x0700_2100, "code": 0x0002_0001}]);
    }
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    add(&app, &address, Some(SERIAL), Some(CODE)).await;
    let paused = listed_when(&app, |printer| printer["errors"][0].is_object()).await;
    let error = &paused["errors"][0];
    assert_eq!(
        (&error["message"], &error["level"]),
        (&json!("filament.ran_out"), &json!("act"))
    );
    assert_eq!(error["slot"], json!({"unit": 0, "index": 2}));
    assert_eq!(paused["slots"][1]["unit"], 0);
    assert_eq!(paused["slots"][1]["index"], 2);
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
async fn a_saved_x1cs_spool_is_described_from_the_filament_catalog() {
    let catalog = r##"{"version": "test", "attribution": "", "filaments": [{"brand": "Bambu Lab",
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
        filaments: std::sync::Arc::new(prism3d::Catalog::parse(catalog).unwrap()),
        ..common::Options::default()
    };
    let app = common::serve_with(&db.pool, options).await;
    add(&app, &address, Some(SERIAL), Some(CODE)).await;
    let listed = listed_when(&app, |printer| printer["slots"].is_array()).await;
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

#[tokio::test]
async fn a_bed_the_printer_reports_a_heater_fault_on_can_only_be_turned_off() {
    // The fake's HMS entry 0300-0100-0001-0001 is a fault on the bed heater.
    let printer = Printer::printing(true);
    printer.report.lock().unwrap()["print"]["gcode_state"] = json!("IDLE");
    let address = broker(&printer);
    let db = database().await;
    let app = common::serve(&db.pool).await;
    let created: Value = add(&app, &address, Some(SERIAL), Some(CODE))
        .await
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap();
    listed_when(&app, |printer| printer["errors"][0]["place"] == "heater").await;
    let set = |target: f64| {
        post(
            &app,
            id,
            json!({ "control": "set_temperature", "heater": "bed", "target": target }),
        )
    };
    let refused = set(60.0).await;
    assert_eq!(refused.status(), 422);
    assert_eq!(
        refused.json::<Value>().await.unwrap()["error"],
        "heater_fault"
    );
    assert_eq!(set(0.0).await.status(), 204);
    assert_eq!(received(&printer, 1).await, ["M140 S0"]);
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
        let certificate =
            rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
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
async fn the_plate_being_printed_is_read_from_the_jobs_3mf_over_ftps_without_the_rest() {
    let printer = Printer::printing(true);
    printer.report.lock().unwrap()["print"]["gcode_file"] = json!("/data/Metadata/plate_2.gcode");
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
    let app = common::serve_with(&db.pool, options).await;
    add(&app, &address, Some(SERIAL), Some(CODE)).await;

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
}

#[tokio::test]
async fn what_the_slicer_planned_is_recorded_for_the_ams_position_the_printer_maps_it_to() {
    let printer = Printer::printing(true);
    {
        let mut report = printer.report.lock().unwrap();
        report["print"]["gcode_file"] = json!("/data/Metadata/plate_2.gcode");
        // Project filament 1 unused; filament 2 from AMS 0, tray 0.
        report["print"]["mapping"] = json!([65535, 0]);
    }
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
    let mut written = sqlx::postgres::PgListener::connect_with(&db.pool)
        .await
        .unwrap();
    written.listen("job_usage").await.unwrap();
    let options = common::Options {
        sessions: prism3d::Sessions::with_bambu_files_port(
            std::time::Duration::from_millis(50),
            port,
        ),
        ..common::Options::default()
    };
    let app = common::serve_with(&db.pool, options).await;
    add(&app, &address, Some(SERIAL), Some(CODE)).await;

    tokio::time::timeout(std::time::Duration::from_secs(20), written.recv())
        .await
        .expect("the job's usage was never written")
        .unwrap();
    let rows: Vec<(String, bool, Option<f64>, Option<f64>)> = sqlx::query_as(
        "select holder || ' ' || position, fed, slicer_grams, percent_at_start from job_usage \
         join jobs on jobs.id = job_usage.job_id where jobs.name = 'Benchy'",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        [("ams:0 1".to_string(), true, Some(12.34), None)],
        "an untagged spool has no percent, only the slicer's grams"
    );
}
