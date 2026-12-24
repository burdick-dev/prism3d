//! The real bundled queue, with no Filament, Projects or device listener.
mod common;
#[path = "production_queue/fixture.rs"]
mod fixture;

use std::sync::Arc;
use std::time::Duration;

use prism3d_contracts::host::production_access_v1::{
    ProductionSubmitters, RecordedSubmitter, bind_production_access,
};
use prism3d_host::{LocalIdentity, LocalProductionSubmitters};
use production_service::Store;
use reqwest::{Response, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use fixture::{Database, owner};

const HISTORY: Uuid = Uuid::from_u128(4);

fn options(store: Store) -> common::Options {
    common::Options {
        providers: vec![common::test_provider()],
        app_routes: Arc::new(move |_, host| {
            prism3d::production_queue(host.clone(), store.clone(), HISTORY)
        }),
        ..Default::default()
    }
}

async fn submitter(host: &common::App, cookie: &str) -> RecordedSubmitter {
    let identity = LocalIdentity::new(host.host.clone());
    let (grant, access) = bind_production_access();
    let port = LocalProductionSubmitters::new(identity.clone(), access, HISTORY);
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(axum::http::header::COOKIE, cookie.parse().unwrap());
    let (caller, _) = identity.verified_session(&headers).await.unwrap().unwrap();
    port.capture_submitter(&grant, &caller).await.unwrap()
}

#[tokio::test]
async fn postgres_queue_reads_current_host_grants() {
    reads_current_host_grants(Database::Postgres(test_support::postgres().await)).await;
}

#[tokio::test]
async fn sqlite_queue_reads_current_host_grants() {
    reads_current_host_grants(Database::sqlite().await).await;
}

async fn read_queue(url: &str, cookie: &str) -> Response {
    common::client()
        .get(url)
        .header("Cookie", cookie)
        .send()
        .await
        .unwrap()
}

async fn reads_current_host_grants(production: Database) {
    let workshop = common::database().await;
    let app = common::serve_with(&workshop, options(production.open().await)).await;
    let provider = common::test_provider().id;
    let author = common::session_cookie(&workshop.host_pool, provider).await;
    let admin = common::admin_cookie(&workshop.host_pool, provider).await;
    let actor = submitter(&app, &author).await;
    let (submission, request) = production.seed(actor).await;
    let queue = format!("{}/api/production/queue", app.url);
    for viewer in [&admin, &author] {
        assert_first_page(read_queue(&queue, viewer).await, submission, request).await;
    }

    sqlx::query("update profiles set suspended=true where id=$1")
        .bind(Uuid::from(actor.profile))
        .execute(&workshop.host_pool)
        .await
        .unwrap();
    let restarted = common::serve_with(&workshop, options(production.open().await)).await;
    let cursor = format!("{}/api/production/queue?after=50", restarted.url);
    assert_held_tail(read_queue(&cursor, &admin).await).await;
}

async fn assert_held_tail(response: Response) {
    assert_eq!(response.status(), StatusCode::OK);
    let tail = response.json::<Vec<Value>>().await.unwrap();
    assert_eq!(tail.len(), 1);
    assert_eq!(tail[0]["position"], 51);
    assert_eq!(tail[0]["access_hold"], true);
    assert_eq!(tail[0]["claimed_printers"], json!([]));
    assert_eq!(tail[0]["unclaimed"], 5);
}

async fn assert_first_page(response: Response, submission: Uuid, request: Uuid) {
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let page = response.json::<Vec<Value>>().await.unwrap();
    assert_eq!(page.len(), 50);
    assert_eq!(page[49]["position"], 50);
    assert_eq!(
        page[0],
        json!({
            "position":1,"submission_id":submission,"id":request,
            "plate_number":4294967295_i64,"priority":-2,"assigned_printer":Uuid::from_u128(21),
            "access_hold":false,"requested":8,"claimed":2,
            "claimed_printers":[Uuid::from_u128(21),Uuid::from_u128(22)],"completed":1,
            "failed":2,"cancelled":1,"rejected":1,"remaining":7,"unclaimed":2,"needs_replacement":3
        })
    );
}

#[tokio::test]
async fn postgres_queue_is_read_only_and_requires_a_verified_viewer() {
    read_only_and_verified_viewer(Database::Postgres(test_support::postgres().await)).await;
}

#[tokio::test]
async fn sqlite_queue_is_read_only_and_requires_a_verified_viewer() {
    read_only_and_verified_viewer(Database::sqlite().await).await;
}

async fn read_only_and_verified_viewer(production: Database) {
    let workshop = common::database().await;
    let app = common::serve_with(&workshop, options(production.open().await)).await;
    let admin = common::admin_cookie(&workshop.host_pool, common::test_provider().id).await;
    let queue = format!("{}/api/production/queue", app.url);
    let client = common::client();
    let forged = client
        .get(&queue)
        .header("x-prism3d-role", "admin")
        .send()
        .await
        .unwrap();
    assert_eq!(forged.status(), StatusCode::UNAUTHORIZED);
    let mutation = client
        .post(&queue)
        .header("Cookie", &admin)
        .send()
        .await
        .unwrap();
    assert_eq!(mutation.status(), StatusCode::METHOD_NOT_ALLOWED);

    let omitted = common::serve_with(&workshop, common::Options::default()).await;
    let absent = client
        .get(format!("{}/api/production/queue", omitted.url))
        .send()
        .await
        .unwrap();
    assert_eq!(absent.status(), StatusCode::NOT_FOUND);

    assert_owner_outage(&production, &queue, &admin).await;
    sqlx::query("alter table profiles rename to unavailable")
        .execute(&workshop.host_pool)
        .await
        .unwrap();
    let unavailable = read_queue(&queue, &admin).await;
    assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);
}

async fn assert_owner_outage(production: &Database, queue: &str, admin: &str) {
    owner!(production, pool, {
        sqlx::query("alter table plate_requests rename to unavailable")
            .execute(pool)
            .await
            .unwrap();
    });
    let unavailable = read_queue(queue, admin).await;
    assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);

    owner!(production, pool, {
        sqlx::query("alter table unavailable rename to plate_requests")
            .execute(pool)
            .await
            .unwrap();
    });
    let recovered = read_queue(queue, admin).await;
    assert_eq!(recovered.status(), StatusCode::OK);
    assert_eq!(recovered.json::<Value>().await.unwrap(), json!([]));
}

async fn await_blocked_read(production: &PgPool, blocker: i32) {
    while !sqlx::query_scalar::<_, bool>(
        "select exists(select from pg_stat_activity where datname=current_database()
         and wait_event_type='Lock' and $1 = any(pg_blocking_pids(pid)))",
    )
    .bind(blocker)
    .fetch_one(production)
    .await
    .unwrap()
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn revocation_while_the_queue_read_waits_prevents_disclosure() {
    let workshop = common::database().await;
    let owner = Database::Postgres(test_support::postgres().await);
    let app = common::serve_with(&workshop, options(owner.open().await)).await;
    let cookie = common::session_cookie(&workshop.host_pool, common::test_provider().id).await;
    let viewer = submitter(&app, &cookie).await;
    owner.seed(viewer).await;
    let Database::Postgres(production) = owner else {
        unreachable!("only PostgreSQL has an access exclusive table lock")
    };
    let mut gate = production.pool.begin().await.unwrap();
    sqlx::query("lock plate_requests in access exclusive mode")
        .execute(&mut *gate)
        .await
        .unwrap();
    let blocker: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *gate)
        .await
        .expect("the queue fixture's lock holder");
    let url = format!("{}/api/production/queue", app.url);
    let response = tokio::spawn(async move {
        common::client()
            .get(url)
            .header("Cookie", cookie)
            .send()
            .await
            .unwrap()
    });
    tokio::time::timeout(
        Duration::from_secs(5),
        await_blocked_read(&production.pool, blocker),
    )
    .await
    .expect("the queue read waited after authenticating the viewer");
    sqlx::query("update profiles set access_version=access_version+1 where id=$1")
        .bind(Uuid::from(viewer.profile))
        .execute(&workshop.host_pool)
        .await
        .unwrap();
    gate.commit().await.unwrap();
    assert_eq!(response.await.unwrap().status(), StatusCode::UNAUTHORIZED);
}
