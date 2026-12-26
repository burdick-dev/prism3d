use axum::body::{Body, to_bytes};
use axum::extract::OriginalUri;
use axum::http::{Method, Request, StatusCode};
use axum::response::Redirect;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use prism3d_host_db::query_pool;
use prism3d_identity::cookie::{Way, way_cookie};
use prism3d_identity::cookie_headers::SESSION_COOKIE;
use sea_query::{Expr, Query};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use test_support::HostDatabase;
use tokio::net::TcpListener;
use tokio::sync::{Notify, mpsc};
use tower::ServiceExt;
use uuid::Uuid;

use super::*;

const PATH: &str = "/api/settings/release-updates";
const CHECK: &str = "/api/settings/release-updates/check";
const FIRST: &str = "2026.12.0-alpha.1";
const CURRENT: &str = "2026.12.0-alpha.2";
const PROFILE: Uuid = Uuid::from_u128(1);
const PASSKEY: Uuid = Uuid::from_u128(2);
const KEY: [u8; 32] = [17; 32];
// The packaging suite checks these bytes against a selective Filament release.
const ASSET: &[u8] = include_bytes!("../../tests/fixtures/filament-release.json");

fn inventory() -> Value {
    let document: Value = serde_json::from_slice(ASSET).unwrap();
    let digest: String = Sha256::digest(ASSET)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let mut assets = vec![json!({
        "name":"release.json", "state":"uploaded", "digest":format!("sha256:{digest}")
    })];
    for (name, download) in document["products"]["filament"]["downloads"]
        .as_object()
        .unwrap()
    {
        assets.push(json!({"name":name, "state":"uploaded", "digest":download["digest"]}));
    }
    json!([{
        "name":"Prism3D", "tag_name":format!("v{CURRENT}"), "draft":false, "immutable":true,
        "published_at":"2026-12-26T05:00:00Z", "prerelease":true, "assets":assets,
        "body":format!("Release notes\n\n<!-- prism3d-release-v1:{} -->", STANDARD.encode(ASSET))
    }])
}

struct Fixture {
    db: HostDatabase,
    local: Settings,
    calls: mpsc::Receiver<(String, HeaderMap)>,
    answer: Arc<Notify>,
    task: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Fixture {
    async fn start(product: Product) -> Self {
        let db = HostDatabase::start().await;
        let profile = Query::insert()
            .into_table("profiles")
            .columns(["id", "name", "workshop_role"])
            .values_panic([Expr::val(PROFILE), Expr::val("Fixture"), Expr::val("admin")])
            .take();
        query_pool!(&db.pool, profile, query_with, execute).unwrap();
        let key = Query::insert()
            .into_table("passkeys")
            .columns(["id", "profile_id", "credential_id", "credential", "label"])
            .values_panic([
                Expr::val(PASSKEY),
                Expr::val(PROFILE),
                Expr::val(vec![1u8]),
                Expr::val(json!({})),
                Expr::val("Fixture"),
            ])
            .take();
        query_pool!(&db.pool, key, query_with, execute).unwrap();
        let host = Host {
            product,
            pool: db.pool.clone(),
            session_key: Arc::new(KEY),
            public_url: "http://localhost".into(),
            providers: Arc::default(),
            http: reqwest::Client::new(),
            web_index: None,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (called, calls) = mpsc::channel(4);
        let answer = Arc::new(Notify::new());
        let ready = answer.clone();
        let feed = get(
            move |OriginalUri(uri): OriginalUri, headers: HeaderMap| async move {
                called.send((uri.to_string(), headers)).await.unwrap();
                ready.notified().await;
                Json(inventory())
            },
        );
        let upstream = Router::new()
            .route("/list", feed)
            .route("/elsewhere", get(|| async { Redirect::to("/list") }))
            .route("/broken", get(|| async { Json(json!([])) }))
            .route("/large", get(|| async { vec![0_u8; 8 * 1024 * 1024 + 1] }));
        let task = tokio::spawn(async move { axum::serve(listener, upstream).await });
        let local = Settings {
            host,
            installed: Some(FIRST),
            checking: Arc::default(),
            source: transport::Source::Loopback(format!("{base}/list")),
        };
        Self {
            db,
            local,
            calls,
            answer,
            task,
        }
    }

    fn other_source(&self, path: &str) -> Settings {
        let transport::Source::Loopback(url) = &self.local.source else {
            unreachable!()
        };
        Settings {
            source: transport::Source::Loopback(url.replace("/list", path)),
            ..self.local.clone()
        }
    }

    async fn grant(&self, role: &str) {
        let update = Query::update()
            .table("profiles")
            .value("workshop_role", role.to_owned())
            .take();
        query_pool!(&self.db.pool, update, query_with, execute).unwrap();
    }

    async fn enable(&self) {
        let (status, data) = call(self.local.clone(), Method::PUT, json!({"enabled":true})).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            data,
            json!({"installed":FIRST,"enabled":true,"result":null})
        );
    }
}

async fn call(state: Settings, method: Method, body: Value) -> (StatusCode, Value) {
    let uri = if method == Method::POST { CHECK } else { PATH };
    let cookie = way_cookie(&KEY, Way::Passkey(PASSKEY), PROFILE, 0);
    let request = Request::builder()
        .uri(uri)
        .method(method)
        .header(header::COOKIE, format!("{SESSION_COOKIE}={cookie}"))
        .header(header::AUTHORIZATION, "Bearer local-only")
        .header("x-prism3d-role", "admin")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = router(state).oneshot(request).await.unwrap();
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
    let value = if status.is_success() {
        serde_json::from_slice(&bytes).unwrap()
    } else {
        Value::Null
    };
    (status, value)
}

#[tokio::test]
async fn only_an_explicit_check_after_consent_contacts_the_public_list() {
    let mut fixture = Fixture::start(Product::Filament).await;
    let state = fixture.local.clone();
    let (_, before) = call(state.clone(), Method::GET, Value::Null).await;
    assert_eq!(
        before,
        json!({"enabled":false,"installed":FIRST,"result":null})
    );
    assert_eq!(
        call(state.clone(), Method::POST, json!({})).await.0,
        StatusCode::CONFLICT
    );
    fixture.enable().await;
    assert!(fixture.calls.is_empty());
    fixture.answer.notify_one();
    let (status, after) = call(state.clone(), Method::POST, json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after["result"]["update"]["version"], CURRENT);
    assert_eq!(
        after["result"]["update"]["upgrade"]["migration"],
        "fresh install only"
    );
    assert_eq!(after["result"]["stale"], false);
    let (uri, sent) = fixture.calls.try_recv().unwrap();
    assert_eq!(uri, "/list");
    assert_eq!(sent[header::USER_AGENT], "Prism3D");
    assert_eq!(sent[header::ACCEPT], "application/vnd.github+json");
    for name in sent.keys() {
        assert!(matches!(
            name.as_str(),
            "host" | "user-agent" | "accept" | "cache-control"
        ));
    }
    assert_eq!(call(state.clone(), Method::GET, Value::Null).await.1, after);
    let mut upgraded = state.clone();
    upgraded.installed = Some(CURRENT);
    assert_eq!(
        call(upgraded, Method::GET, Value::Null).await.1["result"],
        Value::Null
    );
    assert_eq!(
        call(state.clone(), Method::PUT, json!({"enabled":false}))
            .await
            .1,
        before
    );
    fixture.enable().await;
    assert!(fixture.calls.is_empty());
}

#[tokio::test]
async fn failed_checks_keep_the_previous_workshop_result_and_retry_only_on_request() {
    let mut fixture = Fixture::start(Product::Prism3D).await;
    fixture.enable().await;
    fixture.answer.notify_one();
    let (_, initial) = call(fixture.local.clone(), Method::POST, json!({})).await;
    assert!(initial["result"]["checked_at"].is_string());
    assert!(initial["result"]["update"].is_null());
    let first = fixture.calls.try_recv().unwrap();
    for url in ["/elsewhere", "/broken", "/large"] {
        let (status, _) = call(fixture.other_source(url), Method::POST, json!({})).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert!(fixture.calls.is_empty());
        assert_eq!(
            call(fixture.local.clone(), Method::GET, Value::Null)
                .await
                .1,
            initial
        );
    }
    fixture.answer.notify_one();
    assert_eq!(
        call(fixture.local.clone(), Method::POST, json!({})).await.0,
        StatusCode::OK
    );
    assert_eq!(first, fixture.calls.try_recv().unwrap());
}

#[tokio::test]
async fn opting_out_then_back_in_or_losing_access_fences_in_flight_results() {
    let mut fixture = Fixture::start(Product::Filament).await;
    fixture.enable().await;
    for expected in [StatusCode::CONFLICT, StatusCode::FORBIDDEN] {
        let state = fixture.local.clone();
        let pending = tokio::spawn(call(state.clone(), Method::POST, json!({})));
        tokio::time::timeout(std::time::Duration::from_secs(3), fixture.calls.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            call(state.clone(), Method::POST, json!({})).await.0,
            StatusCode::CONFLICT
        );
        if expected == StatusCode::CONFLICT {
            call(state.clone(), Method::PUT, json!({"enabled":false})).await;
            fixture.enable().await;
        } else {
            fixture.grant("member").await;
        }
        fixture.answer.notify_one();
        assert_eq!(pending.await.unwrap().0, expected);
        fixture.grant("admin").await;
        assert!(call(state, Method::GET, Value::Null).await.1["result"].is_null());
    }
}

#[tokio::test]
async fn unauthorized_members_and_unpublished_builds_cannot_check() {
    let fixture = Fixture::start(Product::Prism3D).await;
    let request = Request::builder().uri(PATH).body(Body::empty()).unwrap();
    let unsigned = routes(fixture.local.host.clone())
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(unsigned.status(), StatusCode::FORBIDDEN);
    let mut local = fixture.local.clone();
    local.installed = None;
    assert_eq!(
        call(local.clone(), Method::PUT, json!({"enabled":true}))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(local, Method::POST, json!({})).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    fixture.enable().await;
    assert_eq!(
        call(
            fixture.local.clone(),
            Method::POST,
            json!({"url":"elsewhere"})
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    fixture.grant("member").await;
    for (method, body) in [
        (Method::GET, Value::Null),
        (Method::PUT, json!({"enabled":false})),
        (Method::POST, json!({})),
    ] {
        assert_eq!(
            call(fixture.local.clone(), method, body).await.0,
            StatusCode::FORBIDDEN
        );
    }
    assert!(fixture.calls.is_empty());
}

#[test]
fn stale_or_future_checks_do_not_offer_an_upgrade() {
    let now = Utc::now();
    for (age, stale) in [(6, false), (7, true), (-1, true)] {
        let result = Checked {
            product: "filament".into(),
            installed: FIRST.into(),
            checked_at: now - TimeDelta::days(age),
            update: inventory::compare(
                &serde_json::to_vec(&inventory()).unwrap(),
                Product::Filament,
                FIRST,
            )
            .unwrap(),
        }
        .view(now);
        assert_eq!(result.stale, stale);
        assert_eq!(result.update.is_some(), !stale);
    }
}

#[test]
fn only_published_versions_with_a_supported_channel_qualify() {
    assert_eq!(published(Some("true"), Some(FIRST)), Some(FIRST));
    assert_eq!(published(Some("false"), Some(FIRST)), None);
    assert_eq!(published(Some("true"), Some("0.1.0")), None);
    assert_eq!(published(None, None), None);
}
