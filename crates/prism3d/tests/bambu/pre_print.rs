use super::*;
use crate::plate_camera::Camera;
use std::time::Duration;
use uuid::Uuid;

async fn preparing(scene: usize) -> (common::Database, App, Printer, Arc<Camera>, Uuid) {
    let printer = Printer::printing(true);
    printer
        .set_print([("gcode_state", json!("IDLE")), ("hms", json!([]))])
        .await;
    let (db, old, id) = start_saved(&broker(&printer), None).await.unwrap();
    let id = Uuid::parse_str(&id).unwrap();
    listed_when(&old, |p| p["job_state"] == "standby").await;
    old.state.printer.sessions().stop(id);
    let (camera, cameras, url) = Camera::serve().await;
    Camera::configure(&db.pool, id, &url).await;
    camera.scene.store(scene, Ordering::SeqCst);
    let app = common::serve_with(
        &db,
        common::Options {
            cameras,
            ..Default::default()
        },
    )
    .await;
    printer
        .set_print([
            ("gcode_state", json!("PREPARE")),
            ("stg_cur", json!(2)),
            ("layer_num", json!(0)),
            ("mc_percent", json!(0)),
            ("subtask_id", json!("first")),
        ])
        .await;
    app.state.printer.resume().await.unwrap();
    (db, app, printer, camera, id)
}

async fn admin_view(app: &App, expected: &str) -> Value {
    let client = common::client();
    tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            let printers: Vec<Value> = client
                .get(format!("{}/api/printers", app.url))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            if printers[0]["preparation_result"] == expected {
                return printers[0].clone();
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("preparation result did not reach the Admin")
}

#[tokio::test]
async fn an_observed_preparation_issues_one_advisory_without_controlling_the_printer() {
    let (db, app, printer, camera, id) = preparing(1).await;
    let view = admin_view(&app, "change").await;
    assert_eq!(view["details"]["preparing"], "Heating the bed");
    assert_eq!(view["plate_cleared"], false);
    let member = common::session_cookie(&db.host_pool, common::test_provider().id).await;
    for cookie in ["other=guest", member.as_str()] {
        let list: Vec<Value> = common::client()
            .get(format!("{}/api/printers", app.url))
            .header("cookie", cookie)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(list[0].get("preparation_result").is_none());
    }
    let settings: Value = common::client()
        .get(format!("{}/api/printers/{id}/plate-check", app.url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(settings["trigger"], "preparation");
    assert_eq!(settings["pre_print_enabled"], true);
    assert_eq!(camera.count.load(Ordering::SeqCst), 1);
    assert!(printer.sent().await.is_empty());
    app.state.printer.sessions().stop(id);
    app.state.printer.resume().await.unwrap();
    assert!(
        crate::machines_sql!(
            &db.pool,
            sqlx::query_scalar::<_, bool>(
                "select preparation_result is null from printers where id=$1"
            )
            .bind(id),
            fetch_one
        )
        .unwrap()
    );
    assert_eq!(camera.count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn an_open_stream_does_not_send_a_new_verdict_after_admin_access_is_lost() {
    let (db, app, _, camera, _) = preparing(3).await;
    tokio::time::timeout(Duration::from_secs(6), camera.waiting.notified())
        .await
        .unwrap();
    let mut stream = reqwest::get(format!("{}/api/printers/events", app.url))
        .await
        .unwrap();
    assert_eq!(stream.status(), 200);
    assert!(stream.chunk().await.unwrap().is_some());
    sqlx::query("update profiles set workshop_role='member' where workshop_role='admin'")
        .execute(&db.host_pool)
        .await
        .unwrap();
    camera.release.notify_one();
    let mut sent = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(chunk) = stream.chunk().await.unwrap() {
            sent.extend_from_slice(&chunk);
        }
    })
    .await
    .unwrap();
    for printer in event_payloads(std::str::from_utf8(&sent).unwrap()) {
        assert_eq!(printer.get("preparation_result"), None, "{printer}");
    }
}

/// The JSON payload of every event in what a stream sent.
fn event_payloads(sent: &str) -> Vec<Value> {
    sent.lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(|data| serde_json::from_str(data).expect("event payload JSON"))
        .collect()
}

#[tokio::test]
async fn disabling_during_capture_discards_the_late_preparation_result() {
    let (db, app, printer, camera, id) = preparing(3).await;
    tokio::time::timeout(Duration::from_secs(6), camera.waiting.notified())
        .await
        .unwrap();
    admin_view(&app, "checking").await;
    let revision: Uuid = crate::machines_sql!(
        &db.pool,
        sqlx::query_scalar("select plate_check_revision from printers where id=$1").bind(id),
        fetch_one
    )
    .unwrap();
    let response = post(
        &app,
        &format!("/{id}/plate-check"),
        json!({"action":"automatic","revision":revision,"enabled":false}),
    )
    .await
    .unwrap();
    assert_eq!(response.status(), 200);
    camera.release.notify_one();
    let cleared: bool = crate::machines_sql!(
        &db.pool,
        sqlx::query_scalar(
            "select preparation_job is null and preparation_result is null
             and not pre_print_enabled and not plate_cleared from printers where id=$1",
        )
        .bind(id),
        fetch_one
    )
    .unwrap();
    assert!(cleared);
    assert!(printer.sent().await.is_empty());
}
