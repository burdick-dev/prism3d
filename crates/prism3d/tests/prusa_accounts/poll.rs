//! Only a visible owner's demand can initiate a due check. Backdate saved
//! observations in the fixture database rather than sleeping through intervals.

use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use printer_service::{database::Pool, query_pool};
use reqwest::{StatusCode, header};
use sea_query::{Expr, ExprTrait, Query};
use serde_json::{Value, json};
use uuid::Uuid;

use super::enrollment::{SERIAL, draft};
use super::{API, Account, Workshop, common, database, fake};

fn demand(account: &Account) -> Value {
    json!({"account_id":account.id, "revision":account.revision})
}

pub(super) async fn poll(w: &Workshop, owner: Uuid, account: &Account) -> StatusCode {
    let response = common::client()
        .post(format!("{}/poll", w.fleet_url()))
        .header(header::COOKIE, w.cookie(owner).await)
        .header(header::ORIGIN, &w.origin)
        .json(&demand(account))
        .send()
        .await
        .unwrap();
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let status = response.status();
    let body = response.text().await.unwrap();
    assert!(!body.contains(fake::PRIVATE));
    if status == StatusCode::NO_CONTENT {
        assert!(body.is_empty());
    }
    status
}

pub(super) async fn enroll(w: &Workshop, printers: Value) -> (Uuid, Account) {
    let owner = common::add_profile(&w.host_pool, "Ada").await;
    let account = w.connect(owner, "Home", "home").await;
    w.offer();
    w.prusa.detail("b", json!({"id":"b","online":true}));
    w.prusa.detail("c", json!({"id":"c","online":true}));
    let review = w.tested(owner, &account, printers).await;
    assert_eq!(
        w.post(owner, "enroll", review).await.status(),
        StatusCode::NO_CONTENT
    );
    (owner, account)
}

pub(super) async fn link(pool: &Pool) {
    let local = Query::select()
        .exprs([
            Expr::val(Uuid::new_v4()),
            Expr::val("Local"),
            Expr::val("prusalink"),
            Expr::val("http://127.0.0.1:9"),
            Expr::val("connected"),
            printer_service::database::now(pool.engine()),
            Expr::col("hardware"),
            Expr::val("standby"),
            Expr::val(24.0),
            Expr::val(json!({"bed_target":0})),
            Expr::val(23.0),
            Expr::val(json!([{"label":"T1","active":false,"temperature":23,"target":0}])),
        ])
        .from("prusa_printers")
        .and_where(Expr::col("provider_id").eq("a"))
        .take();
    let statement = Query::insert()
        .into_table("printers")
        .columns([
            "id",
            "name",
            "protocol",
            "address",
            "status",
            "seen_at",
            "prusa_hardware",
            "job_state",
            "bed_temp",
            "details",
            "nozzle_temp",
            "toolheads",
        ])
        .select_from(local)
        .unwrap()
        .take();
    query_pool!(pool, statement, query_with, execute).unwrap();
}

pub(super) async fn age(pool: &Pool) {
    database::set_time(pool, "prusa_printers", "checked_at", -3600, None).await;
}

async fn local_status(pool: &Pool, status: &str) {
    let statement = Query::update()
        .table("printers")
        .value("status", status)
        .value("seen_at", printer_service::database::now(pool.engine()))
        .take();
    query_pool!(pool, statement, query_with, execute).unwrap();
}

pub(super) async fn waiting(w: &Workshop) {
    tokio::time::timeout(Duration::from_secs(4), w.prusa.waiting.notified())
        .await
        .expect("fixture received the expected MCP call");
}

#[tokio::test]
async fn only_same_origin_owner_demand_for_the_current_grant_can_poll() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, mut account) = enroll(&w, json!([draft("A")])).await;
    let other = common::add_profile(&db.host_pool, "Bob").await;
    age(&db.pool).await;
    let before = w.prusa.calls();
    let body = demand(&account);
    let post = || common::client().post(format!("{}/poll", w.fleet_url()));
    let guest = post().header(header::ORIGIN, &w.origin).json(&body);
    assert_eq!(
        guest.send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let cookie = w.cookie(ada).await;
    let signed = || post().header(header::COOKIE, &cookie);
    let cross = signed().header(header::ORIGIN, "https://other.example");
    for request in [signed(), cross] {
        let result = request.json(&body).send().await.unwrap();
        assert_eq!(result.status(), StatusCode::FORBIDDEN);
    }
    for field in ["id", "profile_id", "printers", "force"] {
        let mut invalid = body.clone();
        invalid[field] = json!(true);
        let result = signed().header(header::ORIGIN, &w.origin).json(&invalid);
        assert_eq!(
            result.send().await.unwrap().status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(poll(&w, other, &account).await, StatusCode::CONFLICT);
    let revision = account.revision;
    account.revision = Uuid::new_v4();
    assert_eq!(poll(&w, ada, &account).await, StatusCode::CONFLICT);
    account.revision = revision;
    machines_query!(
        &db.pool,
        execute,
        "update prusa_printers set verified_revision = $1",
        Uuid::new_v4()
    )
    .unwrap();
    assert_eq!(poll(&w, ada, &account).await, StatusCode::NO_CONTENT);
    w.action(ada, "disconnect", &account, StatusCode::NO_CONTENT)
        .await;
    assert_eq!(poll(&w, ada, &account).await, StatusCode::CONFLICT);
    assert_eq!(w.prusa.calls(), before);
}

#[tokio::test]
async fn cadence_tracks_last_checked_state_and_manual_refresh_still_works() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, account) = enroll(&w, json!([draft("A")])).await;
    let saved = &w.fleet(ada).await[0];
    let before = w.prusa.calls();
    assert_eq!(poll(&w, ada, &account).await, StatusCode::NO_CONTENT);
    assert_eq!(w.prusa.calls(), before);
    assert_eq!(
        w.update(ada, "refresh", saved).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.prusa.calls().listed.len(), before.listed.len() + 1);
    for (online, state, seconds) in [
        (true, "Printing", 30),
        (true, "paused", 60),
        (true, "ATTENTION", 60),
        (true, "ERROR", 60),
        (true, "IDLE", 300),
        (true, "unknown", 300),
        (false, "printing", 600),
        (true, "OFFLINE", 600),
    ] {
        for (elapsed, calls) in [(seconds - 10, 0), (seconds, 1)] {
            let checked_at = database::shifted_time(&db.pool, -elapsed).await;
            let statement = Query::update()
                .table("prusa_printers")
                .value("online", online)
                .value("state", state)
                .value("checked_at", checked_at)
                .take();
            query_pool!(&db.pool, statement, query_with, execute).unwrap();
            let before = w.prusa.calls();
            assert_eq!(poll(&w, ada, &account).await, StatusCode::NO_CONTENT);
            assert_eq!(
                w.prusa.calls().details.len(),
                before.details.len() + calls,
                "{state}"
            );
        }
    }
}

async fn replicas(db: &common::Database) -> (Workshop, Workshop) {
    let prusa = fake::Prusa::default();
    let provider = common::test_provider();
    let id = provider.id;
    let app = common::serve_with(
        db,
        common::Options {
            providers: vec![provider],
            prusa: prusa.serve().await,
            ..Default::default()
        },
    )
    .await;
    let replica = common::serve_fake(app.router()).await;
    let workshop = |url: String| Workshop {
        url: format!("{url}{API}"),
        origin: app.state.public_url.clone(),
        provider: id,
        pool: app.state.pool.clone(),
        host_pool: db.host_pool.clone(),
        cookies: Default::default(),
        prusa: prusa.clone(),
    };
    (workshop(app.url), workshop(format!("http://{replica}")))
}

#[tokio::test]
async fn replicas_share_one_verified_batch_for_only_due_bindings() {
    let db = common::database().await;
    let (w, replica) = replicas(&db).await;
    let printers = json!([draft("A"), {"id":"b","name":"B"}, {"id":"c","name":"C"}]);
    let (ada, account) = enroll(&w, printers).await;
    database::set_time(
        &db.pool,
        "prusa_printers",
        "checked_at",
        -3600,
        Some(Expr::col("provider_id").is_in(["a", "b"])),
    )
    .await;
    w.prusa.detail(
        "a",
        json!({
            "id":"a","organization_id":42,"serial":SERIAL,"online":true,
            "state":"PRINTING","progress_percent":12.5,"job_id":fake::PRIVATE
        }),
    );
    w.prusa.detail("b", json!({"id":"b","online":false}));
    let before = w.prusa.calls();
    w.prusa.pause_next_listing();
    let another_viewer = async {
        waiting(&w).await;
        assert_eq!(poll(&replica, ada, &account).await, StatusCode::NO_CONTENT);
        w.prusa.resume.notify_one();
    };
    let (status, ()) = tokio::join!(poll(&w, ada, &account), another_viewer);
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(poll(&replica, ada, &account).await, StatusCode::NO_CONTENT);
    let after = w.prusa.calls();
    assert_eq!(after.verified.len(), before.verified.len() + 1);
    assert_eq!(after.listed.len(), before.listed.len() + 1);
    let details = &after.details[before.details.len()..];
    assert_eq!(details.len(), 2);
    assert!(details.contains(&json!({"printer_id":"a","organization_id":42})));
    assert!(details.contains(&json!({"printer_id":"b"})));
    let fleet = replica.fleet(ada).await;
    assert_eq!(fleet.len(), 3);
    let printer = |name: &str| fleet.iter().find(|p| p["name"] == name).unwrap();
    assert_eq!(printer("A")["telemetry"]["progress_percent"], 12.5);
    assert_eq!(printer("B")["online"], false);
    assert_eq!(printer("C")["online"], true);
}

#[tokio::test]
async fn local_health_prevents_checks_and_loss_allows_one_prompt_fallback() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, account) = enroll(&w, json!([draft("A")])).await;
    link(&db.pool).await;
    let before = w.prusa.calls();
    age(&db.pool).await;
    assert_eq!(poll(&w, ada, &account).await, StatusCode::NO_CONTENT);
    assert_eq!(w.prusa.calls(), before);
    database::set_time(&db.pool, "prusa_printers", "checked_at", -10, None).await;
    local_status(&db.pool, "unavailable").await;
    let lost = &w.fleet(ada).await[0];
    assert_eq!(lost["stale"], true);
    assert!(lost.get("supplement_due").is_none());
    for _ in 0..2 {
        assert_eq!(poll(&w, ada, &account).await, StatusCode::NO_CONTENT);
    }
    assert_eq!(w.prusa.calls().details.len(), before.details.len() + 1);

    age(&db.pool).await;
    w.prusa.pause_next_listing();
    let recover = async {
        waiting(&w).await;
        local_status(&db.pool, "connected").await;
        w.prusa.resume.notify_one();
    };
    let (status, ()) = tokio::join!(poll(&w, ada, &account), recover);
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(w.prusa.calls().details.len(), before.details.len() + 1);
}

#[tokio::test]
async fn a_newly_verified_detail_establishes_the_match_and_suspends_polling() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, account) = enroll(&w, json!([draft("A")])).await;
    link(&db.pool).await;
    machines_query!(
        &db.pool,
        execute,
        "update prusa_printers set hardware = null"
    )
    .unwrap();
    age(&db.pool).await;
    assert!(w.fleet(ada).await[0].get("supplement_due").is_none());
    let before = w.prusa.calls();
    assert_eq!(poll(&w, ada, &account).await, StatusCode::NO_CONTENT);
    assert!(w.fleet(ada).await[0]["local_id"].is_string());
    age(&db.pool).await;
    assert_eq!(poll(&w, ada, &account).await, StatusCode::NO_CONTENT);
    assert_eq!(w.prusa.calls().details.len(), before.details.len() + 1);
}

#[tokio::test]
async fn replacement_does_not_transfer_another_identitys_cooldown() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, account) = enroll(&w, json!([draft("A")])).await;
    let deadline = database::shifted_time(&db.pool, 86_400).await;
    let statement = Query::update()
        .table("prusa_accounts")
        .value("poll_retry_at", deadline)
        .value("poll_failures", 3)
        .take();
    query_pool!(&db.pool, statement, query_with, execute).unwrap();
    let state = w.begin(ada, account.replacement("Other")).await;
    w.callback(ada, &state, ("code", "different"), "connected")
        .await;
    let reset: bool = machines_query!(
        &db.pool,
        query_scalar,
        fetch_one,
        "select poll_retry_at is null and poll_failures = 0 from prusa_accounts",
    )
    .unwrap();
    assert!(reset);
}

#[tokio::test]
async fn provider_failure_and_throttle_back_off_without_freshening_data() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, account) = enroll(&w, json!([draft("A")])).await;
    age(&db.pool).await;
    let before = w.fleet(ada).await;
    for (status, seconds) in [
        (StatusCode::BAD_GATEWAY, 60),
        (StatusCode::TOO_MANY_REQUESTS, 600),
    ] {
        if status == StatusCode::TOO_MANY_REQUESTS {
            w.prusa.reject_detail(status);
        } else {
            w.prusa.reject_listing(status);
        }
        assert_eq!(poll(&w, ada, &account).await, status);
        let deadline: DateTime<Utc> = machines_query!(
            &db.pool,
            query_scalar,
            fetch_one,
            "select poll_retry_at from prusa_accounts"
        )
        .unwrap();
        assert!(deadline - database::now(&db.pool).await > TimeDelta::seconds(seconds - 10));
        let calls = w.prusa.calls();
        assert_eq!(poll(&w, ada, &account).await, StatusCode::NO_CONTENT);
        assert_eq!(w.prusa.calls(), calls);
        assert_eq!(w.fleet(ada).await, before);
        database::set_time(&db.pool, "prusa_accounts", "poll_retry_at", -1, None).await;
    }
    assert_eq!(poll(&w, ada, &account).await, StatusCode::NO_CONTENT);
    assert_ne!(w.fleet(ada).await, before);
    let reset: bool = machines_query!(
        &db.pool,
        query_scalar,
        fetch_one,
        "select poll_retry_at is null and poll_failures = 0 from prusa_accounts",
    )
    .unwrap();
    assert!(reset);
}

#[tokio::test]
async fn invalid_details_delay_only_the_failed_binding_and_remaps_skip_detail() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, account) = enroll(&w, json!([draft("A"), {"id":"b","name":"B"}])).await;
    age(&db.pool).await;
    w.prusa
        .detail("a", json!({"id":"a","organization_id":42,"online":true}));
    w.prusa.detail("b", json!({"id":"b","online":false}));
    assert_eq!(poll(&w, ada, &account).await, StatusCode::NO_CONTENT);
    let after = w.prusa.calls();
    assert_eq!(poll(&w, ada, &account).await, StatusCode::NO_CONTENT);
    assert_eq!(w.prusa.calls(), after);
    let fleet = w.fleet(ada).await;
    assert_eq!(fleet[0]["name"], "B");
    assert_eq!(fleet[0]["online"], false);
    assert_eq!(fleet[1]["state"], "IDLE");
    machines_query!(
        &db.pool,
        execute,
        "update prusa_printers set poll_retry_at = null"
    )
    .unwrap();
    w.prusa.offer_printers(json!({"structuredContent":{"items":[
        {"id":"a","name":"Other","organization_id":42,"serial":"CZPX0422X003XC01235"},
        {"id":"b","name":"B"}
    ]}}));
    assert_eq!(poll(&w, ada, &account).await, StatusCode::NO_CONTENT);
    assert_eq!(w.prusa.calls().details, after.details);
    assert_eq!(w.fleet(ada).await, [fleet[0].clone()]);
}

#[tokio::test]
async fn disconnect_during_listing_stops_details_and_never_restores_a_binding() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, account) = enroll(&w, json!([draft("A")])).await;
    age(&db.pool).await;
    let before = w.prusa.calls();
    w.prusa.pause_next_listing();
    let disconnect = async {
        waiting(&w).await;
        w.action(ada, "disconnect", &account, StatusCode::NO_CONTENT)
            .await;
        w.prusa.resume.notify_one();
    };
    let (status, ()) = tokio::join!(poll(&w, ada, &account), disconnect);
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(w.prusa.calls().details, before.details);
    assert!(w.fleet(ada).await.is_empty());
}
