use super::*;
use printer_service::database::Pool;
use std::time::Duration;

async fn separate_pool(pool: &Pool, max_connections: u32) -> sqlx::Result<Pool> {
    let acquire_timeout = Duration::from_secs(2);
    match pool {
        Pool::Postgres(pool) => sqlx::postgres::PgPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(acquire_timeout)
            .connect_with((*pool.connect_options()).clone())
            .await
            .map(Pool::Postgres),
        Pool::Sqlite(pool) => sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(acquire_timeout)
            .connect_with((*pool.connect_options()).clone())
            .await
            .map(Pool::Sqlite),
    }
}

async fn mode(printer: &Printer, fun: Option<Value>) {
    let mut print = printer.print.lock().await;
    if let Some(fun) = fun {
        print.insert("fun".into(), fun);
    } else {
        print.remove("fun");
        // Match the existing older-firmware full-report shape, without inferring from flag3.
        print.insert("flag3".into(), json!(0));
        for i in 0..30 {
            print.insert(format!("other_status_{i}"), Value::Null);
        }
    }
}

#[tokio::test]
async fn draft_check_reports_on_off_and_unverified_without_saving() -> TestResult {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let (db, app) = common::serve_with_database().await;
    for (fun, expected) in [
        (Some(json!("41C18FFF")), "on"),
        (Some(json!(0x2000_0000)), "off"),
        (Some(json!("not hexadecimal")), "unverified"),
        (None, "unverified"),
    ] {
        mode(&printer, fun).await;
        let checked = post(&app, "/bambu-check", draft(&address)).await?;
        assert_eq!(checked.status(), 200);
        assert_eq!(
            checked.json::<Value>().await?,
            json!({"developer_mode": expected})
        );
    }
    assert_eq!(saved(&db).await, 0);
    assert!(printer.sent().await.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_feature_only_message_cannot_verify_a_connection() -> TestResult {
    let printer = Printer::printing(true);
    mode(&printer, None).await;
    let full_report = json!({"print": &*printer.print.lock().await});
    let address = mqtt::broker(SERIAL, CODE, move |_| {
        vec![
            json!({"fun": "41C18FFF", "print": {"gcode_state": false}}),
            full_report.clone(),
        ]
    });
    let (_db, app) = common::serve_with_database().await;
    let checked = post(&app, "/bambu-check", draft(&address)).await?;
    assert_eq!(checked.status(), 200);
    assert_eq!(
        checked.json::<Value>().await?,
        json!({"developer_mode": "unverified"})
    );
    Ok(())
}

#[tokio::test]
async fn final_save_rechecks_after_a_successful_check_and_requires_consent() -> TestResult {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let (db, app) = common::serve_with_database().await;
    let checked = post(&app, "/bambu-check", draft(&address)).await?;
    assert_eq!(checked.status(), 200);
    for (fun, choice, expected) in [
        (Some(json!("61C18FFF")), "verified", "developer_mode"),
        (Some(json!("61C18FFF")), "manual", "developer_mode"),
        (None, "verified", "developer_mode_unverified"),
    ] {
        mode(&printer, fun).await;
        let mut body = draft(&address);
        body["bambu_controls"] = json!(choice);
        let refused = post(&app, "", body).await?;
        assert_eq!(refused.status(), 422);
        assert_eq!(refused.json::<Value>().await?, json!({"error": expected}));
    }
    assert_eq!(saved(&db).await, 0);
    Ok(())
}

#[tokio::test]
async fn monitoring_keeps_telemetry_but_cannot_publish_controls() -> TestResult {
    let printer = Printer::printing(false);
    let address = broker(&printer);
    let (_db, app, id) = start_saved(&address, Some("monitoring_only")).await?;
    let listed = listed_when(&app, |printer| printer["job_name"] == "Benchy").await;
    assert_eq!(listed["developer_mode"], "off");
    assert_eq!(listed["bambu_controls"], "monitoring_only");
    assert_eq!(listed["bed_temp"], 55.0);
    assert_eq!(control(&app, &id, "light_on").await?.status(), 409);
    assert!(received(&printer, 1).await.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_single_connection_serves_both_dispatch_and_bambu_consent() -> TestResult {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let (mut db, app, id) = start_saved(&address, Some("verified")).await?;
    app.state.printer.sessions().stop(id.parse()?);
    db.pool = separate_pool(&db.pool, 1).await?;
    let app = common::serve(&db).await;
    printer.set_print([("bed_temper", json!(56.0))]).await;
    prism3d::resume(
        &db.pool,
        &reqwest::Client::new(),
        app.state.printer.sessions(),
    )
    .await?;
    listed_when(&app, |printer| printer["bed_temp"] == 56.0).await;
    assert_eq!(control(&app, &id, "light_on").await?.status(), 204);
    assert_eq!(received(&printer, 1).await.len(), 1);
    Ok(())
}

#[tokio::test]
async fn commands_fail_closed_when_the_binding_cannot_be_read() -> TestResult {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let (db, app, id) = start_saved(&address, Some("verified")).await?;

    // Keep the HTTP sign-in check working while the printer session loses database access.
    let session_pool = separate_pool(&db.pool, 2).await?;
    app.state.printer.sessions().stop(id.parse()?);
    printer.set_print([("bed_temper", json!(56.0))]).await;
    prism3d::resume(
        &session_pool,
        &reqwest::Client::new(),
        app.state.printer.sessions(),
    )
    .await?;
    let listed = listed_when(&app, |printer| printer["bed_temp"] == 56.0).await;
    assert_eq!(listed["bambu_controls"], "verified");

    crate::machines_sql!(&session_pool, |pool| pool.close().await);
    let refused = control(&app, &id, "light_on").await?;
    assert_eq!(refused.status(), 503);
    assert_eq!(
        refused.json::<Value>().await?,
        json!({"error": "unreachable"})
    );
    let recovery = format!("/{id}/recovery");
    let read = reqwest::get(format!("{}/api/printers{recovery}", app.url)).await?;
    let attempt = post(
        &app,
        &recovery,
        json!({"offer": uuid::Uuid::new_v4(), "action": "refill_resume"}),
    )
    .await?;
    for response in [read, attempt] {
        assert_eq!(response.status(), 503);
        assert_eq!(
            response.json::<Value>().await?,
            json!({"error": "permissions_unavailable"})
        );
    }
    assert!(received(&printer, 1).await.is_empty());
    Ok(())
}

#[tokio::test]
async fn manual_only_publishes_an_explicit_control_and_off_clears_consent() -> TestResult {
    let printer = Printer::printing(true);
    mode(&printer, None).await;
    let fake = printer.clone();
    let (address, mut report) =
        mqtt::reporting_broker(SERIAL, CODE, move |request| fake.answer(request))?;
    let (_db, app, id) = start_saved(&address, Some("manual")).await?;
    let listed = listed_when(&app, |printer| printer["job_name"] == "Benchy").await;
    assert_eq!(listed["developer_mode"], "unverified");
    assert_eq!(listed["bambu_controls"], "manual");
    let path = format!("/{id}/controls");
    let refused = post(
        &app,
        &path,
        json!({"control": "light_on", "automatic": true}),
    )
    .await?;
    assert_eq!(refused.status(), 409);
    let legacy_camera = post(&app, &path, json!({"control": "light_on"})).await?;
    assert_eq!(legacy_camera.status(), 409);
    assert!(printer.sent().await.is_empty());
    assert_eq!(control(&app, &id, "light_on").await?.status(), 204);
    assert_eq!(received(&printer, 1).await, ["light on"]);

    report(json!({"print": {"fun": "61C18FFF"}}))?;
    let off = listed_when(&app, |printer| printer["developer_mode"] == "off").await;
    assert_eq!(off["bambu_controls"], "monitoring_only");
    assert_eq!(control(&app, &id, "light_off").await?.status(), 409);
    report(json!({"print": {"fun": null}}))?;
    let unverified = listed_when(&app, |printer| printer["developer_mode"] == "unverified").await;
    assert_eq!(unverified["bambu_controls"], "monitoring_only");
    assert_eq!(control(&app, &id, "light_off").await?.status(), 409);
    assert_eq!(received(&printer, 2).await, ["light on"]);
    Ok(())
}

#[tokio::test]
async fn editing_connection_never_uses_old_consent_and_checks_draft_credentials() -> TestResult {
    let printer = Printer::printing(true);
    mode(&printer, None).await;
    let address = broker(&printer);
    let other = Printer::printing(false);
    let other_address = broker(&other);
    let (_db, app, id) = start_saved(&address, Some("manual")).await?;
    let check_path = format!("/{id}/bambu-check");
    let edit_path = format!("/{id}");
    let missing_code = post(&app, &check_path, json!({"address": other_address})).await?;
    assert_eq!(missing_code.status(), 422);
    assert_eq!(
        missing_code.json::<Value>().await?,
        json!({"error": "new_bambu_access_code"})
    );
    let body = json!({"name": "Other", "model": "bambu-x1c", "address": other_address});
    let missing_code = post(&app, &edit_path, body.clone()).await?;
    assert_eq!(missing_code.status(), 422);
    assert_eq!(
        missing_code.json::<Value>().await?,
        json!({"error": "new_bambu_access_code"})
    );
    assert_eq!(other.status_requests.load(Ordering::Relaxed), 0);

    let checked = post(
        &app,
        &check_path,
        json!({"address": other_address, "token": CODE}),
    )
    .await?;
    assert_eq!(checked.status(), 200);
    assert_eq!(
        checked.json::<Value>().await?,
        json!({"developer_mode": "off"})
    );
    let mut body = body;
    body["token"] = json!(CODE);
    let refused = post(&app, &edit_path, body.clone()).await?;
    assert_eq!(refused.status(), 422);
    let listed = listed_when(&app, |printer| printer["job_name"] == "Benchy").await;
    assert_eq!(listed["address"], address);
    assert_eq!(listed["bambu_controls"], "manual");
    body["bambu_controls"] = json!("monitoring_only");
    assert_eq!(post(&app, &edit_path, body).await?.status(), 204);
    let other = listed_when(&app, |printer| printer["address"] == other_address).await;
    assert_eq!(other["bambu_controls"], "monitoring_only");
    Ok(())
}

#[tokio::test]
async fn an_existing_printer_fails_closed_then_a_report_restores_verified_controls() -> TestResult {
    let printer = Printer::printing(true);
    mode(&printer, None).await;
    let address = broker(&printer);
    let db = database().await;
    let id = uuid::Uuid::new_v4();
    crate::machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into printers (id, name, address, model, protocol, serial, access_token)
             values ($1, 'Existing', $2, 'bambu-x1c', 'bambu', $3, $4)",
        )
        .bind(id)
        .bind(&address)
        .bind(SERIAL)
        .bind(CODE),
        execute
    )?;
    let app = common::serve(&db).await;
    let listed = listed_when(&app, |printer| printer["id"].is_string()).await;
    assert_eq!(listed["developer_mode"], "unverified");
    assert_eq!(listed["bambu_controls"], "monitoring_only");
    mode(&printer, Some(json!("41C18FFF"))).await;
    app.state.printer.resume().await?;
    let listed = listed_when(&app, |printer| printer["developer_mode"] == "on").await;
    assert_eq!(listed["bambu_controls"], "verified");
    assert!(printer.sent().await.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_verified_on_push_restores_ordinary_controls_without_sending_a_command() -> TestResult {
    let printer = Printer::printing(true);
    mode(&printer, None).await;
    let fake = printer.clone();
    let (address, mut report) =
        mqtt::reporting_broker(SERIAL, CODE, move |request| fake.answer(request))?;
    let (_db, app, id) = start_saved(&address, Some("manual")).await?;
    listed_when(&app, |printer| printer["job_name"] == "Benchy").await;
    report(json!({"print": {"fun": "41C18FFF"}}))?;
    let verified = listed_when(&app, |printer| printer["developer_mode"] == "on").await;
    assert_eq!(verified["bambu_controls"], "verified");
    assert!(printer.sent().await.is_empty());

    // The next mode report is inconclusive again; the old manual decision must stay cancelled.
    report(json!({"print": {"fun": null}}))?;
    let listed = listed_when(&app, |printer| printer["developer_mode"] == "unverified").await;
    assert_eq!(listed["bambu_controls"], "monitoring_only");
    assert_eq!(control(&app, &id, "light_on").await?.status(), 409);
    Ok(())
}

#[tokio::test]
async fn a_late_edit_cannot_apply_its_consent_after_the_binding_changes() -> TestResult {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let stale = Printer::printing(true);
    mode(&stale, None).await;
    let (started, reading) = tokio::sync::oneshot::channel();
    let (finish, held) = std::sync::mpsc::channel();
    let started = Mutex::new(Some(started));
    let old_address = mqtt::broker(SERIAL, CODE, move |request| {
        if let Some(started) = started.lock().unwrap().take() {
            started.send(()).unwrap();
            held.recv_timeout(std::time::Duration::from_secs(10))
                .unwrap();
        }
        stale.answer(request)
    });
    let (_db, app, id) = start_saved(&address, Some("verified")).await?;
    let app = Arc::new(app);
    let path = format!("/{id}");
    let revision =
        listed_when(&app, |printer| printer["job_name"] == "Benchy").await["connection_revision"]
            .clone();
    let stale = {
        let (app, path) = (app.clone(), path.clone());
        tokio::spawn(async move {
            let mut body = draft(&old_address);
            body["bambu_controls"] = json!("manual");
            body["connection_revision"] = revision;
            post(&app, &path, body).await
        })
    };
    tokio::time::timeout(std::time::Duration::from_secs(10), reading).await??;
    let next = Printer::printing(false);
    let next_address = broker(&next);
    let mut body = draft(&next_address);
    body["bambu_controls"] = json!("monitoring_only");
    assert_eq!(post(&app, &path, body).await?.status(), 204);
    finish.send(())?;
    assert_eq!(stale.await??.status(), 409);
    let listed = listed_when(&app, |printer| printer["address"] == next_address).await;
    assert_eq!(listed["developer_mode"], "off");
    assert_eq!(listed["bambu_controls"], "monitoring_only");
    Ok(())
}

#[tokio::test]
async fn a_poll_from_an_old_revision_cannot_replace_the_current_mode_even_at_the_same_address()
-> TestResult {
    let printer = Printer::printing(true);
    let address = broker(&printer);
    let (db, app, id) = start_saved(&address, Some("verified")).await?;
    listed_when(&app, |printer| printer["job_name"] == "Benchy").await;
    // Simulate a newer setup for the same credentials before the old task can be retired.
    let revision = uuid::Uuid::new_v4();
    crate::machines_sql!(
        &db.pool,
        sqlx::query("update printers set connection_revision = $1, developer_mode = 'off'")
            .bind(revision),
        execute
    )?;
    let uuid = id.parse()?;
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while app.state.printer.sessions().is_watching(uuid) {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await?;
    let listed = listed_when(&app, |printer| printer["id"] == id).await;
    assert_eq!(listed["developer_mode"], "off");
    assert_eq!(control(&app, &id, "light_on").await?.status(), 404);
    assert!(printer.sent().await.is_empty());
    Ok(())
}

#[tokio::test]
async fn reused_credentials_need_the_revision_the_person_confirmed() -> TestResult {
    let printer = Printer::printing(true);
    mode(&printer, None).await;
    let address = broker(&printer);
    let (_db, app, id) = start_saved(&address, Some("monitoring_only")).await?;
    let listed = listed_when(&app, |printer| printer["job_name"] == "Benchy").await;
    let old = listed["connection_revision"]
        .as_str()
        .expect("a Bambu binding has a revision");
    let path = format!("/{id}");
    let mut body = json!({"name": "P1S", "model": "bambu-p1s", "address": address, "bambu_controls": "manual"});
    assert_eq!(post(&app, &path, body.clone()).await?.status(), 409);
    // A door-sensor model edit still accepts a fresh, successfully probed confirmation.
    body["connection_revision"] = json!(old);
    assert_eq!(post(&app, &path, body.clone()).await?.status(), 204);
    let saved = listed_when(&app, |printer| printer["bambu_controls"] == "manual").await;
    assert_ne!(saved["connection_revision"], old);
    // A second open editor still carries the revision from before the other edit.
    let stale = post(&app, &path, body.clone()).await?;
    assert_eq!(stale.status(), 409);
    assert_eq!(
        stale.json::<Value>().await?,
        json!({"error": "printer_changed"})
    );
    let checked = post(&app, &format!("/{id}/bambu-check"), body).await?;
    assert_eq!(checked.status(), 409);
    Ok(())
}

#[tokio::test]
async fn manual_consent_can_be_withdrawn_without_a_printer_response() -> TestResult {
    let printer = Printer::printing(true);
    mode(&printer, None).await;
    let answers = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let responding = answers.clone();
    let fake = printer.clone();
    let address = mqtt::broker(SERIAL, CODE, move |request| {
        if responding.load(Ordering::Relaxed) {
            fake.answer(request)
        } else {
            Vec::new()
        }
    });
    let (_db, app, id) = start_saved(&address, Some("manual")).await?;
    let listed = listed_when(&app, |printer| printer["job_name"] == "Benchy").await;
    answers.store(false, Ordering::Relaxed);
    let edited = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        post(
            &app,
            &format!("/{id}"),
            json!({"name": "X1C", "model": "bambu-x1c", "address": address,
                "connection_revision": listed["connection_revision"], "bambu_controls": "monitoring_only"}),
        ),
    )
    .await
    .expect("withdrawing consent should not wait for the printer")?;
    assert_eq!(edited.status(), 204);
    let monitored = listed_when(&app, |printer| {
        printer["bambu_controls"] == "monitoring_only"
    })
    .await;
    assert_ne!(
        monitored["connection_revision"],
        listed["connection_revision"]
    );
    assert!(printer.sent().await.is_empty());
    Ok(())
}

#[tokio::test]
async fn draft_checks_refuse_a_url_instead_of_a_bambu_host() -> TestResult {
    let address = broker(&Printer::printing(true));
    let (db, app, id) = start_saved(&address, Some("verified")).await?;
    let before = listed_when(&app, |printer| printer["id"] == id).await;
    let invalid = draft(&format!("http://{address}"));

    for path in ["/bambu-check".to_string(), format!("/{id}/bambu-check")] {
        let refused = post(&app, &path, invalid.clone()).await?;
        assert_eq!(refused.status(), 422, "{path}");
        assert_eq!(
            refused.json::<Value>().await?,
            json!({"error": "address"}),
            "{path}"
        );
    }

    assert_eq!(saved(&db).await, 1);
    let after = listed_when(&app, |printer| printer["id"] == id).await;
    assert_eq!(after["address"], address);
    assert_eq!(after["connection_revision"], before["connection_revision"]);
    Ok(())
}

#[tokio::test]
async fn an_edit_whose_printer_is_deleted_during_its_probe_returns_not_found() -> TestResult {
    let address = broker(&Printer::printing(true));
    let printer = Printer::printing(true);
    let (probe_started, probing) = tokio::sync::oneshot::channel();
    let (resume, deleted) = std::sync::mpsc::channel();
    let probe_started = Mutex::new(Some(probe_started));
    let replacement = mqtt::broker(SERIAL, CODE, move |request| {
        if let Some(probe_started) = probe_started.lock().unwrap().take() {
            probe_started.send(()).unwrap();
            deleted
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap();
        }
        printer.answer(request)
    });
    let (db, app, id) = start_saved(&address, Some("verified")).await?;
    let app = Arc::new(app);
    let edit = {
        let (app, path) = (app.clone(), format!("/{id}"));
        tokio::spawn(async move { post(&app, &path, draft(&replacement)).await })
    };
    // Wait for the edit to load the original row and reach its final-save probe.
    tokio::time::timeout(std::time::Duration::from_secs(10), probing).await??;
    let removed = reqwest::Client::new()
        .delete(format!("{}/api/printers/{id}", app.url))
        .send()
        .await?;
    assert_eq!(removed.status(), 204);
    resume.send(())?;

    let refused = edit.await??;
    assert_eq!(refused.status(), 404);
    assert!(refused.bytes().await?.is_empty());
    assert_eq!(saved(&db).await, 0);
    assert!(!app.state.printer.sessions().is_watching(id.parse()?));
    Ok(())
}
