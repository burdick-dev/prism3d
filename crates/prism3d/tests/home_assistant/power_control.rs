use std::collections::HashMap;

use axum::extract::Query;

use super::*;

#[path = "bambu_power_control.rs"]
mod bambu;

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
        json!({
            "print_stats": {"state": "standby"},
            "idle_timeout": {"state": "Idle"},
            "extruder": {"temperature": 28, "target": 0}
        }),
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
async fn a_shared_switch_still_reports_readings_but_refuses_both_manual_commands() {
    let workshop = PowerWorkshop::start().await;
    start_printer(
        &workshop,
        json!({
            "print_stats": {"state": "standby"},
            "idle_timeout": {"state": "Idle"},
            "extruder": {"temperature": 28, "target": 0}
        }),
    )
    .await;
    let revision = bind(&workshop).await;
    let other = printer(&workshop.db.pool).await;
    let linked = workshop
        .put(&workshop.binding(other), "meter", plug())
        .await;
    assert_eq!(linked.status(), StatusCode::OK);
    let linked = linked.json::<Value>().await.unwrap();
    let readings = workshop.readings().await;
    let readings = readings["readings"].as_array().unwrap();
    assert_eq!(readings.len(), 2);
    assert!(readings.iter().all(|r| r["plug_state"]["state"] == "on"));
    for state in ["on", "off"] {
        let response = switch(&workshop, json!({"state": state, "revision": revision})).await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_no_service(&workshop);
    }
    assert_eq!(
        workshop.detach(&workshop.binding(other), &linked).await,
        StatusCode::NO_CONTENT,
    );
    assert_eq!(
        switch(&workshop, json!({"state": "off", "revision": revision}))
            .await
            .status(),
        StatusCode::NO_CONTENT,
    );
    assert_service(&workshop, "turn_off");
}

#[tokio::test]
async fn binding_a_second_printer_waits_for_the_in_flight_switch_command() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    let other = printer(&workshop.db.pool).await;
    let (requested, resume) = workshop.ha.service_pause.arm();
    let command = switch(&workshop, json!({"state": "on", "revision": revision}));
    let bind_other = async {
        tokio::time::timeout(Duration::from_secs(3), requested)
            .await
            .unwrap()
            .unwrap();
        let path = workshop.binding(other);
        let binding = workshop.put(&path, "meter", plug());
        tokio::pin!(binding);
        tokio::select! {
            response = &mut binding => panic!("binding completed before the switch: {response:?}"),
            () = wait_for_pg_waiter(&workshop.db.pool, None) => {}
        }
        resume.send(()).unwrap();
        assert_eq!(binding.await.status(), StatusCode::OK);
    };
    let (response, ()) = tokio::join!(command, bind_other);
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_service(&workshop, "turn_on");
}

#[tokio::test]
async fn a_switch_waiting_for_a_binding_edit_sees_the_new_owner_after_commit() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    let other = printer(&workshop.db.pool).await;
    let path = workshop.binding(other);
    let original = workshop
        .put(&path, "meter", json!({"power": "sensor.watts"}))
        .await;
    assert_eq!(original.status(), StatusCode::OK);
    let original = original.json::<Value>().await.unwrap();
    let edit_path = format!("{path}?revision={}", original["revision"].as_str().unwrap());
    let mut hold_binding = workshop.db.pool.begin().await.unwrap();
    let blocker: i32 = sqlx::query_scalar(
        "select pg_backend_pid() from printer_power_bindings where printer_id = $1 for update",
    )
    .bind(other)
    .fetch_one(&mut *hold_binding)
    .await
    .unwrap();
    let edit = workshop.put(&edit_path, "meter", plug());
    tokio::pin!(edit);
    tokio::select! {
        response = &mut edit => panic!("edit finished before the row was unlocked: {response:?}"),
        () = wait_for_pg_waiter(&workshop.db.pool, Some(blocker)) => {}
    }
    let command = switch(&workshop, json!({"state": "on", "revision": revision}));
    tokio::pin!(command);
    tokio::select! {
        response = &mut command => panic!("switch finished before the binding edit: {response:?}"),
        _ = &mut edit => panic!("edit finished despite the held row lock"),
        () = wait_for_pg_waiter(&workshop.db.pool, None) => {}
    }
    hold_binding.rollback().await.unwrap();
    let (edit, command) = tokio::join!(edit, command);
    assert_eq!(edit.status(), StatusCode::OK);
    assert_eq!(command.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);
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
    for mut evidence in [
        json!({"print_stats": {"state": "printing"}}),
        json!({"print_stats": {"state": "paused"}}),
        json!({"print_stats": {"state": "preparing"}}),
        json!({"print_stats": {"state": "standby"}, "virtual_sdcard": {"is_active": true}}),
        json!({"print_stats": {"state": "unknown"}}),
        json!({"print_stats": {"state": "standby"}, "extruder": {"temperature": 28, "target": 200}}),
        json!({"print_stats": {"state": "standby"}, "heater_bed": {"target": 50}}),
        json!({"print_stats": {"state": "standby"}, "toolhead": {"extruder": "extruder"}, "extruder": {"temperature": 28, "can_extrude": true}}),
        json!({"print_stats": {"state": "standby"}, "extruder": {"target": 0}}),
        json!({}),
    ] {
        if evidence.get("extruder").is_none() {
            evidence["extruder"] = json!({"temperature": 28, "target": 0});
        }
        evidence["idle_timeout"] = json!({"state": "Ready"});
        *printer.lock().unwrap() = evidence.clone();
        let response = switch(&workshop, json!({"state": "off", "revision": revision})).await;
        assert_eq!(response.status(), StatusCode::CONFLICT, "{evidence}");
        assert_no_service(&workshop);
    }
}

#[tokio::test]
async fn moonraker_power_off_requires_no_motion_even_when_no_sd_job_is_active() {
    let workshop = PowerWorkshop::start().await;
    let idle_job = json!({
        "print_stats": {"state": "standby"},
        "virtual_sdcard": {"is_active": false},
        "extruder": {"temperature": 28, "target": 0}
    });
    let printer = start_printer(&workshop, idle_job.clone()).await;
    let revision = bind(&workshop).await;
    let request = || switch(&workshop, json!({"state": "off", "revision": revision}));
    for (motion, expected_error) in [
        (Some(json!({"state": "Printing"})), "not idle"),
        (None, "current printer status"),
        (Some(json!({})), "current printer status"),
        (Some(json!({"state": 0})), "current printer status"),
        (Some(json!({"state": "unknown"})), "current printer status"),
    ] {
        let mut status = idle_job.clone();
        if let Some(motion) = motion {
            status["idle_timeout"] = motion;
        }
        *printer.lock().unwrap() = status.clone();
        let response = request().await;
        assert_eq!(response.status(), StatusCode::CONFLICT, "{status}");
        let body = response.json::<Value>().await.unwrap();
        assert!(body["error"].as_str().unwrap().contains(expected_error));
        assert_no_service(&workshop);
    }

    let mut stationary = idle_job;
    stationary["idle_timeout"] = json!({"state": "Ready"});
    *printer.lock().unwrap() = stationary;
    assert_eq!(request().await.status(), StatusCode::NO_CONTENT);
    assert_service(&workshop, "turn_off");
}

#[tokio::test]
async fn moonraker_power_off_checks_every_configured_generic_heater() {
    let workshop = PowerWorkshop::start().await;
    let heaters_off = json!({
        "print_stats": {"state": "standby"},
        "virtual_sdcard": {"is_active": false},
        "idle_timeout": {"state": "Ready"},
        "extruder": {"temperature": 28, "target": 0},
        "heater_generic chamber": {"temperature": 28, "target": 0},
        "heater_generic auxiliary": {"temperature": 28, "target": 0}
    });
    let printer = start_printer(&workshop, heaters_off.clone()).await;
    let revision = bind(&workshop).await;
    let request = || switch(&workshop, json!({"state": "off", "revision": revision}));
    for (heater, reading, expected_error) in [
        (
            "heater_generic chamber",
            Some(json!({"temperature": 28, "target": 60})),
            "heater is on",
        ),
        (
            "heater_generic auxiliary",
            Some(json!({"temperature": 28, "target": 0.5})),
            "heater is on",
        ),
        ("heater_generic chamber", None, "current printer status"),
        (
            "heater_generic chamber",
            Some(json!({"temperature": 28})),
            "current printer status",
        ),
        (
            "heater_generic auxiliary",
            Some(json!({"temperature": 28, "target": "0"})),
            "current printer status",
        ),
    ] {
        let mut status = heaters_off.clone();
        match reading {
            Some(reading) => status[heater] = reading,
            None => {
                status.as_object_mut().unwrap().remove(heater);
            }
        }
        *printer.lock().unwrap() = status.clone();
        let response = request().await;
        assert_eq!(response.status(), StatusCode::CONFLICT, "{status}");
        let body = response.json::<Value>().await.unwrap();
        assert!(body["error"].as_str().unwrap().contains(expected_error));
        assert_no_service(&workshop);
    }

    *printer.lock().unwrap() = heaters_off;
    assert_eq!(request().await.status(), StatusCode::NO_CONTENT);
    assert_service(&workshop, "turn_off");
}

#[tokio::test]
async fn power_off_refuses_a_hot_inactive_toolhead_until_both_nozzles_cool() {
    let workshop = PowerWorkshop::start().await;
    let reports = |inactive| {
        json!({
            "print_stats": {"state": "complete"},
            "idle_timeout": {"state": "Ready"},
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
    let version = Arc::new(Mutex::new(Some("1.4.1")));
    let reported = state.clone();
    let reported_version = version.clone();
    let address = common::serve_fake(
        Router::new()
            .route(
                "/api/v1/status",
                get(move || async move {
                    let (state, temp) = *reported.lock().unwrap();
                    axum::Json(
                        json!({"printer": {"state": state, "temp_nozzle": temp, "target_nozzle": 0}}),
                    )
                }),
            )
            .route(
                "/api/version",
                get(move || async move {
                    axum::Json(json!({"printer": *reported_version.lock().unwrap()}))
                }),
            ),
    )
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
    // PrusaLink's one temperature is only sufficient for confirmed single-nozzle hardware.
    for unknown_or_multinozzle in [Some("3.1.0"), Some("7.10.0"), None] {
        *version.lock().unwrap() = unknown_or_multinozzle;
        assert_eq!(request().await.status(), StatusCode::CONFLICT);
        assert_no_service(&workshop);
    }
    *version.lock().unwrap() = Some("1.4.1");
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
async fn power_switch_refuses_a_registry_change_after_preflight_reads_the_owner() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    let (requested, resume) = workshop.ha.snapshot_pause.arm();
    let command = switch(&workshop, json!({"state": "on", "revision": revision}));
    let reassign = async {
        tokio::time::timeout(Duration::from_secs(3), requested)
            .await
            .unwrap()
            .unwrap();
        workshop.ha.entities.lock().unwrap()["entities"][5]["di"] = json!("outlet");
        resume.send(()).unwrap();
    };
    let (response, ()) = tokio::join!(command, reassign);
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);
}

#[tokio::test]
async fn delayed_registry_verification_never_dispatches_after_the_off_proof_expires() {
    let workshop = PowerWorkshop::start().await;
    start_printer(
        &workshop,
        json!({
            "print_stats": {"state": "standby"},
            "idle_timeout": {"state": "Idle"},
            "extruder": {"temperature": 28, "target": 0}
        }),
    )
    .await;
    let revision = bind(&workshop).await;
    let (snapshot, resume) = workshop.ha.snapshot_pause.arm();
    let command = || switch(&workshop, json!({"state": "off", "revision": revision}));
    let stall_dispatch = async {
        snapshot.await.unwrap();
        let (registry, resume_registry) = workshop.ha.registry_pause.arm();
        resume.send(()).unwrap();
        registry.await.unwrap();
        resume_registry
    };
    let (response, resume_registry) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(command(), stall_dispatch)
    })
    .await
    .expect("the command should fail closed without a registry reply");
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);
    resume_registry.send(()).unwrap();

    // A new request can acquire both the DB locks and a fresh proof after the timeout.
    assert_eq!(command().await.status(), StatusCode::NO_CONTENT);
    assert_service(&workshop, "turn_off");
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
        .put(&workshop.binding(workshop.printer), "meter", plug())
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json::<Value>().await.unwrap()["revision"].clone()
}

fn plug() -> Value {
    json!({"plug_state": "switch.printer_plug"})
}

async fn wait_for_pg_waiter(pool: &sqlx::PgPool, blocker: Option<i32>) {
    // Wait for Postgres to observe a real lock wait instead of guessing which request won.
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let blocked: bool = sqlx::query_scalar(
                "select exists (
                    select 1 from pg_stat_activity
                    where wait_event_type = 'Lock'
                      and case when $1::int is null then wait_event = 'advisory'
                               else $1 = any(pg_blocking_pids(pid)) end
                )",
            )
            .bind(blocker)
            .fetch_one(pool)
            .await
            .unwrap();
            if blocked {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("expected the database operations to serialize");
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
    let mut objects = [
        "print_stats",
        "virtual_sdcard",
        "idle_timeout",
        "extruder",
        "heater_bed",
        "toolhead",
    ]
    .map(String::from)
    .to_vec();
    objects.extend(
        status
            .as_object()
            .unwrap()
            .keys()
            .filter(|name| *name == "extruder1" || name.starts_with("heater_generic "))
            .cloned(),
    );
    let status = Arc::new(Mutex::new(status));
    let current = status.clone();
    let address = common::serve_fake(
        Router::new()
            .route(
                "/printer/objects/list",
                get(move || {
                    let objects = objects.clone();
                    async move { axum::Json(json!({"result": {"objects": objects}})) }
                }),
            )
            .route(
                "/printer/objects/query",
                get(
                    move |Query(wanted): Query<HashMap<String, String>>| async move {
                        let mut status = current.lock().unwrap().clone();
                        status
                            .as_object_mut()
                            .unwrap()
                            .retain(|name, _| wanted.contains_key(name));
                        axum::Json(json!({"result": {"status": status}}))
                    },
                ),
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
