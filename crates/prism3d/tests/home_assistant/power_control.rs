use super::*;
use sqlx::Connection;

#[path = "bambu_power_control.rs"]
mod bambu;

#[tokio::test]
async fn members_cannot_switch_an_outlet_even_if_the_last_poll_was_idle() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    crate::machines_sql!(
        &workshop.db.pool,
        sqlx::query("update printers set job_state='standby' where id=$1").bind(workshop.printer),
        execute
    )
    .unwrap();
    let cookie = common::session_cookie(&workshop.db.host_pool, common::test_provider().id).await;
    let response = workshop
        .http
        .post(format!(
            "{}/api/home-assistant/power/{}/switch",
            workshop.app.url, workshop.printer
        ))
        .header("cookie", cookie)
        .json(&json!({"state":"off","revision":revision}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_no_service(&workshop);
}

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
async fn power_off_targets_only_the_bound_switch_without_a_reachable_printer() {
    let workshop = PowerWorkshop::start().await;
    workshop.ha.states.lock().unwrap()[5]["state"] = json!("on");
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
    workshop.ha.states.lock().unwrap()[5]["state"] = json!("on");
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
            () = observe_switch_writer(&workshop.db.pool) => {}
        }
        resume.send(()).unwrap();
        assert_eq!(binding.await.status(), StatusCode::OK);
    };
    let (response, ()) = tokio::join!(command, bind_other);
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_service(&workshop, "turn_on");
}

async fn observe_switch_writer(pool: &Pool) {
    match pool {
        Pool::Postgres(pool) => wait_for_pg_waiter(pool, None).await,
        Pool::Sqlite(pool) => {
            // SQLite doesn't report queued requests. A separate zero-wait connection
            // proves the in-flight switch owns the writer slot until acknowledgement.
            let options = sqlx::sqlite::SqliteConnectOptions::new()
                .filename(pool.connect_options().get_filename())
                .busy_timeout(Duration::ZERO);
            let mut probe = sqlx::SqliteConnection::connect_with(&options)
                .await
                .unwrap();
            let Err(sqlx::Error::Database(error)) = probe.begin_with("BEGIN IMMEDIATE").await
            else {
                panic!("the in-flight switch should exclude SQLite writers");
            };
            assert_eq!(error.code().as_deref(), Some("5")); // SQLITE_BUSY
        }
    }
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
    let original_revision = Uuid::parse_str(original["revision"].as_str().unwrap()).unwrap();
    let request = json!({"state": "on", "revision": revision});
    let command = match &workshop.db.pool {
        Pool::Postgres(pool) => {
            let edit_path = format!("{path}?revision={original_revision}");
            switch_behind_pg_edit(&workshop, pool, other, &edit_path, request).await
        }
        Pool::Sqlite(pool) => {
            switch_behind_sqlite_edit(&workshop, pool, other, original_revision, request).await
        }
    };
    assert_eq!(command.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);
}

async fn switch_behind_pg_edit(
    workshop: &PowerWorkshop,
    pool: &sqlx::PgPool,
    other: Uuid,
    edit_path: &str,
    request: Value,
) -> Response {
    let mut hold_binding = pool.begin().await.unwrap();
    let blocker: i32 = sqlx::query_scalar(
        "select pg_backend_pid() from printer_power_bindings where printer_id = $1 for update",
    )
    .bind(other)
    .fetch_one(&mut *hold_binding)
    .await
    .unwrap();
    let edit = workshop.put(edit_path, "meter", plug());
    tokio::pin!(edit);
    tokio::select! {
        response = &mut edit => panic!("edit finished before the row was unlocked: {response:?}"),
        () = wait_for_pg_waiter(pool, Some(blocker)) => {}
    }
    let command = switch(workshop, request);
    tokio::pin!(command);
    tokio::select! {
        response = &mut command => panic!("switch finished before the binding edit: {response:?}"),
        _ = &mut edit => panic!("edit finished despite the held row lock"),
        () = wait_for_pg_waiter(pool, None) => {}
    }
    hold_binding.rollback().await.unwrap();
    let (edit, command) = tokio::join!(edit, command);
    assert_eq!(edit.status(), StatusCode::OK);
    command
}

async fn switch_behind_sqlite_edit(
    workshop: &PowerWorkshop,
    pool: &sqlx::SqlitePool,
    other: Uuid,
    original_revision: Uuid,
    request: Value,
) -> Response {
    // SQLite cannot park the HTTP edit on a single binding row while it holds
    // the outlet guard. Stage the second owner on the sole writer instead.
    let mut edit = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    let staged = sqlx::query(
        "update printer_power_bindings set plug_state = 'switch.printer_plug',
         power = null, revision = $3 where printer_id = $1 and revision = $2",
    )
    .bind(other)
    .bind(original_revision)
    .bind(Uuid::new_v4())
    .execute(&mut *edit)
    .await
    .unwrap();
    assert_eq!(staged.rows_affected(), 1);

    let command = switch(workshop, request);
    tokio::pin!(command);
    tokio::select! {
        response = &mut command => panic!("switch finished before the binding edit: {response:?}"),
        () = wait_for_host_source_fence(&workshop.db.host_pool) => {}
    }
    edit.commit().await.unwrap();
    command.await
}

#[tokio::test]
async fn power_off_does_not_wait_for_a_hot_printing_printers_next_poll() {
    let workshop = PowerWorkshop::start().await;
    workshop.ha.states.lock().unwrap()[5]["state"] = json!("on");
    let revision = bind(&workshop).await;
    let poll_pause = start_printing_moonraker(&workshop).await;
    let (polled, resume) = poll_pause.arm();
    tokio::time::timeout(Duration::from_secs(3), polled)
        .await
        .expect("a printer poll should be in flight")
        .unwrap();
    let response = tokio::time::timeout(
        Duration::from_secs(3),
        switch(&workshop, json!({"state": "off", "revision": revision})),
    )
    .await;
    resume.send(()).unwrap();
    assert_eq!(
        response
            .expect("Off must not wait for a blocked printer poll")
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_service(&workshop, "turn_off");
}

#[tokio::test]
async fn revocation_during_outlet_verification_prevents_dispatch() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    let (requested, resume) = workshop.ha.snapshot_pause.arm();
    let command = switch(&workshop, json!({"state": "off", "revision": revision}));
    let revoke = async {
        tokio::time::timeout(Duration::from_secs(3), requested)
            .await
            .unwrap()
            .unwrap();
        sqlx::query("update profiles set access_version=access_version+1")
            .execute(&workshop.db.host_pool)
            .await
            .unwrap();
        resume.send(()).unwrap();
    };
    let (response, ()) = tokio::join!(command, revoke);
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_no_service(&workshop);
}

#[tokio::test]
async fn rotation_during_preflight_rejects_the_socket_authenticated_with_the_old_credential() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    let (requested, resume) = workshop.ha.snapshot_pause.arm();
    let command = switch(&workshop, json!({"state": "on", "revision": revision}));
    let rotate = async {
        requested.await.unwrap();
        let settings = format!("{}{SETTINGS}", workshop.app.url);
        save_connection(&workshop.http, &settings, &workshop.ha.url, ROTATED_TOKEN).await;
        resume.send(()).unwrap();
    };
    let (response, ()) = tokio::join!(command, rotate);
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let error = response.json::<Value>().await.unwrap();
    assert_eq!(error["code"], "home_assistant_power_binding_changed");
    assert_no_service(&workshop);
}

#[tokio::test]
async fn the_switch_does_not_dispatch_when_host_cannot_recheck_its_grant_or_credential() {
    for fault in [
        "alter table profiles rename to missing_profiles",
        "alter table home_assistant_connection rename to missing_source",
    ] {
        let workshop = PowerWorkshop::start().await;
        let revision = bind(&workshop).await;
        let (requested, resume) = workshop.ha.snapshot_pause.arm();
        let command = switch(&workshop, json!({"state": "on", "revision": revision}));
        let interrupt = async {
            tokio::time::timeout(Duration::from_secs(3), requested)
                .await
                .unwrap()
                .unwrap();
            sqlx::query(sqlx::AssertSqlSafe(fault))
                .execute(&workshop.db.host_pool)
                .await
                .unwrap();
            resume.send(()).unwrap();
        };
        let (response, ()) = tokio::join!(command, interrupt);
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_no_service(&workshop);
    }
}

#[tokio::test]
async fn rotation_waits_for_the_in_flight_switch_acknowledgement() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    let (requested, resume) = workshop.ha.service_pause.arm();
    let command = switch(&workshop, json!({"state": "on", "revision": revision}));
    let rotate = async {
        requested.await.unwrap();
        let settings = format!("{}{SETTINGS}", workshop.app.url);
        let rotation = save_connection(&workshop.http, &settings, &workshop.ha.url, ROTATED_TOKEN);
        tokio::pin!(rotation);
        tokio::select! {
            () = &mut rotation => panic!("rotation completed before the command acknowledgement"),
            () = wait_for_pg_lock(&workshop.db.host_pool, None, "transactionid") => {}
        }
        resume.send(()).unwrap();
        rotation.await;
    };
    let (response, ()) = tokio::join!(command, rotate);
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_service(&workshop, "turn_on");
    assert_eq!(
        workshop.bindings().await["bindings"][0]["revision"],
        revision
    );
}

#[tokio::test]
async fn revocation_waits_for_acknowledgement_then_refuses_the_same_session() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    let request = json!({"state": "on", "revision": revision});
    let (requested, resume) = workshop.ha.service_pause.arm();
    let revoke = async {
        requested.await.unwrap();
        let revoke = sqlx::query("update profiles set access_version=access_version+1")
            .execute(&workshop.db.host_pool);
        tokio::pin!(revoke);
        tokio::select! {
            result = &mut revoke => panic!("revocation completed before acknowledgement: {result:?}"),
            () = wait_for_pg_lock(&workshop.db.host_pool, None, "transactionid") => {}
        }
        resume.send(()).unwrap();
        revoke.await.unwrap();
    };
    let (response, ()) = tokio::join!(switch(&workshop, request.clone()), revoke);
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        switch(&workshop, request).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_service(&workshop, "turn_on");
}

#[tokio::test]
async fn a_relink_invalidates_switch_confirmation_even_mid_preflight() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    let (requested, resume) = workshop.ha.snapshot_pause.arm();
    let command = switch(&workshop, json!({"state": "off", "revision": revision}));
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
    for state in ["on", "off"] {
        let stale = switch(&workshop, json!({"state": state, "revision": revision})).await;
        assert_eq!(stale.status(), StatusCode::CONFLICT);
    }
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
    let command = switch(&workshop, json!({"state": "off", "revision": revision}));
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
async fn power_switch_refuses_a_registry_change_while_waiting_for_its_binding_lock() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    let (lock, blocker) = hold_machines_write(
        &workshop.db.pool,
        "printer_power_bindings",
        "printer_id",
        workshop.printer,
    )
    .await;
    let command = switch(&workshop, json!({"state": "off", "revision": revision}));
    tokio::pin!(command);
    tokio::select! {
        response = &mut command => panic!("command did not wait on its binding: {response:?}"),
        () = wait_for_power_fence(&workshop.db, blocker) => {}
    }
    workshop.ha.entities.lock().unwrap()["entities"][5]["di"] = json!("outlet");
    lock.rollback().await.unwrap();
    assert_eq!(command.await.status(), StatusCode::CONFLICT);
    assert_no_service(&workshop);
}

#[tokio::test]
async fn power_off_does_not_dispatch_if_final_registry_verification_times_out() {
    let workshop = PowerWorkshop::start().await;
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
    let (response, resume_registry) = tokio::time::timeout(Duration::from_secs(12), async {
        tokio::join!(command(), stall_dispatch)
    })
    .await
    .expect("the command should fail closed without a registry reply");
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_no_service(&workshop);
    resume_registry.send(()).unwrap();

    // A new request can acquire the DB locks after the timeout.
    assert_eq!(command().await.status(), StatusCode::NO_CONTENT);
    assert_service(&workshop, "turn_off");
}

#[tokio::test]
async fn power_switch_provider_failure_has_no_provider_payload_and_does_not_retry() {
    let workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    let command = || switch(&workshop, json!({"state": "off", "revision": revision}));
    *workshop.ha.reject_service.lock().unwrap() = true;
    let response = command().await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = response.json::<Value>().await.unwrap();
    // The error envelope must not include the provider's payload.
    let fields: Vec<_> = body.as_object().unwrap().keys().collect();
    assert_eq!(fields, ["error"]);
    assert!(
        body["error"]
            .as_str()
            .is_some_and(|error| !error.is_empty())
    );
    assert!(!body.to_string().contains(TOKEN)); // allow-text-assert: the token is absent
    assert_service(&workshop, "turn_off");

    workshop.ha.services.lock().unwrap().clear();
    *workshop.ha.reject_service.lock().unwrap() = false;
    assert_eq!(command().await.status(), StatusCode::NO_CONTENT);
    assert_service(&workshop, "turn_off");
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
    let mut workshop = PowerWorkshop::start().await;
    let revision = bind(&workshop).await;
    workshop.app = anonymous::serve(&workshop.db).await;
    sqlx::query("update sign_in_policy set required = true")
        .execute(&workshop.db.host_pool)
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
    assert_mock_switch(&workshop.ha, service);
}

pub(super) fn assert_mock_switch(ha: &FakeHomeAssistant, service: &str) {
    let requests = ha.services.lock().unwrap();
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

async fn start_printing_moonraker(workshop: &PowerWorkshop) -> PausableReply {
    let pause = PausableReply::default();
    let poll = pause.clone();
    let address = common::serve_fake(
        Router::new()
            .route(
                "/printer/objects/list",
                get(move || {
                    let poll = poll.clone();
                    async move {
                        poll.wait().await;
                        axum::Json(json!({"result": {"objects": [
                            "print_stats", "virtual_sdcard", "idle_timeout", "extruder"
                        ]}}))
                    }
                }),
            )
            .route(
                "/printer/objects/query",
                get(|| async {
                    axum::Json(json!({"result": {"status": {
                        "print_stats": {"state": "printing"},
                        "virtual_sdcard": {"is_active": true, "progress": 0.5},
                        "idle_timeout": {"state": "Printing"},
                        "extruder": {"temperature": 215, "target": 220}
                    }}}))
                }),
            ),
    )
    .await;
    crate::machines_sql!(
        &workshop.db.pool,
        sqlx::query("update printers set address = $2 where id = $1")
            .bind(workshop.printer)
            .bind(format!("http://{address}")),
        execute
    )
    .unwrap();
    workshop.app.state.printer.resume().await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        let url = format!("{}/api/printers", workshop.app.url);
        loop {
            let printers = read_json(&workshop.http, &url).await;
            if printers[0]["job_state"] == "printing"
                && printers[0]["toolheads"][0]["temperature"] == 215.0
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the fake printer should report an active print and a hot nozzle");
    pause
}
