//! Fixture-based checks of fault reporting through Moonraker, the session, and the web API.

use super::*;

#[tokio::test]
async fn a_u1_shows_current_guidance_for_paused_and_failed_jobs() {
    let db = common::database().await;
    let app = common::serve(&db.pool).await;
    let fake = fake_moonraker(true).await;
    let pickup = [2, 523, 1, 21];
    set_print_fault(&fake, "paused", pickup).await;
    let created = add_printer(&app, "", &snapmaker(&fake.address)).await;
    assert_eq!(created.status(), 201);

    let paused = wait_for_status(&app, "snapmaker-u1", "paused").await;
    let error = &paused["errors"][0];
    assert_eq!(error["title"], "Toolhead couldn’t attach");
    assert!(
        error["detail"]
            .as_str()
            .unwrap()
            .contains("seated squarely")
    );
    assert_eq!(error["level"], "act");
    assert_eq!(error["code"], "0002-0523-0001-0021");
    assert_eq!(
        error["link"],
        "https://wiki.snapmaker.com/en/snapmaker_u1/troubleshooting/u1_toolhead_2_picking_failure"
    );
    assert!(error.get("said").is_none());

    // Even with the old exception still attached, a resumed print has no current fault.
    set_print_fault(&fake, "printing", pickup).await;
    let resumed = wait_for_status(&app, "snapmaker-u1", "printing").await;
    assert!(resumed["errors"].as_array().is_none_or(Vec::is_empty));

    set_print_fault(&fake, "paused", [2, 523, 0, 35]).await;
    let unknown = wait_for_status(&app, "snapmaker-u1", "paused").await;
    let error = &unknown["errors"][0];
    assert_eq!(error["message"], "printer.needs_person");
    assert_eq!(error["code"], "0002-0523-0000-0035");
    assert!(error.get("link").is_none());

    set_print_fault(&fake, "error", [3, 528, 0, 27]).await;
    let failed = wait_for_status(&app, "snapmaker-u1", "error").await;
    assert_eq!(failed["errors"][0]["title"], "Homing failed");
    assert_eq!(failed["errors"][0]["level"], "stop");
    assert_eq!(failed["errors"][0]["code"], "0003-0528-0000-0027");
}

#[tokio::test]
async fn editing_the_model_to_generic_moonraker_disables_u1_fault_decoding() {
    let db = common::database().await;
    let app = common::serve(&db.pool).await;
    let fake = fake_moonraker(true).await;
    set_print_fault(&fake, "paused", [2, 523, 1, 21]).await;
    let created = add_printer(&app, "", &snapmaker(&fake.address)).await;
    assert_eq!(created.status(), 201);
    let body: Value = created.json().await.unwrap();
    let id = body["id"].as_str().unwrap().parse().unwrap();
    let u1 = wait_for_status(&app, "snapmaker-u1", "paused").await;
    assert_eq!(u1["errors"][0]["code"], "0002-0523-0001-0021");

    let mut changed = edit_body("Same printer", &fake.address);
    changed["model"] = json!("other-moonraker");
    assert_eq!(edit(&app, id, &changed).await.status(), 204);
    let generic = wait_for_printer(&app, |printer| {
        printer["model"]["id"] == "other-moonraker"
            && printer["job_state"] == "paused"
            && printer["errors"].as_array().is_none_or(Vec::is_empty)
    })
    .await;
    assert_eq!(generic["job_name"], "bracket.gcode");

    let mut failed = fault_stats("error", [3, 528, 0, 27]);
    failed["message"] = json!(" Heater extruder\0 not heating ");
    *fake.print_stats.write().await = Some(failed);
    let generic = wait_for_status(&app, "other-moonraker", "error").await;
    let error = &generic["errors"][0];
    assert_eq!(error["message"], "printer.failed");
    assert_eq!(error["said"], "Heater extruder not heating");
    assert!(error.get("code").is_none());
    assert!(error.get("link").is_none());
}

#[tokio::test]
async fn an_ordinary_u1_pause_or_bad_exception_keeps_the_job_and_readings() {
    let db = common::database().await;
    let app = common::serve(&db.pool).await;
    let fake = fake_moonraker(true).await;
    let created = add_printer(&app, "", &snapmaker(&fake.address)).await;
    assert_eq!(created.status(), 201);

    for (name, exception) in [
        ("absent.gcode", None),
        ("empty.gcode", Some(json!({}))),
        ("malformed.gcode", Some(json!("not an exception object"))),
    ] {
        let mut stats = json!({"state": "paused", "filename": name});
        if let Some(exception) = exception {
            stats["exception"] = exception;
        }
        *fake.print_stats.write().await = Some(stats);
        let paused = wait_for_printer(&app, |printer| printer["job_name"] == name).await;
        assert_eq!(paused["status"], "connected");
        assert_eq!(paused["job_state"], "paused");
        assert_eq!(paused["bed_temp"], 60.0);
        assert!(paused["errors"].as_array().is_none_or(Vec::is_empty));
    }
}

async fn set_print_fault(fake: &FakeMoonraker, state: &str, code: [u16; 4]) {
    *fake.print_stats.write().await = Some(fault_stats(state, code));
}

fn fault_stats(state: &str, [level, id, index, code]: [u16; 4]) -> Value {
    json!({
        "state": state,
        "filename": "bracket.gcode",
        "exception": {
            "level": level, "id": id, "index": index, "code": code,
            "message": "Fixture text, not the card's guidance"
        }
    })
}

async fn wait_for_status(app: &App, model: &str, state: &str) -> Value {
    wait_for_printer(app, |printer| {
        printer["model"]["id"] == model && printer["job_state"] == state
    })
    .await
}

async fn wait_for_printer(app: &App, predicate: impl Fn(&Value) -> bool) -> Value {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let printers: Vec<Value> = serde_json::from_str(&list_printers(app, "").await).unwrap();
            if let Some(matched) = printers.into_iter().find(&predicate) {
                return matched;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the printer never reached the expected status")
}
