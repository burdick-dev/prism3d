use super::*;

#[tokio::test]
async fn power_on_targets_only_the_bound_switch_even_without_a_printer_session() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    assert_eq!(
        switch(&workshop, json!({"state": "on", "revision": revision}))
            .await
            .status(),
        StatusCode::NO_CONTENT,
    );
    assert_service(&workshop, "turn_on");
}

#[tokio::test]
async fn power_off_requires_a_fresh_idle_printer() {
    let workshop = PowerWorkshop::start().await;
    start_printer(
        &workshop,
        json!({"print_stats": {"state": "standby"}, "extruder": {"temperature": 28, "target": 0}}),
    )
    .await;
    let revision = bind(&workshop).await;
    assert_eq!(
        switch(&workshop, json!({"state": "off", "revision": revision}))
            .await
            .status(),
        StatusCode::NO_CONTENT,
    );
    assert_service(&workshop, "turn_off");
}

#[tokio::test]
async fn power_off_refuses_offline_printers_even_with_saved_idle_status() {
    let workshop = PowerWorkshop::start().await;
    sqlx::query("update printers set status = 'connected', job_state = 'standby' where id = $1")
        .bind(workshop.printer)
        .execute(&workshop.db.pool)
        .await
        .unwrap();
    let revision = bind(&workshop).await;
    let response = switch(&workshop, json!({"state": "off", "revision": revision})).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert!(
        response.json::<Value>().await.unwrap()["error"]
            .as_str()
            .unwrap()
            .contains("current printer status")
    );
    assert_no_service(&workshop);
}

#[tokio::test]
async fn power_off_refuses_unsafe_or_unknown_printer_evidence() {
    let workshop = PowerWorkshop::start().await;
    let printer = start_printer(&workshop, json!({})).await;
    let revision = bind(&workshop).await;
    for evidence in [
        json!({"print_stats": {"state": "printing"}}),
        json!({"print_stats": {"state": "paused"}}),
        json!({"print_stats": {"state": "preparing"}}),
        json!({"print_stats": {"state": "standby"}, "virtual_sdcard": {"is_active": true}}),
        json!({"print_stats": {"state": "unknown"}}),
        json!({"print_stats": {"state": "standby"}, "extruder": {"target": 200}}),
        json!({"print_stats": {"state": "standby"}, "heater_bed": {"target": 50}}),
        json!({"print_stats": {"state": "standby"}, "toolhead": {"extruder": "extruder"}, "extruder": {"can_extrude": true}}),
        json!({"print_stats": {"state": "standby"}, "extruder": {"target": 0}}),
        json!({}),
    ] {
        *printer.lock().unwrap() = evidence.clone();
        let response = switch(&workshop, json!({"state": "off", "revision": revision})).await;
        assert_eq!(response.status(), StatusCode::CONFLICT, "{evidence}");
        assert_no_service(&workshop);
    }
}

#[tokio::test]
async fn power_off_refuses_a_hot_inactive_toolhead_until_both_nozzles_cool() {
    let workshop = PowerWorkshop::start().await;
    let reports = |inactive| {
        json!({
            "print_stats": {"state": "complete"},
            "toolhead": {"extruder": "extruder"},
            "extruder": {"temperature": 28, "target": 0, "can_extrude": false},
            "extruder1": {"temperature": inactive, "target": 0}
        })
    };
    let printer = start_printer(&workshop, reports(215)).await;
    let revision = bind(&workshop).await;
    let request = || switch(&workshop, json!({"state": "off", "revision": revision}));
    assert_eq!(request().await.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);
    *printer.lock().unwrap() = reports(50);
    assert_eq!(request().await.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);
    let mut partial = reports(49);
    partial.as_object_mut().unwrap().remove("extruder1");
    *printer.lock().unwrap() = partial;
    assert_eq!(request().await.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);
    *printer.lock().unwrap() = reports(49);
    assert_eq!(request().await.status(), StatusCode::NO_CONTENT);
    assert_service(&workshop, "turn_off");
}

#[tokio::test]
async fn power_off_does_not_treat_prusalink_busy_as_idle() {
    let workshop = PowerWorkshop::start().await;
    let state = Arc::new(Mutex::new(("BUSY", 28)));
    let reported = state.clone();
    let address = common::serve_fake(Router::new().route(
        "/api/v1/status",
        get(move || async move {
            let (state, temp) = *reported.lock().unwrap();
            axum::Json(
                json!({"printer": {"state": state, "temp_nozzle": temp, "target_nozzle": 0}}),
            )
        }),
    ))
    .await;
    watch_printer(&workshop, "prusalink", address).await;
    let revision = bind(&workshop).await;
    let request = || switch(&workshop, json!({"state": "off", "revision": revision}));
    assert_eq!(request().await.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);
    *state.lock().unwrap() = ("NEW_UNKNOWN_STATE", 28);
    assert_eq!(request().await.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);
    *state.lock().unwrap() = ("FINISHED", 215);
    assert_eq!(request().await.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);
    *state.lock().unwrap() = ("IDLE", 28);
    assert_eq!(request().await.status(), StatusCode::NO_CONTENT);
    assert_service(&workshop, "turn_off");
}

#[tokio::test]
async fn a_relink_invalidates_switch_confirmation_even_mid_preflight() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    let (requested, resume) = workshop.ha.snapshot_pause.arm();
    let command = switch(&workshop, json!({"state": "on", "revision": revision}));
    let relink = async {
        tokio::time::timeout(Duration::from_secs(3), requested)
            .await
            .unwrap()
            .unwrap();
        let new_revision = bind(&workshop).await;
        assert_ne!(new_revision, revision);
        resume.send(()).unwrap();
    };
    let (response, ()) = tokio::join!(command, relink);
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let before = workshop.ha.commands.lock().unwrap().len();
    let stale = switch(&workshop, json!({"state": "on", "revision": revision})).await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    assert_eq!(workshop.ha.commands.lock().unwrap().len(), before);
    assert_no_service(&workshop);
}

#[tokio::test]
async fn power_switch_refuses_a_reowned_or_unavailable_entity() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    let set = || switch(&workshop, json!({"state": "on", "revision": revision}));
    workshop.ha.entities.lock().unwrap()["entities"][5]["di"] = json!("outlet");
    assert_eq!(set().await.status(), StatusCode::CONFLICT);
    workshop.ha.entities.lock().unwrap()["entities"][5]["di"] = json!("meter");
    workshop.ha.states.lock().unwrap()[5]["state"] = json!("unavailable");
    assert_eq!(set().await.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);
}

#[tokio::test]
async fn power_switch_provider_failure_has_no_provider_payload_and_does_not_retry() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    *workshop.ha.reject_service.lock().unwrap() = true;
    let response = switch(&workshop, json!({"state": "on", "revision": revision})).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = response.json::<Value>().await.unwrap();
    assert!(body["error"].as_str().unwrap().contains("Home Assistant"));
    assert!(!body.to_string().contains(TOKEN));
    assert_service(&workshop, "turn_on");
}

#[tokio::test]
async fn power_switch_does_not_accept_extra_targets_or_toggle() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    for body in [
        json!({"state": "toggle", "revision": revision}),
        json!({"state": "on", "revision": revision, "entity_id": "switch.other_plug"}),
        json!({"state": "on", "revision": "invalid"}),
    ] {
        assert_eq!(
            switch(&workshop, body).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_no_service(&workshop);
}

#[tokio::test]
async fn power_switch_requires_a_session_when_sign_in_is_enabled() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    sqlx::query("update sign_in_policy set required = true")
        .execute(&workshop.db.pool)
        .await
        .unwrap();
    assert_eq!(
        switch(&workshop, json!({"state": "on", "revision": revision}))
            .await
            .status(),
        StatusCode::UNAUTHORIZED,
    );
    assert_no_service(&workshop);
}

async fn bind(workshop: &PowerWorkshop) -> Value {
    let response = workshop
        .put(
            &workshop.binding(workshop.printer),
            "meter",
            json!({"plug_state": "switch.printer_plug"}),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json::<Value>().await.unwrap()["revision"].clone()
}

async fn switch(workshop: &PowerWorkshop, body: Value) -> Response {
    workshop
        .http
        .post(format!(
            "{}/api/home-assistant/power/{}/switch",
            workshop.app.url, workshop.printer
        ))
        .json(&body)
        .send()
        .await
        .unwrap()
}

fn assert_no_service(workshop: &PowerWorkshop) {
    assert!(workshop.ha.services.lock().unwrap().is_empty());
}

fn assert_service(workshop: &PowerWorkshop, service: &str) {
    let requests = workshop.ha.services.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let mut command = requests[0].clone();
    assert!(
        command
            .as_object_mut()
            .unwrap()
            .remove("id")
            .unwrap()
            .is_u64()
    );
    assert_eq!(
        command,
        json!({
            "type": "call_service", "domain": "switch", "service": service,
            "target": {"entity_id": "switch.printer_plug"}
        })
    );
}

async fn start_printer(workshop: &PowerWorkshop, status: Value) -> Arc<Mutex<Value>> {
    let single = &[
        "print_stats",
        "virtual_sdcard",
        "extruder",
        "heater_bed",
        "toolhead",
    ];
    let dual = &[
        "print_stats",
        "virtual_sdcard",
        "extruder",
        "extruder1",
        "heater_bed",
        "toolhead",
    ];
    let objects: &'static [&str] = if status.get("extruder1").is_some() {
        dual
    } else {
        single
    };
    let status = Arc::new(Mutex::new(status));
    let current = status.clone();
    let address = common::serve_fake(
        Router::new()
            .route(
                "/printer/objects/list",
                get(move || async move { axum::Json(json!({"result": {"objects": objects}})) }),
            )
            .route(
                "/printer/objects/query",
                get(move || async move {
                    axum::Json(json!({"result": {"status": current.lock().unwrap().clone()}}))
                }),
            ),
    )
    .await;
    watch_printer(workshop, "moonraker", address).await;
    status
}

async fn watch_printer(workshop: &PowerWorkshop, protocol: &str, address: String) {
    workshop.ha.states.lock().unwrap()[5]["state"] = json!("on");
    sqlx::query("update printers set address = $2, protocol = $3 where id = $1")
        .bind(workshop.printer)
        .bind(format!("http://{address}"))
        .bind(protocol)
        .execute(&workshop.db.pool)
        .await
        .unwrap();
    let app = &workshop.app.state;
    prism3d::resume(&app.pool, &app.http, &app.sessions)
        .await
        .unwrap();
}
