use super::*;
use std::time::Duration;

#[tokio::test]
async fn a_final_manual_edit_cannot_overwrite_a_newer_off_observation() -> TestResult {
    let printer = Printer::printing(true);
    printer.set_print([("fun", Value::Null)]).await;
    let fake = printer.clone();
    let (probe_started, probing) = tokio::sync::oneshot::channel();
    let (finish, held) = std::sync::mpsc::channel();
    let probe_started = Mutex::new(Some(probe_started));
    let (address, mut report) = mqtt::reporting_broker(SERIAL, CODE, move |request| {
        let original = fake.status_requests.load(Ordering::Relaxed);
        let response = fake.answer(request);
        if original == 2
            && let Some(started) = probe_started.lock().unwrap().take()
        {
            started.send(()).unwrap();
            held.recv_timeout(Duration::from_secs(10)).unwrap();
        }
        response
    })?;
    let (_db, app, id) = start_saved(&address, Some("manual")).await?;
    let app = Arc::new(app);
    let before = listed_when(&app, |printer| printer["job_name"] == "Benchy").await;
    let mut edit = draft(&address);
    edit["name"] = json!("Stale confirmation");
    edit["bambu_controls"] = json!("manual");
    edit["connection_revision"] = before["connection_revision"].clone();
    let pending = {
        let (app, path) = (app.clone(), format!("/{id}"));
        tokio::spawn(async move { post(&app, &path, edit).await })
    };
    tokio::time::timeout(Duration::from_secs(10), probing).await??;

    // The current session receives an Off delta while the separate final probe is still waiting
    // for its first full report. The delta does not qualify as a probe result on its own.
    report(json!({"print": {"fun": "61C18FFF"}}))?;
    listed_when(&app, |printer| printer["developer_mode"] == "off").await;
    finish.send(())?;
    let refused = pending.await??;
    assert_eq!(refused.status(), 409);
    assert_eq!(
        refused.json::<Value>().await?,
        json!({"error": "printer_changed"})
    );
    let current = listed_when(&app, |_| true).await;
    // The broker also broadcasts the probe's final full report to the existing session. That
    // report may make it Unverified again, but the intervening Off has cancelled consent.
    assert_eq!(current["bambu_controls"], "monitoring_only");
    assert_eq!(
        current["connection_revision"],
        before["connection_revision"]
    );
    assert_eq!(current["name"], before["name"]);
    Ok(())
}

#[tokio::test]
async fn a_command_refresh_revokes_manual_before_a_model_only_restart() -> TestResult {
    let printer = Printer::printing(true);
    printer.set_print([("fun", Value::Null)]).await;
    let address = broker(&printer);
    let (db, app, id) = start_manual_with_slow_polls(&address).await?;
    // Reject only telemetry writes. An ignored SQLite UPDATE reports zero rows and
    // would end the session as if its printer were removed.
    crate::machines_sql!(
        &db.pool,
        |pg| sqlx::raw_sql(
            "create function hold_poll_status() returns trigger language plpgsql as
             $$ begin raise exception 'test blocked poll status'; end; $$;
             create trigger hold_poll_status before update of status on printers
             for each row execute function hold_poll_status()",
        )
        .execute(pg)
        .await
        .map(|_| ()),
        |sqlite| sqlx::query(
            "create trigger hold_poll_status before update of status on printers
             begin select raise(abort, 'test blocked poll status'); end",
        )
        .execute(sqlite)
        .await
        .map(|_| ())
    )?;

    // Only the command's read can learn Off; its follow-up telemetry poll cannot save it.
    printer.set_print([("fun", json!("61C18FFF"))]).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(301)).await;
    tokio::time::resume();
    assert_monitoring_only(&app, &id).await?;
    let off = listed_when(&app, |_| true).await;
    assert_eq!(off["developer_mode"], "off");
    assert_eq!(off["bambu_controls"], "monitoring_only");

    crate::machines_sql!(
        &db.pool,
        |pg| sqlx::query("drop trigger hold_poll_status on printers")
            .execute(pg)
            .await
            .map(|_| ()),
        |sqlite| sqlx::query("drop trigger hold_poll_status")
            .execute(sqlite)
            .await
            .map(|_| ())
    )?;
    printer
        .set_print([("fun", Value::Null), ("bed_temper", json!(70.0))])
        .await;
    let edit = json!({"name": "P1S", "model": "bambu-p1s", "address": address});
    assert_eq!(post(&app, &format!("/{id}"), edit).await?.status(), 204);
    let successor = listed_when(&app, |printer| printer["bed_temp"] == 70.0).await;
    assert_eq!(successor["developer_mode"], "unverified");
    assert_eq!(successor["bambu_controls"], "monitoring_only");
    assert_monitoring_only(&app, &id).await?;
    assert!(printer.sent().await.is_empty());
    Ok(())
}

#[tokio::test]
async fn an_off_push_revokes_manual_across_a_service_restart_without_another_poll() -> TestResult {
    let printer = Printer::printing(true);
    printer.set_print([("fun", Value::Null)]).await;
    let fake = printer.clone();
    let (address, mut report) =
        mqtt::reporting_broker(SERIAL, CODE, move |request| fake.answer(request))?;
    let (db, app, id) = start_manual_with_slow_polls(&address).await?;
    report(json!({"print": {"fun": "61C18FFF"}}))?;
    let off = listed_when(&app, |printer| printer["developer_mode"] == "off").await;
    assert_eq!(off["bambu_controls"], "monitoring_only");

    app.state.printer.sessions().stop(id.parse()?);
    printer.set_print([("bed_temper", json!(70.0))]).await;
    let restarted = common::serve(&db).await;
    restarted.state.printer.resume().await?;
    let successor = listed_when(&restarted, |printer| printer["bed_temp"] == 70.0).await;
    assert_eq!(successor["developer_mode"], "unverified");
    assert_eq!(successor["bambu_controls"], "monitoring_only");
    assert_monitoring_only(&restarted, &id).await?;
    assert!(printer.sent().await.is_empty());
    Ok(())
}

#[tokio::test]
async fn a_model_only_restart_requires_fresh_manual_confirmation() -> TestResult {
    let printer = Printer::printing(true);
    printer.set_print([("fun", Value::Null)]).await;
    let address = broker(&printer);
    let (_db, app, id) = start_manual_with_slow_polls(&address).await?;
    let before = listed_when(&app, |_| true).await;
    printer.set_print([("bed_temper", json!(70.0))]).await;
    let edit = json!({"name": "P1S", "model": "bambu-p1s", "address": address});
    assert_eq!(post(&app, &format!("/{id}"), edit).await?.status(), 204);
    let successor = listed_when(&app, |printer| printer["bed_temp"] == 70.0).await;
    assert_ne!(
        successor["connection_revision"],
        before["connection_revision"]
    );
    assert_eq!(successor["developer_mode"], "unverified");
    assert_eq!(successor["bambu_controls"], "monitoring_only");
    assert_monitoring_only(&app, &id).await?;
    assert!(printer.sent().await.is_empty());
    Ok(())
}

#[tokio::test]
async fn editing_only_metadata_keeps_manual_consent() -> TestResult {
    let printer = Printer::printing(true);
    printer.set_print([("fun", Value::Null)]).await;
    let address = broker(&printer);
    let (_db, app, id) = start_manual_with_slow_polls(&address).await?;
    let before = listed_when(&app, |_| true).await;
    let edit = json!({
        "name": "Renamed", "model": "bambu-x1c", "address": address,
        "location": "Rack", "camera": "http://camera.invalid:1/camera"
    });
    assert_eq!(post(&app, &format!("/{id}"), edit).await?.status(), 204);
    let after = listed_when(&app, |printer| printer["name"] == "Renamed").await;
    assert_eq!(after["connection_revision"], before["connection_revision"]);
    assert_eq!(after["bambu_controls"], "manual");
    assert_eq!(manual_light(&app, &id).await?.status(), 204);
    assert_eq!(received(&printer, 1).await, ["light on"]);
    Ok(())
}

#[tokio::test]
async fn repeated_off_evidence_does_not_invalidate_an_edit_without_a_mode_change() -> TestResult {
    let printer = Printer::printing(false);
    let fake = printer.clone();
    let (address, mut report) =
        mqtt::reporting_broker(SERIAL, CODE, move |request| fake.answer(request))?;
    let (db, app, id) = start_saved(&address, Some("monitoring_only")).await?;
    listed_when(&app, |printer| printer["job_name"] == "Benchy").await;
    let id = id.parse::<uuid::Uuid>()?;
    let version = async || {
        crate::machines_sql!(
            &db.pool,
            sqlx::query_scalar::<_, i64>(
                "select bambu_observation_version from printers where id = $1"
            )
            .bind(id),
            fetch_one
        )
    };
    let before = version().await?;
    report(json!({"print": {"fun": "61C18FFF", "bed_temper": 70.0}}))?;
    listed_when(&app, |printer| printer["bed_temp"] == 70.0).await;
    assert_eq!(version().await?, before);
    Ok(())
}

async fn manual_light(app: &App, id: &str) -> reqwest::Result<reqwest::Response> {
    post_control(app, id, json!({"control": "light_on", "automatic": false})).await
}

async fn assert_monitoring_only(app: &App, id: &str) -> TestResult {
    let refused = manual_light(app, id).await?;
    assert_eq!(refused.status(), 409);
    assert_eq!(
        refused.json::<Value>().await?,
        json!({"error": "bambu_controls"})
    );
    Ok(())
}

async fn start_manual_with_slow_polls(
    address: &str,
) -> Result<(common::Database, App, String), Box<dyn std::error::Error>> {
    let db = database().await;
    let app = common::serve_with(
        &db,
        common::Options {
            sessions: prism3d::Sessions::new(Duration::from_secs(3600)),
            ..common::Options::default()
        },
    )
    .await;
    let mut body = draft(address);
    body["bambu_controls"] = json!("manual");
    let response = post(&app, "", body).await?;
    assert_eq!(response.status(), 201);
    let created = response.json::<Value>().await?;
    let listed = listed_when(&app, |printer| printer["job_name"] == "Benchy").await;
    assert_eq!(listed["bambu_controls"], "manual");
    Ok((db, app, created["id"].as_str().unwrap().to_owned()))
}
