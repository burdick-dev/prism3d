use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::get;
use uuid::Uuid;

use super::{Backend, conflict, manifest, publish, save, success};
use crate::library::storage::{Bucket, Destination};

// Disposable RustFS covers normal publication in the Library API tests.
// Force races here that would otherwise require timing two service requests.
async fn bucket(router: Router) -> Backend {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let destination = Destination {
        endpoint: Some(format!("http://{}", listener.local_addr().unwrap())),
        bucket: "projects".into(),
        region: "us-east-1".into(),
    };
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    Backend::S3(Bucket::new(
        &destination,
        "fixture".into(),
        "fixture".into(),
        "test",
    ))
}

fn manifest_race(id: Uuid, winner: i64) -> Router {
    let route = get(move |State(raced): State<Arc<AtomicBool>>| async move {
        let generation = if raced.load(Ordering::SeqCst) {
            winner
        } else {
            1
        };
        ([(header::ETAG, "\"opaque-tag\"")], manifest(id, generation))
    })
    .put(
        |State(raced): State<Arc<AtomicBool>>, headers: HeaderMap| async move {
            if headers
                .get(header::IF_MATCH)
                .is_none_or(|v| v != "\"opaque-tag\"")
            {
                return StatusCode::BAD_REQUEST;
            }
            raced.store(true, Ordering::SeqCst);
            StatusCode::PRECONDITION_FAILED
        },
    );
    Router::new()
        .route("/projects/Projects/{project}/project.json", route)
        .with_state(Arc::new(AtomicBool::new(false)))
}

#[tokio::test]
async fn a_losing_manifest_put_only_succeeds_if_the_winner_published_the_same_bytes() {
    let id = Uuid::new_v4();
    for winner in [2, 3] {
        let backend = bucket(manifest_race(id, winner)).await;
        let result = save(&backend, id, 2).await;
        if winner == 2 {
            success(result);
        } else {
            conflict(result);
        }
    }
}

#[tokio::test]
async fn a_working_put_losing_to_another_writer_checks_the_bytes_not_the_etag() {
    let route = get(|| async { ([(header::ETAG, "\"unrelated\"")], "first") }).put(
        |headers: HeaderMap| async move {
            if headers.get(header::IF_NONE_MATCH).is_some_and(|v| v == "*") {
                StatusCode::PRECONDITION_FAILED
            } else {
                StatusCode::BAD_REQUEST
            }
        },
    );
    let backend =
        bucket(Router::new().route("/projects/Projects/{project}/part.step", route)).await;
    let path = "Projects/Desk bracket [a2bc1234abcd]/part.step";
    success(publish(&backend, path, b"first").await);
    conflict(publish(&backend, path, b"other").await);
    conflict(publish(&backend, path, b"longer").await);
}
