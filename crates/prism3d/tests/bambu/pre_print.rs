use super::*;
use crate::plate_camera::Camera;
use common::sse::Stream;
use std::time::Duration;
use uuid::Uuid;

async fn ready_to_prepare(scene: usize) -> (common::Database, App, Printer, Arc<Camera>, Uuid) {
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
    let (db, app, printer, camera, id) = ready_to_prepare(1).await;
    app.state.printer.resume().await.unwrap();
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
async fn an_open_stream_does_not_send_checking_after_admin_access_is_lost() {
    let (db, app, _, camera, _) = ready_to_prepare(3).await;
    let mut control = Stream::open(&app).await;
    let revoked = demoted_stream(&db, &app).await;
    app.state.printer.resume().await.unwrap();
    tokio::time::timeout(Duration::from_secs(6), camera.waiting.notified())
        .await
        .unwrap();
    tokio::join!(
        assert_no_advisory(revoked),
        control.next_where("printer", |p| p["preparation_result"] == "checking"),
    );
    camera.release.notify_one();
    control
        .next_where("printer", |p| p["preparation_result"] == "match")
        .await;
}

#[tokio::test]
async fn an_open_stream_does_not_send_a_new_verdict_after_admin_access_is_lost() {
    let (db, app, _, camera, id) = ready_to_prepare(3).await;
    app.state.printer.resume().await.unwrap();
    tokio::time::timeout(Duration::from_secs(6), camera.waiting.notified())
        .await
        .unwrap();
    // The camera task runs independently. Stop periodic observations and start
    // a relay after the checking commit so it cannot have queued that event.
    app.state.printer.sessions().stop(id);
    let reader = common::serve(&db).await;
    assert_eq!(admin_view(&reader, "checking").await["id"], id.to_string());
    let mut control = Stream::open(&reader).await;
    let revoked = demoted_stream(&db, &reader).await;
    camera.release.notify_one();
    tokio::join!(
        assert_no_advisory(revoked),
        control.next_where("printer", |p| p["preparation_result"] == "match"),
    );
}

async fn demoted_stream(db: &common::Database, app: &App) -> Stream {
    let profile = common::add_profile(&db.host_pool, "Second Admin").await;
    sqlx::query("update profiles set workshop_role='admin' where id=$1")
        .bind(profile)
        .execute(&db.host_pool)
        .await
        .unwrap();
    let cookie = common::profile_cookie(&db.host_pool, common::test_provider().id, profile).await;
    let stream = Stream::open_with_cookie(app, Some(&cookie)).await;
    let changed = sqlx::query(
        "update profiles set workshop_role='member' where id=$1 and workshop_role='admin'",
    )
    .bind(profile)
    .execute(&db.host_pool)
    .await
    .unwrap();
    assert_eq!(changed.rows_affected(), 1);
    stream
}

async fn assert_no_advisory(stream: Stream) {
    let closed = stream.until_closed(|printer| {
        assert_eq!(printer.get("preparation_result"), None);
    });
    tokio::time::timeout(Duration::from_secs(5), closed)
        .await
        .expect("the stream closes before the periodic grant check");
}

#[tokio::test]
async fn disabling_during_capture_discards_the_late_preparation_result() {
    let (db, app, printer, camera, id) = ready_to_prepare(3).await;
    app.state.printer.resume().await.unwrap();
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
