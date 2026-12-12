use super::*;

#[path = "../bambu/mqtt.rs"]
mod mqtt;

const H2D_SERIAL: &str = "094000000000000";
const X1C_SERIAL: &str = "00M000000000000";
const CODE: &str = "12345678";

async fn start_bambu(
    workshop: &PowerWorkshop,
    serial: &str,
    model: &str,
    report: Value,
) -> Arc<Mutex<Value>> {
    let report = Arc::new(Mutex::new(report));
    let current = report.clone();
    let address = mqtt::broker(serial, CODE, move |request| {
        if request.pointer("/pushing/command") == Some(&json!("pushall")) {
            vec![current.lock().unwrap().clone()]
        } else {
            vec![]
        }
    });
    workshop.ha.states.lock().unwrap()[5]["state"] = json!("on");
    sqlx::query(
        "update printers set address = $2, protocol = 'bambu', model = $3, \
         serial = $4, access_token = $5 where id = $1",
    )
    .bind(workshop.printer)
    .bind(address)
    .bind(model)
    .bind(serial)
    .bind(CODE)
    .execute(&workshop.db.pool)
    .await
    .unwrap();
    let app = &workshop.app.state;
    prism3d::resume(&app.pool, &app.http, &app.sessions)
        .await
        .unwrap();
    report
}

fn idle(device: Option<Value>) -> Value {
    let mut print = json!({
        "fun": "41C18FFF", "gcode_state": "IDLE", "nozzle_temper": 30, "nozzle_target_temper": 0
    });
    if let Some(device) = device {
        print["device"] = device;
    }
    json!({"print": print})
}

#[tokio::test]
async fn power_off_requires_the_modern_nozzles_even_if_legacy_fields_read_cool() {
    let workshop = PowerWorkshop::start().await;
    // A user-selected legacy model does not turn an H2D's stale fields into evidence.
    let report = start_bambu(&workshop, H2D_SERIAL, "bambu-x1c", idle(None)).await;
    let revision = bind(&workshop).await;
    let request = || switch(&workshop, json!({"state": "off", "revision": revision}));
    for device in [
        Some(json!({"extruder": {"info": []}})),
        Some(json!({"extruder": {"info": null}})),
        Some(json!({"extruder": {"info": {}}})),
        Some(json!({"extruder": {"state": 0}})),
        Some(json!({"extruder": {"info": [{"id": 0, "temp": 24}]}})),
        Some(json!({"extruder": {"info": [{"id": 0, "temp": 24}, {"id": 0, "temp": 29}]}})),
        Some(json!({"extruder": {"info": [{"id": 0, "temp": 24}, {"temp": 29}]}})),
        Some(
            json!({"extruder": {"state": 1, "info": [{"id": 0, "temp": 24}, {"id": 1, "temp": 29}]}}),
        ),
        Some(json!({"extruder": {"info": [{"id": 0, "temp": 24}, {"id": 1}]}})),
        None,
    ] {
        *report.lock().unwrap() = idle(device.clone());
        assert_eq!(request().await.status(), StatusCode::CONFLICT, "{device:?}");
        assert_no_service(&workshop);
    }
    *report.lock().unwrap() = idle(Some(json!({"extruder": {"info": [
        {"id": 0, "temp": 24}, {"id": 1, "temp": 210 * 65536 + 29}
    ]}})));
    assert_eq!(request().await.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);

    *report.lock().unwrap() = idle(Some(json!({"extruder": {"info": [
        {"id": 0, "temp": 24}, {"id": 1, "temp": 29}
    ]}})));
    assert_eq!(request().await.status(), StatusCode::NO_CONTENT);
    assert_service(&workshop, "turn_off");
}

#[tokio::test]
async fn power_off_requires_the_h3c_to_report_its_modern_extruder_count() {
    let workshop = PowerWorkshop::start().await;
    let report = start_bambu(&workshop, "32X000000000000", "bambu-h3c", idle(None)).await;
    let revision = bind(&workshop).await;
    let request = || switch(&workshop, json!({"state": "off", "revision": revision}));
    assert_eq!(request().await.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);

    *report.lock().unwrap() = idle(Some(json!({"extruder": {"state": 2, "info": [
        {"id": 0, "temp": 24}
    ]}})));
    assert_eq!(request().await.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);

    *report.lock().unwrap() = idle(Some(json!({"extruder": {"state": 1, "info": [
        {"id": 0, "temp": "24.5"}
    ]}})));
    assert_eq!(request().await.status(), StatusCode::NO_CONTENT);
    assert_service(&workshop, "turn_off");
}

#[tokio::test]
async fn power_off_rejects_invalid_packed_temperatures() {
    let workshop = PowerWorkshop::start().await;
    let report = start_bambu(&workshop, H2D_SERIAL, "bambu-h2d", idle(None)).await;
    let revision = bind(&workshop).await;
    for temp in [
        json!("NaN"),
        json!("inf"),
        json!("-inf"),
        json!(-1),
        json!(4_294_967_296_u64),
        json!(65_536.5),
    ] {
        *report.lock().unwrap() = idle(Some(json!({"extruder": {"info": [
            {"id": 0, "temp": 24}, {"id": 1, "temp": temp}
        ]}})));
        let response = switch(&workshop, json!({"state": "off", "revision": revision})).await;
        assert_eq!(response.status(), StatusCode::CONFLICT, "{temp}");
        assert!(
            response.json::<Value>().await.unwrap()["error"]
                .as_str()
                .unwrap()
                .contains("current printer status"),
            "{temp}",
        );
        assert_no_service(&workshop);
    }
}

#[tokio::test]
async fn power_off_does_not_treat_malformed_modern_bed_and_chamber_readings_as_off() {
    let workshop = PowerWorkshop::start().await;
    let report = start_bambu(&workshop, H2D_SERIAL, "bambu-h2d", idle(None)).await;
    let revision = bind(&workshop).await;
    for heater in ["bed", "ctc"] {
        let mut device = json!({"extruder": {"state": 2, "info": [
            {"id": 0, "temp": 24}, {"id": 1, "temp": 29}
        ]}});
        device[heater] = json!({"info": {"temp": "NaN"}});
        *report.lock().unwrap() = idle(Some(device));
        let response = switch(&workshop, json!({"state": "off", "revision": revision})).await;
        assert_eq!(response.status(), StatusCode::CONFLICT, "{heater}");
        assert_no_service(&workshop);
    }
}

#[tokio::test]
async fn power_off_still_accepts_the_legacy_x1c_nozzle() {
    let workshop = PowerWorkshop::start().await;
    let report = start_bambu(&workshop, X1C_SERIAL, "bambu-x1c", idle(None)).await;
    let revision = bind(&workshop).await;
    let request = || switch(&workshop, json!({"state": "off", "revision": revision}));
    *report.lock().unwrap() = idle(Some(json!({"extruder": {"info": []}})));
    assert_eq!(request().await.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);

    *report.lock().unwrap() = idle(None);
    assert_eq!(request().await.status(), StatusCode::NO_CONTENT);
    assert_service(&workshop, "turn_off");
}
