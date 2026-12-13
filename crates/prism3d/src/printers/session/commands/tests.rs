use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;

use super::*;
use crate::printers::{protocol::Protocol, session, store::Connection};

#[tokio::test]
async fn a_queued_printer_control_waits_until_the_power_off_proof_is_dropped() {
    let mut session = fake_session().await;
    let (proof_reply, proof_answer) = oneshot::channel();
    let (control_reply, control_answer) = oneshot::channel();
    let (checked, mut check_finished) = oneshot::channel();
    let (commands, mut inbox) = mpsc::channel(2);
    assert!(
        commands
            .try_send(Command::CheckPowerOff(proof_reply))
            .is_ok()
    );
    assert!(
        commands
            .try_send(Command::Control {
                control: Control::Pause,
                reply: control_reply,
            })
            .is_ok()
    );
    let work = async move {
        session.obey(inbox.recv().await.unwrap()).await;
        checked.send(()).unwrap();
        session.obey(inbox.recv().await.unwrap()).await;
    };
    let task = tokio::spawn(work);
    let proof = timeout(Duration::from_secs(3), proof_answer)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    // On this single-threaded runtime the session has run up to its next await.
    // The check must still own the session's command slot, not just return a fresh timestamp.
    assert_eq!(
        check_finished.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    );
    drop(proof);
    assert_eq!(
        timeout(Duration::from_secs(3), control_answer)
            .await
            .unwrap()
            .unwrap(),
        Ok(())
    );
    task.await.unwrap();
}

async fn fake_session() -> Session {
    let router = Router::new()
        .route(
            "/printer/objects/list",
            get(|| async {
                Json(json!({"result": {"objects": ["print_stats", "extruder", "idle_timeout"]}}))
            }),
        )
        .route(
            "/printer/objects/query",
            get(|| async {
                Json(json!({"result": {"status": {
                    "print_stats": {"state": "standby"},
                    "idle_timeout": {"state": "Idle"},
                    "extruder": {"temperature": 28, "target": 0}
                }}}))
            }),
        )
        .route(
            "/printer/print/pause",
            post(|| async { axum::http::StatusCode::NO_CONTENT }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let id = Uuid::new_v4();
    let sessions = Sessions::default();
    Session {
        id,
        printer: Connection {
            id,
            protocol: Protocol::Moonraker,
            address,
            username: None,
            token: None,
            serial: None,
            door_sensor: false,
        },
        http: reqwest::Client::new(),
        // Obey calls only the printer; no pool connection is opened.
        pool: sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://127.0.0.1:1/not-used")
            .unwrap(),
        live: Protocol::Moonraker.live(),
        every: sessions.every,
        tasks: sessions.tasks,
        history: sessions.history,
        plate_images: sessions.plate_images,
        fetched: Default::default(),
        finish_photos: sessions.finish_photos,
        cameras: None,
        finish: session::Finish::new(sessions.photo_every),
        positions: Default::default(),
        drying: Default::default(),
    }
}
