//! The real bundled queue, with no Filament, Projects or device listener.
mod common;

use std::sync::Arc;
use std::time::Duration;

use prism3d_contracts::host::production_access_v1::{
    ProductionSubmitters, RecordedSubmitter, bind_production_access,
};
use prism3d_host::{LocalIdentity, LocalProductionSubmitters};
use production_service::Store;
use reqwest::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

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

async fn seed_queue(pool: &PgPool, owner: RecordedSubmitter) -> (Uuid, Uuid, Uuid) {
    sqlx::query_as(
        "with group_row as (
            insert into submissions (submitter, grant_revision, submission_key)
            values ($1,$2,gen_random_uuid()) returning id
         ), requests as (
            insert into plate_requests (id,submission_id,artifact_id,copies,requirements)
            select gen_random_uuid(),group_row.id,gen_random_uuid(),5,'{\"format\":\"gcode\"}'
            from group_row cross join generate_series(1,51)
            returning id,submission_id,position
         ), first_request as (
            select id,submission_id from requests order by position limit 1
         ), completed as (
            insert into reservations (id,request_id,printer_id,outcome,decided_at)
            select gen_random_uuid(),id,gen_random_uuid(),'accepted',now() from first_request
         ), active as (
            insert into reservations (id,request_id,printer_id)
            select gen_random_uuid(),id,gen_random_uuid() from first_request returning printer_id
         ), failed as (
            insert into reservations (id,request_id,printer_id,outcome,decided_at)
            select gen_random_uuid(),id,gen_random_uuid(),'failed',now() from first_request
         )
         select submission_id,id,printer_id from first_request cross join active",
    )
    .bind(Uuid::from(owner.profile))
    .bind(Uuid::from(owner.revision))
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn real_bundle_reads_only_the_production_database_and_current_host_grants() {
    let workshop = common::database().await;
    let production = test_support::postgres().await;
    let app = common::serve_with(
        &workshop,
        options(Store::connect(&production.url).await.unwrap()),
    )
    .await;
    let provider = common::test_provider().id;
    let author = common::session_cookie(&workshop.host_pool, provider).await;
    let viewer = common::admin_cookie(&workshop.host_pool, provider).await;
    let actor = submitter(&app, &author).await;
    let (submission, request, machine) = seed_queue(&production.pool, actor).await;
    let response = common::client()
        .get(format!("{}/api/production/queue", app.url))
        .header("Cookie", &viewer)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let page = response.json::<Vec<Value>>().await.unwrap();
    assert_eq!(page.len(), 50);
    assert_eq!(
        page[0],
        json!({
            "position":1,"submission_id":submission,"id":request,
            "plate_number":null,"priority":0,"assigned_printer":null,"access_hold":false,
            "requested":5,"claimed":1,"claimed_printers":[machine],"completed":1,
            "failed":1,"cancelled":0,"rejected":0,"remaining":4,"unclaimed":2,"needs_replacement":1
        })
    );

    sqlx::query("update profiles set suspended=true where id=$1")
        .bind(Uuid::from(actor.profile))
        .execute(&workshop.host_pool)
        .await
        .unwrap();
    let restarted = common::serve_with(
        &workshop,
        options(Store::connect(&production.url).await.unwrap()),
    )
    .await;
    let tail = common::client()
        .get(format!("{}/api/production/queue?after=50", restarted.url))
        .header("Cookie", &viewer)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Vec<Value>>()
        .await
        .unwrap();
    assert_eq!(tail.len(), 1);
    assert_eq!(tail[0]["position"], 51);
    assert_eq!(tail[0]["access_hold"], true);
}

#[tokio::test]
async fn no_anonymous_reads_writes_or_queue_registration_when_omitted() {
    let workshop = common::database().await;
    let production = test_support::postgres().await;
    let app = common::serve_with(
        &workshop,
        options(Store::connect(&production.url).await.unwrap()),
    )
    .await;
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

    sqlx::query("alter table plate_requests rename to unavailable")
        .execute(&production.pool)
        .await
        .unwrap();
    let unavailable = client
        .get(&queue)
        .header("Cookie", &admin)
        .send()
        .await
        .unwrap();
    assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);

    sqlx::query("alter table unavailable rename to plate_requests")
        .execute(&production.pool)
        .await
        .unwrap();
    let recovered = client
        .get(&queue)
        .header("Cookie", &admin)
        .send()
        .await
        .unwrap();
    assert_eq!(recovered.status(), StatusCode::OK);
    assert_eq!(recovered.json::<Value>().await.unwrap(), json!([]));

    sqlx::query("alter table profiles rename to unavailable")
        .execute(&workshop.host_pool)
        .await
        .unwrap();
    let unavailable = client
        .get(&queue)
        .header("Cookie", &admin)
        .send()
        .await
        .unwrap();
    assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);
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
    let production = test_support::postgres().await;
    let app = common::serve_with(
        &workshop,
        options(Store::connect(&production.url).await.unwrap()),
    )
    .await;
    let cookie = common::session_cookie(&workshop.host_pool, common::test_provider().id).await;
    let viewer = submitter(&app, &cookie).await;
    seed_queue(&production.pool, viewer).await;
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
