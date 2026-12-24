//! An OBS link grants only selected readings and, separately, one camera.

use super::*;
use crate::machines_sql;
use futures::SinkExt;
use std::time::Instant;
use tokio_tungstenite::tungstenite::{Error, error::ProtocolError};

const WAIT: Duration = Duration::from_secs(10);
const TOKENS: &str = "/api/printers/overlay-tokens";

#[derive(serde::Deserialize)]
struct Grant {
    id: Uuid,
    token: String,
}

async fn grant(app: &App, id: Uuid, fields: &[&str], video: bool) -> Grant {
    let response = common::client()
        .post(format!("{}{TOKENS}", app.url))
        .json(&json!({
            "printer_id": id, "label": "Studio", "fields": fields, "revision":listed(app).await["overlay_revision"],
            "video": video, "lifetime_hours": 24
        }))
        .timeout(WAIT)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 201);
    response.json().await.unwrap()
}

async fn revoke(app: &App, grant: &Grant) {
    let response = common::client()
        .delete(format!("{}{TOKENS}/{}", app.url, grant.id))
        .timeout(WAIT)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 204);
}

async fn expire(db: &common::Database, grant: &Grant) {
    machines_sql!(
        &db.pool,
        |timestamp| sqlx::query("update overlay_tokens set expires_at = $2 where id = $1")
            .bind(grant.id)
            .bind(timestamp(chrono::DateTime::UNIX_EPOCH)),
        execute
    )
    .unwrap();
}

// The equipment fixture supplies an Admin cookie even for WebSocket upgrades.
// Serve the same workshop and camera fixtures without that cookie for OBS.
async fn signed_out(db: &common::Database, admin: &App) -> App {
    sqlx::query("update sign_in_policy set required = true")
        .execute(&db.host_pool)
        .await
        .unwrap();
    let options = common::Options {
        cameras: admin.state.printer.cameras().clone(),
        providers: vec![common::test_provider()],
        ..common::Options::default()
    };
    anonymous::serve_with(db, options).await
}

fn overlay(app: &App) -> reqwest::RequestBuilder {
    common::client()
        .get(format!("{}/api/overlay", app.url))
        .timeout(WAIT)
}

async fn public_view(app: &App, grant: &Grant) -> Value {
    read_view(overlay(app).bearer_auth(&grant.token)).await
}

// Compare the whole public response except for the server-generated time.
async fn read_view(request: reqwest::RequestBuilder) -> Value {
    let response = request.send().await.unwrap();
    assert_eq!(response.status(), 200);
    let mut view: Value = response.json().await.unwrap();
    let expires = view.as_object_mut().unwrap().remove("expires_at").unwrap();
    assert!(expires.is_number());
    view
}

async fn unauthorized(request: reqwest::RequestBuilder) {
    assert_eq!(request.send().await.unwrap().status(), 401);
}

#[tokio::test]
async fn a_link_works_without_sign_in_but_even_an_admin_needs_a_current_bearer() {
    let db = common::database().await;
    let (admin, id) = workshop(&db, "").await;
    let obs = signed_out(&db, &admin).await;
    let link = grant(&admin, id, &["name"], false).await;
    let expected = json!({"data":{"name":"U1"}});
    assert_eq!(public_view(&obs, &link).await, expected);
    unauthorized(
        common::client()
            .get(format!("{}/api/printers", obs.url))
            .bearer_auth(&link.token)
            .timeout(WAIT),
    )
    .await;
    for viewer in [&obs, &admin] {
        unauthorized(overlay(viewer)).await;
        unauthorized(overlay(viewer).bearer_auth("")).await;
        unauthorized(overlay(viewer).bearer_auth("not-a-link")).await;
        unauthorized(overlay(viewer).query(&[("token", &link.token)])).await;
    }

    let expiring = grant(&admin, id, &["name"], false).await;
    assert_eq!(public_view(&obs, &expiring).await, expected);
    expire(&db, &expiring).await;
    for viewer in [&obs, &admin] {
        unauthorized(overlay(viewer).bearer_auth(&expiring.token)).await;
    }
    assert_eq!(public_view(&obs, &link).await, expected);
    revoke(&admin, &link).await;
    for viewer in [&obs, &admin] {
        unauthorized(overlay(viewer).bearer_auth(&link.token)).await;
    }
}

// Keep the last report intact when the printer goes offline, just as on the
// workshop card. The public overlay must not present it as a live job.
async fn printing(db: &common::Database) -> (App, Uuid) {
    let (app, id) = workshop(db, "rtsp://maker:s3cret@camera.invalid/live?key=hidden").await;
    machines_sql!(
        &db.pool,
        sqlx::query(
            r#"update printers set job_state='printing', job_name='customers/private\rotor.gcode',
               job_progress=0.25, print_duration=100, remaining_seconds=245,
               nozzle_temp=218.5, bed_temp=59.5, chamber_temp=32.0,
               details='{"layer":12,"total_layers":48,"wifi_dbm":-42,"bed_target":60}',
               location='Private room', access_token='printer-secret'
               where id=$1"#,
        )
        .bind(id),
        execute
    )
    .unwrap();
    (app, id)
}

#[tokio::test]
async fn only_the_granted_fields_of_the_selected_printer_are_public() {
    let db = common::database().await;
    let (admin, id) = printing(&db).await;
    let fields = [
        "name", "model", "status", "file", "progress", "layers", "left", "nozzle", "bed", "chamber",
    ];
    let full = grant(&admin, id, &fields, true).await;
    let minimal = grant(&admin, id, &["name", "progress"], false).await;
    let obs = signed_out(&db, &admin).await;
    assert_eq!(
        public_view(&obs, &full).await,
        json!({
            "data": {
                "name":"U1", "model":"Snapmaker U1", "status":"Printing", "file":"rotor.gcode",
                "progress":25, "layer":12, "total_layers":48, "left":245,
                "nozzle":218.5, "bed":59.5, "chamber":32.0
            },
            "camera":{"kind":"rtsp"}
        })
    );
    let limited = json!({"data":{"name":"U1","progress":25}});
    assert_eq!(public_view(&admin, &minimal).await, limited);
    let other = Uuid::new_v4();
    machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into printers (id,name,address,status,model)
             values ($1,'Other','http://127.0.0.1:8','connected','snapmaker-u1')",
        )
        .bind(other),
        execute
    )
    .unwrap();
    let request = overlay(&obs)
        .bearer_auth(&minimal.token)
        .query(&[("printer_id", other.to_string()), ("fields", "file".into())]);
    assert_eq!(read_view(request).await, limited);
}

#[tokio::test]
async fn a_link_tracks_pauses_and_missing_heaters_but_drops_offline_job_details() {
    let db = common::database().await;
    let (app, id) = printing(&db).await;
    let fields = ["status", "file", "progress", "layers", "left", "chamber"];
    let link = grant(&app, id, &fields, false).await;
    assert_eq!(public_view(&app, &link).await["data"]["chamber"], 32.0);
    machines_sql!(
        &db.pool,
        sqlx::query("update printers set job_state='paused', chamber_temp=null where id=$1")
            .bind(id),
        execute
    )
    .unwrap();
    assert_eq!(
        public_view(&app, &link).await,
        json!({"data":{
            "status":"Paused", "file":"rotor.gcode", "progress":25,
            "layer":12, "total_layers":48, "left":245
        }})
    );
    machines_sql!(
        &db.pool,
        sqlx::query("update printers set status='unavailable' where id=$1").bind(id),
        execute
    )
    .unwrap();
    assert_eq!(
        public_view(&app, &link).await,
        json!({"data":{"status":"Offline"}})
    );
    machines_sql!(
        &db.pool,
        sqlx::query("update printers set status='connected', job_state='standby' where id=$1")
            .bind(id),
        execute
    )
    .unwrap();
    assert_eq!(public_view(&app, &link).await["data"]["status"], "Idle");
}

#[tokio::test]
async fn overlay_estimates_remaining_time_but_never_exposes_private_preparation_details() {
    let db = common::database().await;
    let (app, id) = printing(&db).await;
    let link = grant(&app, id, &["status", "progress", "left", "nozzle"], true).await;
    machines_sql!(
        &db.pool,
        sqlx::query(
            r#"update printers set remaining_seconds=null, camera_rotation=90,
            toolheads='[{"active":true,"temperature":215.0,"target":220.0,"label":"T0"}]' where id=$1"#,
        )
        .bind(id),
        execute
    )
    .unwrap();
    let output = public_view(&app, &link).await;
    assert_eq!(
        output["data"],
        json!({"status":"Printing","progress":25,"left":300,"nozzle":215.0})
    );
    assert_eq!(output["camera"]["orientation"]["rotation"], 90);
    machines_sql!(
        &db.pool,
        sqlx::query(r#"update printers set details='{"preparing":"secret step"}' where id=$1"#)
            .bind(id),
        execute
    )
    .unwrap();
    assert_eq!(
        public_view(&app, &link).await["data"],
        json!({"status":"Preparing","nozzle":215.0})
    );
}

#[tokio::test]
async fn overlay_omits_an_estimate_without_usable_print_progress_and_duration() {
    let db = common::database().await;
    let (app, id) = printing(&db).await;
    let link = grant(&app, id, &["left"], false).await;
    for (progress, duration) in [(0.005, 100.0), (1.0, 100.0), (0.25, 0.0)] {
        machines_sql!(
            &db.pool,
            sqlx::query(
                "update printers set remaining_seconds=null, job_progress=$2, print_duration=$3 where id=$1",
            )
            .bind(id)
            .bind(progress)
            .bind(duration),
            execute
        )
        .unwrap();
        assert_eq!(public_view(&app, &link).await, json!({"data":{}}));
    }
}

#[tokio::test]
async fn temporarily_missing_camera_clears_output_until_the_same_source_returns() {
    let db = common::database().await;
    let (app, id) = workshop(&db, "rtsp://camera.invalid/front").await;
    let video = grant(&app, id, &["name"], true).await;
    // Simulate loss and rediscovery without an administrator changing the selection.
    for url in [
        None,
        Some("rtsp://camera.invalid/other"),
        Some("rtsp://camera.invalid/front"),
    ] {
        machines_sql!(
            &db.pool,
            sqlx::query("update printers set camera_url=$2 where id=$1")
                .bind(id)
                .bind(url),
            execute
        )
        .unwrap();
        let request = overlay(&app).bearer_auth(&video.token);
        if url == Some("rtsp://camera.invalid/front") {
            assert_eq!(read_view(request).await["data"], json!({"name":"U1"}));
        } else {
            let response = request.send().await.unwrap();
            assert_eq!(response.status(), 503);
            assert_eq!(
                response.json::<Value>().await.unwrap(),
                json!({"error":"camera"})
            );
            within(
                WAIT,
                closed(stream(&app, "", Some(&video.token)).await, false),
            )
            .await;
        }
    }
    revoke(&app, &video).await;
    unauthorized(overlay(&app).bearer_auth(&video.token)).await;
}

#[tokio::test]
async fn replacing_a_camera_invalidates_video_and_removing_the_printer_invalidates_graphics() {
    let db = common::database().await;
    let (app, id) = workshop(&db, "rtsp://camera.invalid/front").await;
    let revision = listed(&app).await["overlay_revision"].clone();
    let video = grant(&app, id, &["name"], true).await;
    let graphics = grant(&app, id, &["name"], false).await;
    assert_eq!(public_view(&app, &video).await["camera"]["kind"], "rtsp");
    let change = json!({"camera":"rtsp://camera.invalid/back"});
    assert_eq!(edit(&app, id, change).await.status(), 204);
    unauthorized(overlay(&app).bearer_auth(&video.token)).await;
    let stale = common::client()
        .post(format!("{}{TOKENS}", app.url))
        .json(
            &json!({"printer_id":id, "label":"Stale", "fields":[], "video":true,
            "revision":revision, "lifetime_hours":24}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(stale.status(), 409);
    assert_eq!(
        edit(&app, id, json!({"camera":"rtsp://camera.invalid/front"}))
            .await
            .status(),
        204
    );
    unauthorized(overlay(&app).bearer_auth(&video.token)).await;
    let list: Value = reqwest::get(format!("{}{TOKENS}", app.url))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        list["tokens"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == json!(video.id) && t["revoked"] == true)
    );
    assert_eq!(
        public_view(&app, &graphics).await,
        json!({"data":{"name":"U1"}})
    );

    let removed = common::client()
        .delete(format!("{}/api/printers/{id}", app.url))
        .timeout(WAIT)
        .send()
        .await
        .unwrap();
    assert_eq!(removed.status(), 204);
    unauthorized(overlay(&app).bearer_auth(&graphics.token)).await;
}

fn stream_url(app: &App, query: &str) -> String {
    format!(
        "{}/api/overlay/stream{query}",
        app.url.replace("http", "ws")
    )
}

async fn stream(app: &App, query: &str, token: Option<&str>) -> Socket {
    let url = stream_url(app, query);
    let (mut socket, _) = within(WAIT, tokio_tungstenite::connect_async(url))
        .await
        .unwrap();
    if let Some(token) = token {
        within(WAIT, socket.send(Message::text(token.to_owned())))
            .await
            .unwrap();
    }
    socket
}

// A refused viewer must never get pixels. A previously authorized socket
// can still have frames in flight while the server notices the revocation.
async fn closed(mut socket: Socket, was_live: bool) {
    loop {
        match socket.next().await {
            None
            | Some(Ok(Message::Close(_)))
            | Some(Err(Error::Protocol(ProtocolError::ResetWithoutClosingHandshake))) => return,
            Some(Ok(Message::Binary(_))) => assert!(was_live, "unauthorized camera frame"),
            Some(Ok(Message::Text(text))) => assert!(is_error(&text), "{text}"),
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            other => panic!("unexpected WebSocket result: {other:?}"),
        }
    }
}

#[tokio::test]
async fn a_foreign_site_cannot_upgrade_and_a_workshop_session_cannot_stand_in_for_video() {
    let db = common::database().await;
    let (address, camera) = rtsp_camera().await;
    let (app, id) = workshop(&db, &format!("rtsp://{SIGN_IN}@{address}/stream")).await;
    let graphics = grant(&app, id, &["name"], false).await;
    let mut request = stream_url(&app, "?fps=2").into_client_request().unwrap();
    request
        .headers_mut()
        .insert("origin", "https://elsewhere.example".parse().unwrap());
    let refused = within(WAIT, tokio_tungstenite::connect_async(request))
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::Http(response) if response.status() == 403));

    let video = grant(&app, id, &["name"], true).await;
    let mut binary = stream(&app, "?fps=2", None).await;
    let bytes = Message::binary(video.token.as_bytes().to_vec());
    within(WAIT, binary.send(bytes)).await.unwrap();
    within(WAIT, closed(binary, false)).await;

    expire(&db, &video).await;
    for first in [
        Some(graphics.token.as_str()),
        Some(video.token.as_str()),
        Some(""),
        None,
    ] {
        let socket = stream(&app, "?fps=2", first).await;
        within(WAIT, closed(socket, false)).await;
    }
    assert_eq!(camera.taken.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn obs_receives_capped_usb_jpegs_only_until_the_link_is_revoked() {
    let db = common::database().await;
    let (admin, id) = frame_rate::usb_workshop(&db).await;
    let link = grant(&admin, id, &["name"], true).await;
    let obs = signed_out(&db, &admin).await;
    assert_eq!(
        public_view(&obs, &link).await,
        json!({"data":{"name":"U1"},"camera":{"kind":"usb"}})
    );

    let started = Instant::now();
    let mut socket = stream(&obs, "?fps=2", Some(&link.token)).await;
    within(WAIT, frame_rate::socket_jpegs(&mut socket, 3, (32, 24))).await;
    assert!(started.elapsed() >= Duration::from_millis(850));
    revoke(&admin, &link).await;
    within(Duration::from_secs(3), closed(socket, true)).await;
    let retry = stream(&obs, "?fps=2", Some(&link.token)).await;
    within(WAIT, closed(retry, false)).await;
}

#[tokio::test]
async fn without_a_frame_limit_obs_gets_the_original_rtsp_video() {
    let db = common::database().await;
    let (address, _) = rtsp_camera().await;
    let (admin, id) = workshop(&db, &format!("rtsp://{SIGN_IN}@{address}/stream")).await;
    let link = grant(&admin, id, &["status"], true).await;
    let obs = signed_out(&db, &admin).await;
    let mut socket = stream(&obs, "", Some(&link.token)).await;
    let Message::Text(codec) = next(&mut socket).await else {
        panic!("expected the H.264 codec first");
    };
    let codec: Value = serde_json::from_str(&codec).unwrap();
    assert_eq!(codec["codec"], CODEC);
    assert_eq!(first_box(&next(&mut socket).await), "ftyp");
    assert_eq!(first_box(&next(&mut socket).await), "moof");
    revoke(&admin, &link).await;
    within(Duration::from_secs(3), closed(socket, true)).await;
}
