use super::*;

#[path = "../bambu/mqtt.rs"]
mod mqtt;

#[tokio::test]
async fn power_off_refuses_bambu_idle_during_unconfirmed_manual_motion() {
    let workshop = PowerWorkshop::start().await;
    let serial = "00M000000000000";
    let code = "12345678";
    let (sent, mut motion) = tokio::sync::mpsc::unbounded_channel();
    let address = mqtt::broker(serial, code, move |request| {
        if request.pointer("/pushing/command") == Some(&json!("pushall")) {
            // IDLE stays unchanged after Home and Jog. The fake sends no completion report.
            return vec![json!({"print": {
                "fun": "41C18FFF", "gcode_state": "IDLE", "home_flag": 7,
                "nozzle_temper": 30, "nozzle_target_temper": 0
            }})];
        }
        if let Some(gcode) = request.pointer("/print/param").and_then(Value::as_str) {
            let _ = sent.send(gcode.to_owned());
        }
        vec![]
    });
    workshop.ha.states.lock().unwrap()[5]["state"] = json!("on");
    sqlx::query(
        "update printers set address = $2, protocol = 'bambu', model = 'bambu-x1c', \
         serial = $3, access_token = $4 where id = $1",
    )
    .bind(workshop.printer)
    .bind(address)
    .bind(serial)
    .bind(code)
    .execute(&workshop.db.pool)
    .await
    .unwrap();
    let app = &workshop.app.state;
    prism3d::resume(&app.pool, &app.http, &app.sessions)
        .await
        .unwrap();
    let revision = bind(&workshop).await;
    let control = format!(
        "{}/api/printers/{}/controls",
        workshop.app.url, workshop.printer
    );
    wait_for_idle_motion(&workshop).await;

    for (body, wanted) in [
        (json!({"control": "home"}), "G28"),
        (
            json!({"control": "jog", "axis": "x", "distance": 1}),
            "G1 X1.0",
        ),
    ] {
        let response = workshop
            .http
            .post(&control)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let published = tokio::time::timeout(Duration::from_secs(3), motion.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(
            published.lines().any(|line| line.starts_with(wanted)),
            "{published}"
        );

        let off = switch(&workshop, json!({"state": "off", "revision": revision})).await;
        assert_eq!(off.status(), StatusCode::CONFLICT);
        assert_eq!(
            off.json::<Value>().await.unwrap()["code"],
            "printer_power_off_motion_unverified"
        );
        assert_no_service(&workshop);
    }

    workshop.ha.states.lock().unwrap()[5]["state"] = json!("off");
    let on = switch(&workshop, json!({"state": "on", "revision": revision})).await;
    assert_eq!(on.status(), StatusCode::NO_CONTENT);
    assert_service(&workshop, "turn_on");
}

async fn wait_for_idle_motion(workshop: &PowerWorkshop) {
    // Controls use the saved motion capabilities, populated by the first live poll.
    for _ in 0..100 {
        let printers: Vec<Value> = workshop
            .http
            .get(format!("{}/api/printers", workshop.app.url))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if printers[0]["job_state"] == "standby" && printers[0]["details"]["motion"].is_object() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the fake printer did not report its idle motion capabilities");
}
