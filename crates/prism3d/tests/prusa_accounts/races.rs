use std::time::Duration;

use reqwest::StatusCode;
use serde_json::json;

use super::enrollment::draft;
use super::{Workshop, common, fake, new_connection, sealed};

#[tokio::test]
async fn pending_sign_in_and_saved_grant_survive_restarting_with_the_same_origin() {
    let db = common::database().await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let provider = common::test_provider();
    let id = provider.id;
    let prusa = fake::Prusa::default();
    let (addr, certificate) = prusa.listen().await;
    let app = common::serve_with(
        &db,
        common::Options {
            providers: vec![provider],
            ..Default::default()
        },
    )
    .await;
    let restart = |has_settings_key: bool| {
        let mut app = app.clone();
        let host_pool = db.host_pool.clone();
        let prusa = prusa.clone();
        app.state.prusa = prism3d::prusa::Connector::loopback(addr, certificate.clone());
        if !has_settings_key {
            app.state.settings_key = None;
        }
        async move {
            let server = common::serve_fake(app.router()).await;
            Workshop {
                url: format!("http://{server}{}", super::API),
                origin: app.state.public_url,
                provider: id,
                pool: app.state.pool,
                host_pool,
                cookies: Default::default(),
                prusa,
            }
        }
    };
    let first = restart(true).await;
    let pending = first.begin(ada, new_connection("Studio", "library")).await;
    let second = restart(true).await;
    second
        .callback(ada, &pending, ("code", "restart-code"), "connected")
        .await;
    let third = restart(true).await;
    let saved = third.only_account(ada).await;
    assert_eq!(saved.status, "connected");
    third
        .action(ada, "test", &saved, StatusCode::NO_CONTENT)
        .await;
    third.offer();
    let body = third.tested(ada, &saved, json!([draft("Studio XL")])).await;
    let response = third.post(ada, "enroll", body).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let after_restart = restart(true).await;
    assert_eq!(after_restart.fleet(ada).await[0]["name"], "Studio XL");
    assert_eq!(prusa.calls().registrations, 1);
    let without_key = restart(false).await;
    assert_eq!(without_key.only_account(ada).await.status, "unavailable");
    assert!(without_key.fleet(ada).await.is_empty());
    without_key
        .action(ada, "disconnect", &saved, StatusCode::NO_CONTENT)
        .await;
    assert!(third.status(ada).await.connections.is_empty());
}

async fn wait_for_exchange(prusa: &fake::Prusa) {
    tokio::time::timeout(Duration::from_secs(4), prusa.waiting.notified())
        .await
        .expect("Prusa received the authorization code");
}

#[tokio::test]
async fn simultaneous_callbacks_for_one_attempt_exchange_only_one_code() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let owner = common::add_profile(&db.host_pool, "Ada").await;
    let state = workshop
        .begin(owner, new_connection("Studio", "library"))
        .await;
    let (one, two) = tokio::join!(
        workshop.callback_response(owner, &state, ("code", "one")),
        workshop.callback_response(owner, &state, ("code", "two")),
    );
    let outcome = |response: reqwest::Response| {
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let origin = reqwest::Url::parse(&workshop.origin).unwrap();
        let redirect = origin
            .join(
                response.headers()[reqwest::header::LOCATION]
                    .to_str()
                    .unwrap(),
            )
            .unwrap();
        redirect
            .query_pairs()
            .find(|(key, _)| key == "prusa")
            .unwrap()
            .1
            .into_owned()
    };
    let results = [outcome(one), outcome(two)];
    let winner = match results.each_ref().map(String::as_str) {
        ["connected", "stale"] => "one",
        ["stale", "connected"] => "two",
        _ => panic!("unexpected callback outcomes {results:?}"),
    };
    assert_eq!(workshop.prusa.calls().exchanges, [winner]);
    assert_eq!(workshop.only_account(owner).await.name, "Studio");
}

#[tokio::test]
async fn cancelling_during_exchange_prevents_replacement_and_replay() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let saved = workshop.connect(ada, "Studio", "old-code").await;
    let state = workshop.begin(ada, saved.replacement("Lab")).await;
    let reply = ("code", "hold-exchange");
    let blocked = workshop.callback(ada, &state, reply, "stale");
    let cancel = async {
        wait_for_exchange(&workshop.prusa).await;
        workshop.callback(ada, &state, reply, "stale").await;
        let response = workshop.post(ada, "cancel", json!({"state":state})).await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        workshop.prusa.resume.notify_one();
    };
    tokio::join!(blocked, cancel);
    assert_eq!(workshop.only_account(ada).await, saved);
    assert_eq!(
        workshop.prusa.calls().exchanges,
        ["old-code", "hold-exchange"]
    );
}

#[tokio::test]
async fn starting_a_new_replacement_invalidates_an_exchange_already_in_flight() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let saved = workshop.connect(ada, "Studio", "old-code").await;
    let slow = workshop.begin(ada, saved.replacement("Late")).await;
    let blocked = workshop.callback(ada, &slow, ("code", "hold-exchange"), "stale");
    let supersede = async {
        wait_for_exchange(&workshop.prusa).await;
        let next = workshop.begin(ada, saved.replacement("Lab")).await;
        workshop.prusa.resume.notify_one();
        next
    };
    // The old callback must fail even before the replacement changes the revision.
    let (_, next) = tokio::join!(blocked, supersede);
    assert_eq!(workshop.only_account(ada).await, saved);
    workshop
        .callback(ada, &next, ("code", "new-code"), "connected")
        .await;
    let current = workshop.only_account(ada).await;
    assert_eq!(current.id, saved.id);
    assert_eq!(current.name, "Lab");
    assert_ne!(current.revision, saved.revision);
    let before = workshop.prusa.calls();
    let response = workshop
        .post(ada, "connect", saved.replacement("Stale"))
        .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    for action in ["test", "disconnect"] {
        workshop
            .action(ada, action, &saved, StatusCode::CONFLICT)
            .await;
    }
    assert_eq!(workshop.prusa.calls(), before);
    assert_eq!(workshop.only_account(ada).await, current);
    workshop
        .action(ada, "test", &current, StatusCode::NO_CONTENT)
        .await;
    assert_eq!(
        workshop.prusa.calls().verified.last().unwrap(),
        &format!("Bearer {}new-code", fake::PRIVATE)
    );
}

#[tokio::test]
async fn another_profiles_sign_in_does_not_supersede_a_blocked_exchange() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let grace = common::add_profile(&db.host_pool, "Grace").await;
    let saved = workshop.connect(ada, "Studio", "old-code").await;
    let state = workshop.begin(ada, saved.replacement("Lab")).await;
    let blocked = workshop.callback(ada, &state, ("code", "hold-exchange"), "connected");
    let independent = async {
        wait_for_exchange(&workshop.prusa).await;
        let own = workshop.connect(grace, "Lab", "hold-exchange.grace").await;
        workshop.prusa.resume.notify_one();
        own
    };
    let (_, own) = tokio::join!(blocked, independent);
    let current = workshop.only_account(ada).await;
    assert_eq!(current.id, saved.id);
    assert_ne!(current.revision, saved.revision);
    assert_eq!(current.name, "Lab");
    assert_eq!(workshop.only_account(grace).await, own);
}

#[tokio::test]
async fn a_rotation_survives_failed_discovery_and_the_next_check_uses_the_new_credential() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let grace = common::add_profile(&db.host_pool, "Grace").await;
    let saved = workshop.connect(ada, "Studio", "initial").await;
    let other = workshop.connect(grace, "Studio", "initial.grace").await;
    let untouched = sealed(&db.pool, other.id).await.unwrap();
    let test = |status| workshop.action(ada, "test", &saved, status);
    workshop.prusa.fail_next_check(StatusCode::UNAUTHORIZED);
    test(StatusCode::BAD_GATEWAY).await;
    workshop
        .prusa
        .fail_next_check(StatusCode::TOO_MANY_REQUESTS);
    test(StatusCode::TOO_MANY_REQUESTS).await;
    assert_eq!(workshop.only_account(ada).await, saved);
    let stored = sealed(&db.pool, saved.id).await.unwrap();
    assert!(!String::from_utf8_lossy(&stored).contains(fake::PRIVATE));
    test(StatusCode::NO_CONTENT).await;
    workshop.prusa.fail_next_check(StatusCode::UNAUTHORIZED);
    test(StatusCode::BAD_GATEWAY).await;
    test(StatusCode::NO_CONTENT).await;
    let calls = workshop.prusa.calls();
    assert_eq!(
        calls.renewals,
        ["refresh-initial", "rotated-initial"].map(|s| format!("{}{s}", fake::PRIVATE))
    );
    assert_eq!(
        calls.verified.last().unwrap(),
        &format!("Bearer {}renewed-initial", fake::PRIVATE)
    );
    assert_eq!(workshop.only_account(grace).await, other);
    assert_eq!(sealed(&db.pool, other.id).await.unwrap(), untouched);
}

#[tokio::test]
async fn swapping_sealed_grants_cannot_move_access_between_connections() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let first = workshop.connect(ada, "Studio", "studio-code").await;
    let second = workshop.connect(ada, "Lab", "lab-code").await;
    machines_query!(
        &db.pool,
        execute,
        "update prusa_accounts as a set sealed_grant = b.sealed_grant
         from prusa_accounts as b where a.id <> b.id",
    )
    .unwrap();
    let calls = workshop.prusa.calls();
    let accounts = workshop.status(ada).await.connections;
    assert_eq!(accounts.len(), 2);
    assert!(accounts.iter().all(|account| account.status == "expired"));
    for account in [&first, &second] {
        workshop
            .action(ada, "test", account, StatusCode::CONFLICT)
            .await;
    }
    assert_eq!(workshop.prusa.calls(), calls);
}

#[tokio::test]
async fn changing_only_the_owner_of_an_intact_sealed_record_cannot_transfer_access() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let grace = common::add_profile(&db.host_pool, "Grace").await;
    let saved = workshop.connect(ada, "Studio", "studio-code").await;
    let calls = workshop.prusa.calls();
    machines_query!(
        &db.pool,
        execute,
        "update prusa_accounts set profile_id = $1 where id = $2",
        grace,
        saved.id
    )
    .unwrap();
    assert!(workshop.status(ada).await.connections.is_empty());
    let moved = workshop.only_account(grace).await;
    assert_eq!(moved.id, saved.id);
    assert_eq!(moved.revision, saved.revision);
    assert_eq!(moved.status, "expired");
    workshop
        .action(grace, "test", &moved, StatusCode::CONFLICT)
        .await;
    assert_eq!(workshop.prusa.calls(), calls);
}

#[tokio::test]
async fn deadlines_and_superseded_cancellations_cannot_claim_a_new_attempt() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let stale = workshop
        .begin(ada, new_connection("Studio", "library"))
        .await;
    super::database::set_time(&db.pool, "prusa_sign_ins", "attempt_until", -1, None).await;
    workshop
        .callback(ada, &stale, ("code", "late"), "stale")
        .await;
    let next = workshop.begin(ada, new_connection("Lab", "printers")).await;
    let response = workshop.post(ada, "cancel", json!({"state":stale})).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let path = workshop
        .callback(ada, &next, ("code", "new-code"), "connected")
        .await;
    let saved = workshop.only_account(ada).await;
    assert_eq!(path, format!("/?prusa=connected&prusa_id={}", saved.id));
    assert_eq!(workshop.prusa.calls().exchanges, ["new-code"]);
}
