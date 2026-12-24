use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::get;
use uuid::Uuid;

use super::{Backend, conflict, manifest, publish, save, success};
use crate::library::storage::{Bucket, Destination};

mod managed;

// Disposable RustFS covers normal publication in the Library API tests.
// Force races here that would otherwise require timing two service requests.
async fn classic_bucket(router: Router) -> Backend {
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
        let backend = managed::bucket(manifest_race(id, winner)).await;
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
        managed::bucket(Router::new().route("/projects/Projects/{project}/part.step", route)).await;
    let path = "Projects/Desk bracket [a2bc1234abcd]/part.step";
    success(publish(&backend, path, b"first").await);
    conflict(publish(&backend, path, b"other").await);
    conflict(publish(&backend, path, b"longer").await);
}

#[tokio::test]
async fn an_enrolled_manifest_receipt_is_verified_without_republishing_it() {
    let id = Uuid::new_v4();
    let receipt = manifest(id, 1);
    let backend = managed::bucket(listed(listing(&[], false), receipt.clone())).await;
    success(backend.verify_manifest(super::DIR, &receipt).await);
    conflict(backend.verify_manifest(super::DIR, &manifest(id, 2)).await);
}

#[tokio::test]
async fn a_remote_manifest_outage_is_not_a_working_directory_edit() {
    let backend = managed::bucket(Router::new().route(
        "/projects/Projects/{project}/project.json",
        get(|| async { StatusCode::SERVICE_UNAVAILABLE }),
    ))
    .await;
    let receipt = manifest(Uuid::new_v4(), 1);
    assert_eq!(
        backend
            .verify_manifest(super::DIR, &receipt)
            .await
            .unwrap_err()
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

fn listing(entries: &[(&str, usize)], truncated: bool) -> String {
    let prefix = format!("{}/", super::DIR);
    let mut body = format!(
        "<ListBucketResult><Prefix>{prefix}</Prefix><KeyCount>{}</KeyCount>\
         <IsTruncated>{truncated}</IsTruncated>",
        entries.len()
    );
    for (name, size) in entries {
        body.push_str(&format!(
            "<Contents><Key>{prefix}{name}</Key><Size>{size}</Size>\
             <LastModified>2025-01-01T00:00:00Z</LastModified>\
             <ETag>\"opaque\"</ETag></Contents>"
        ));
    }
    body + "</ListBucketResult>"
}

fn listed(body: String, receipt: Vec<u8>) -> Router {
    let project = get(move || {
        let bytes = receipt.clone();
        async move { object(bytes) }
    });
    Router::new()
        .route("/projects/", get(move || std::future::ready(body.clone())))
        .route("/projects/Projects/{project}/project.json", project)
}

fn object(body: Vec<u8>) -> impl axum::response::IntoResponse {
    (
        [
            (header::ETAG, "\"opaque\""),
            (header::LAST_MODIFIED, "Wed, 01 Jan 2025 00:00:00 GMT"),
        ],
        body,
    )
}

#[tokio::test]
async fn incomplete_or_unsafe_object_listings_never_report_missing_files() {
    let receipt = manifest(Uuid::new_v4(), 1);
    let metadata = ("project.json", receipt.len());
    let complete = listing(&[metadata], false);
    for body in [
        listing(&[], false),
        listing(&[metadata], true),
        listing(&[metadata, metadata], false),
        listing(&[metadata, ("../other", 0)], false),
        listing(&[metadata, ("Models", 0), ("Models/part", 0)], false),
        listing(&[metadata, ("part", 0), ("part/", 0)], false),
        complete.replace("<KeyCount>1", "<KeyCount>2"),
        complete.replace("<IsTruncated>false</IsTruncated>", ""),
        complete.replace("<Key>Projects", "<Key>Projects-other"),
    ] {
        let backend = managed::bucket(listed(body, receipt.clone())).await;
        assert!(backend.scan_working(super::DIR, &receipt).await.is_err());
    }
    let changed = manifest(Uuid::new_v4(), 1);
    let backend = managed::bucket(listed(complete, changed)).await;
    assert_eq!(
        backend
            .scan_working(super::DIR, &receipt)
            .await
            .unwrap_err()
            .0,
        StatusCode::CONFLICT
    );
}

fn conditional(headers: HeaderMap, changed: bool) -> axum::response::Response {
    use axum::response::IntoResponse;

    if headers
        .get(header::IF_MATCH)
        .is_none_or(|v| v != "\"opaque\"")
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if changed {
        return StatusCode::PRECONDITION_FAILED.into_response();
    }
    object(b"abc".to_vec()).into_response()
}

#[tokio::test]
async fn object_reads_require_the_listed_version_and_hash_the_body() {
    let receipt = manifest(Uuid::new_v4(), 1);
    let body = listing(
        &[
            ("project.json", receipt.len()),
            ("part.step", 3),
            ("", 0),
            ("sub/", 0),
        ],
        false,
    );
    let stale = Arc::new(AtomicBool::new(false));
    let changed = stale.clone();
    let route = get(move |headers: HeaderMap| {
        std::future::ready(conditional(headers, changed.load(Ordering::SeqCst)))
    });
    let router =
        listed(body, receipt.clone()).route("/projects/Projects/{project}/part.step", route);
    let backend = managed::bucket(router).await;
    let files = success(backend.scan_working(super::DIR, &receipt).await);
    assert_eq!(files.len(), 2);
    assert_eq!(files[1].path, "sub/");
    assert_eq!(files[1].size, 0);
    assert!(!files[1].settled());
    assert_eq!(files[1].sha256, None);
    assert!(files[0].settled());
    assert_eq!(files[0].path, "part.step");
    let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(files[0].sha256.as_deref(), Some(hash));
    let early = backend
        .snapshot_working(super::DIR, "part.step", hash, &receipt, u64::MAX)
        .await;
    assert_eq!(early.unwrap_err().0, StatusCode::CONFLICT);
    let copy = async || {
        backend
            .snapshot_working(super::DIR, "part.step", hash, &receipt, 0)
            .await
    };
    assert_eq!(
        std::io::read_to_string(success(copy().await)).unwrap(),
        "abc"
    );
    stale.store(true, Ordering::SeqCst);
    assert_eq!(copy().await.unwrap_err().0, StatusCode::CONFLICT);
    assert!(backend.scan_working(super::DIR, &receipt).await.is_err());
}

#[tokio::test]
async fn a_partial_reply_is_not_the_listed_version_even_with_the_expected_tag_and_length() {
    let receipt = manifest(Uuid::new_v4(), 1);
    let body = listing(&[("project.json", receipt.len()), ("part.step", 3)], false);
    let route = get(|| async {
        (
            [
                (header::ETAG, "\"opaque\""),
                (header::CONTENT_RANGE, "bytes 0-2/10"),
            ],
            "abc",
        )
    });
    let router =
        listed(body, receipt.clone()).route("/projects/Projects/{project}/part.step", route);
    let backend = managed::bucket(router).await;
    assert_eq!(
        backend
            .scan_working(super::DIR, &receipt)
            .await
            .unwrap_err()
            .0,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn changes_to_the_complete_listing_during_a_matching_read_invalidate_the_scan() {
    let receipt = manifest(Uuid::new_v4(), 1);
    let unchanged = listing(&[("project.json", receipt.len()), ("part.step", 3)], false);
    let changed = listing(
        &[
            ("project.json", receipt.len()),
            ("part.step", 3),
            ("new.step", 3),
        ],
        false,
    );
    let consumed = Arc::new(AtomicBool::new(false));
    let observe = consumed.clone();
    let page = get(move || {
        std::future::ready(if observe.load(Ordering::SeqCst) {
            changed.clone()
        } else {
            unchanged.clone()
        })
    });
    let part = get(move |headers: HeaderMap| {
        consumed.store(true, Ordering::SeqCst);
        std::future::ready(conditional(headers, false))
    });
    let router = Router::new()
        .route("/projects/", page)
        .route("/projects/Projects/{project}/part.step", part)
        .route(
            "/projects/Projects/{project}/project.json",
            get({
                let receipt = receipt.clone();
                move || std::future::ready(object(receipt.clone()))
            }),
        );
    let backend = managed::bucket(router).await;
    assert_eq!(
        backend
            .scan_working(super::DIR, &receipt)
            .await
            .unwrap_err()
            .0,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn a_refused_deletion_is_not_retried_and_stops_the_rest() {
    use std::sync::atomic::AtomicUsize;
    let requests = Arc::new(AtomicUsize::new(0));
    let seen = requests.clone();
    let route = axum::routing::delete(move || {
        seen.fetch_add(1, Ordering::SeqCst);
        async { StatusCode::SERVICE_UNAVAILABLE }
    });
    let backend = classic_bucket(Router::new().route("/projects/parts/sha256/{key}", route)).await;
    let keys = (0..20)
        .map(|n| serde_json::from_value(format!("{n:064x}").into()).unwrap())
        .collect();
    assert!(backend.delete(keys).await.is_err());
    assert_eq!(requests.load(Ordering::SeqCst), 8);
}
