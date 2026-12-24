use std::time::Duration;

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, Uri, header},
};
use sea_query::{Expr, ExprTrait, Query};
use serde::Deserialize;
use uuid::Uuid;

use super::*;
use crate::{
    Cameras, Equipment, Sessions,
    database::query_pool,
    startup_tests::{listener, test_runtime},
    test_database::Database,
};

const SERIAL: &str = "SN25001K000042";

fn connection<'a>(address: &'a str) -> NewPrinter<'a> {
    NewPrinter::prusalink(
        address,
        " fixture-key ",
        " prusa-xl ",
        " Fixture XL ",
        Some(" Bay 4 "),
    )
    .unwrap()
}

#[test]
fn shared_prusalink_rejects_malformed_setup_fields() {
    for (model, key, name, location) in [
        ("bambu-x1c", "fixture-key", "Fixture", None),
        ("prusa-xl", "bad\nkey", "Fixture", None),
        ("prusa-xl", "fixture-key", " ", None),
        ("prusa-xl", "fixture-key", "Fixture", Some("Bench\t4")),
    ] {
        let result = NewPrinter::prusalink("http://127.0.0.1", key, model, name, location);
        assert!(matches!(result, Err(ApiError::Refused(_))));
    }
}

async fn prusalink_peer(State(public_info): State<bool>, uri: Uri, headers: HeaderMap) -> Response {
    assert!(!headers.contains_key("x-api-key"));
    if !(headers.contains_key(header::AUTHORIZATION) || public_info && uri.path() == "/api/v1/info")
    {
        return (
            StatusCode::UNAUTHORIZED,
            [(
                header::WWW_AUTHENTICATE,
                r#"Digest realm="Fixture", nonce="fixture", algorithm=SHA-256"#,
            )],
        )
            .into_response();
    }
    match uri.path() {
        "/api/version" => Json(json!({"api": "1.0.0"})).into_response(),
        "/api/v1/status" => Json(json!({"printer": {"state": "IDLE"}})).into_response(),
        "/api/v1/info" => Json(json!({"serial_number": SERIAL})).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

#[tokio::test]
async fn a_public_prusalink_serial_cannot_identify_a_shared_printer() {
    let (address, server) = listener(Router::new().fallback(prusalink_peer).with_state(true)).await;
    assert!(matches!(
        connection(&address).verify_prusalink().await,
        Err(ApiError::CodedConflict {
            code: "prusa_local_identity_missing",
            ..
        })
    ));
    server.abort();
}

#[tokio::test]
async fn prusalink_setup_distinguishes_a_rejected_key_from_an_unavailable_peer() {
    for (status, expected) in [
        (StatusCode::FORBIDDEN, "prusalink_auth"),
        (StatusCode::SERVICE_UNAVAILABLE, "prusalink_unavailable"),
    ] {
        let (address, server) =
            listener(Router::new().fallback(move || async move { status })).await;
        let result = connection(&address).verify_prusalink().await;
        let Err(ApiError::Upstream { code, .. }) = result else {
            panic!("expected a typed upstream failure");
        };
        assert_eq!(code, expected);
        server.abort();
    }
}

#[derive(Deserialize)]
struct Saved {
    id: Uuid,
}

async fn saved_id(response: Response, status: StatusCode) -> Uuid {
    assert_eq!(response.status(), status);
    let bytes = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    serde_json::from_slice::<Saved>(&bytes).unwrap().id
}

async fn runtime() -> (Database, crate::Runtime) {
    let db = Database::new().await;
    let equipment = Equipment {
        sessions: Sessions::default(),
        cameras: Cameras::new(Duration::from_secs(1)),
        filaments: Default::default(),
    };
    let runtime = test_runtime(&db.pool, Default::default(), equipment).await;
    (db, runtime)
}

#[tokio::test]
async fn an_authenticated_prusalink_share_returns_the_same_workshop_printer_on_retry() {
    let (db, runtime) = runtime().await;
    let (address, server) =
        listener(Router::new().fallback(prusalink_peer).with_state(false)).await;
    let printer = connection(&address);
    let hardware = printer.verify_prusalink().await.unwrap();
    let mut changes = runtime.sessions().material_wakes();
    let tx = db.pool.begin().await.unwrap();
    let response = printer.save_shared(&runtime, tx, hardware).await.unwrap();
    let id = saved_id(response, StatusCode::CREATED).await;
    tokio::time::timeout(Duration::from_secs(2), changes.changed())
        .await
        .unwrap()
        .unwrap();

    let tx = db.pool.begin().await.unwrap();
    let response = printer.save_shared(&runtime, tx, hardware).await.unwrap();
    assert_eq!(saved_id(response, StatusCode::OK).await, id);
    let rows = store::list(&db.pool).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Fixture XL");
    assert_eq!(rows[0].location.as_deref(), Some("Bay 4"));
    assert_eq!(rows[0].model.as_deref(), Some("prusa-xl"));
    let statement = Query::select()
        .columns(["prusa_hardware", "access_user"])
        .from("printers")
        .and_where(Expr::col("id").eq(id))
        .take();
    let saved: (Vec<u8>, String) =
        query_pool!(&db.pool, statement, query_as_with, fetch_one).unwrap();
    assert_eq!(saved.0, hardware);
    assert_eq!(saved.1, "maker");
    runtime.sessions().stop(id);
    server.abort();
}

#[tokio::test]
async fn standalone_prusalink_saves_a_camera_with_the_new_workshop_connection() {
    let (db, runtime) = runtime().await;
    let (address, server) =
        listener(Router::new().fallback(|| async { StatusCode::NOT_FOUND })).await;
    let camera_url = "http://camera.invalid/fixture";
    let fields: inputs::CameraFields =
        serde_json::from_value(json!({"camera": camera_url})).unwrap();
    let camera = fields
        .checked_change(Protocol::PrusaLink, true, runtime.cameras())
        .await
        .unwrap();
    let tx = db.pool.begin().await.unwrap();
    let response = connection(&address)
        .save_prusalink(&runtime.0, tx, None, camera)
        .await
        .unwrap();
    let id = saved_id(response, StatusCode::CREATED).await;
    let statement = Query::select()
        .columns(["prusa_hardware", "camera_url"])
        .from("printers")
        .and_where(Expr::col("id").eq(id))
        .take();
    let saved: (Option<Vec<u8>>, Option<String>) =
        query_pool!(&db.pool, statement, query_as_with, fetch_one).unwrap();
    assert_eq!(saved, (None, Some(camera_url.to_owned())));
    runtime.sessions().stop(id);
    server.abort();
}

#[tokio::test]
async fn a_refused_camera_rolls_back_prusalink_creation() {
    let (db, runtime) = runtime().await;
    let fields: inputs::CameraFields =
        serde_json::from_value(json!({"camera": "http://127.0.0.1/fixture"})).unwrap();
    let camera = fields
        .checked_change(Protocol::PrusaLink, true, runtime.cameras())
        .await
        .unwrap();
    let tx = db.pool.begin().await.unwrap();
    let result = connection("http://printer.invalid")
        .save_prusalink(&runtime.0, tx, None, camera)
        .await;
    assert!(matches!(result, Err(ApiError::Refused("camera"))));
    assert!(store::list(&db.pool).await.unwrap().is_empty());
}
