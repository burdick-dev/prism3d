use super::*;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time::{advance, pause, resume, sleep, timeout};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

#[tokio::test]
async fn stale_removal_cannot_delete_a_connection_rotated_while_waiting_for_the_row() {
    let (db, app) = common::serve_with_database().await;
    let ha = home_assistant().await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    save_connection(&http, &settings, &ha, TOKEN).await;
    let displayed = read_json(&http, &settings).await;
    let mut replacement = db.pool.begin().await.unwrap();
    let blocker = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *replacement)
        .await
        .unwrap();
    let revision: Uuid = sqlx::query_scalar(
        "update home_assistant_connection set access_token = $1, revision = default returning revision",
    )
    .bind(ROTATED_TOKEN)
    .fetch_one(&mut *replacement)
    .await
    .unwrap();

    let removal = remove_displayed(&http, &settings, &displayed);
    tokio::pin!(removal);
    tokio::select! {
        () = wait_for_pg_waiter(&db.pool, Some(blocker)) => {}
        result = &mut removal => panic!("removal must wait for the row lock: {result:?}"),
    }
    replacement.commit().await.unwrap();
    assert_connection_changed(removal.await).await;
    let current = read_json(&http, &settings).await;
    assert_eq!(current["url"], ha);
    assert_eq!(current["revision"], json!(revision));
}

async fn remove_displayed(http: &Client, settings: &str, displayed: &Value) -> Response {
    http.delete(settings)
        .query(&[("revision", displayed["revision"].as_str().unwrap())])
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn removal_rejects_missing_empty_malformed_and_nil_revisions() {
    let (_db, app) = common::serve_with_database().await;
    let ha = home_assistant().await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    save_connection(&http, &settings, &ha, TOKEN).await;
    let before = read_json(&http, &settings).await;
    for query in [
        "",
        "?revision=",
        "?revision=bad",
        "?revision=00000000-0000-0000-0000-000000000000",
    ] {
        let response = http
            .delete(format!("{settings}{query}"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(read_json(&http, &settings).await, before);
    }
}

#[tokio::test]
async fn failed_drafts_leave_the_saved_status_but_failed_saved_tests_replace_it() {
    let (_db, app) = common::serve_with_database().await;
    let ha = start_home_assistant().await;
    let settings = format!("{}{SETTINGS}", app.url);
    let test = format!("{settings}/test");
    let http = common::client();
    save_connection(&http, &settings, &ha.url, TOKEN).await;
    let connected = read_json(&http, &settings).await;
    assert_eq!(connected["status"]["state"], "connected");
    timestamp(&connected["status"]["checked_at"]);
    let bad = json!({"url": ha.url, "token": "wrong"});
    for response in [
        http.post(&test).json(&bad).send().await.unwrap(),
        http.put(&settings).json(&bad).send().await.unwrap(),
    ] {
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(read_json(&http, &settings).await, connected);

    let saved = json!({"url": ha.url});
    let (_requested, reply) = ha.auth_pause.arm();
    reply.send(AuthReply::Reject).unwrap();
    let rejected_save = http.put(&settings).json(&saved).send().await.unwrap();
    assert_eq!(rejected_save.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read_json(&http, &settings).await, connected);

    let (_requested, reply) = ha.auth_pause.arm();
    reply.send(AuthReply::Reject).unwrap();
    let rejected = http.post(&test).json(&saved).send().await.unwrap();
    assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let failed = read_json(&http, &settings).await;
    assert_eq!(failed["url"], ha.url);
    assert_eq!(failed["token_saved"], true);
    assert_eq!(failed["status"]["state"], "not_connected");
    assert!(
        timestamp(&failed["status"]["checked_at"]) >= timestamp(&connected["status"]["checked_at"])
    );
    assert_eq!(
        failed["status"]["reason"],
        "Home Assistant rejected the access token."
    );
    // Every field is accounted for above, so the settings have nowhere to carry the token.
    assert_eq!(
        fields(&failed),
        ["revision", "status", "token_saved", "url"]
    );
    Uuid::parse_str(failed["revision"].as_str().unwrap()).expect("the revision is an id");
    assert_only_status_fields(&failed["status"]);

    assert_eq!(
        http.post(test).json(&saved).send().await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        read_json(&http, &settings).await["status"]["state"],
        "connected"
    );
}

#[tokio::test]
async fn removing_a_saved_connection_requires_detaching_power_first() {
    let workshop = PowerWorkshop::start().await;
    workshop.bind_meter().await;
    let settings = format!("{}{SETTINGS}", workshop.app.url);
    let before = read_json(&workshop.http, &settings).await;
    let remove = || remove_displayed(&workshop.http, &settings, &before);
    let refused = remove().await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);
    assert_eq!(
        refused.json::<Value>().await.unwrap(),
        json!({"error": "Remove printer power bindings before changing or removing the Home Assistant connection."})
    );
    assert_eq!(read_json(&workshop.http, &settings).await, before);
    assert_eq!(
        workshop.readings().await["readings"][0]["power"]["state"],
        "0"
    );

    let current = workshop.bindings().await["bindings"][0].clone();
    assert_eq!(
        workshop
            .detach(&workshop.binding(workshop.printer), &current)
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(remove().await.status(), StatusCode::NO_CONTENT);
    assert_connection_changed(remove().await).await;
    assert_eq!(
        read_json(&workshop.http, &settings).await,
        json!({"url": null, "token_saved": false})
    );
}

#[tokio::test]
async fn removing_a_saved_connection_keeps_place_climate_bindings() {
    let db = common::database().await;
    // Use the owning service's migration rather than a test-only schema.
    sqlx::raw_sql(include_str!(
        "../../../filament-service/migrations/0008_place_climate.sql"
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    let app = common::serve(&db.pool).await;
    let ha = home_assistant().await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    save_connection(&http, &settings, &ha, TOKEN).await;
    sqlx::raw_sql(
        "insert into places (id, name, kind) values ('6b923e9d-1e89-463c-bcea-45ce6bda376a', 'Shelf', 'shelf');
         insert into place_climate_bindings (place_id, revision, device_id, device_name, source, source_id, humidity)
         select '6b923e9d-1e89-463c-bcea-45ce6bda376a', gen_random_uuid(), 'meter', 'Meter', url, source_id, 'sensor.humidity'
         from home_assistant_source",
    ).execute(&db.pool).await.unwrap();
    let before = read_json(&http, &settings).await;
    let result = remove_displayed(&http, &settings, &before).await;
    assert_eq!(result.status(), StatusCode::CONFLICT);
    assert_eq!(
        result.json::<Value>().await.unwrap(),
        json!({"error": "Remove place climate sensor bindings before removing the Home Assistant connection."})
    );
    assert_eq!(read_json(&http, &settings).await, before);
    let bindings: i64 = sqlx::query_scalar("select count(*) from place_climate_bindings")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(bindings, 1);
}

#[tokio::test(flavor = "current_thread")]
async fn a_failed_connection_write_preserves_the_saved_connection_and_redacts_the_database_error() {
    let (db, app) = common::serve_with_database().await;
    let ha = home_assistant().await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    save_connection(&http, &settings, &ha, TOKEN).await;
    let before = read_json(&http, &settings).await;
    // Reject the longer replacement token; PostgreSQL includes the rejected row in the error detail.
    sqlx::query(
        "alter table home_assistant_connection add constraint test_token_length_limit
         check (length(access_token) <= 30)",
    )
    .execute(&db.pool)
    .await
    .expect("install the fixture constraint that rejects the longer replacement token");

    let log = ErrorLog::default();
    let subscriber = tracing_subscriber::registry().with(log.clone());
    // The test and the app's spawned save run on this current-thread runtime.
    let response = {
        let _subscriber = tracing::subscriber::set_default(subscriber);
        http.put(&settings)
            .json(&json!({"url": ha, "token": ROTATED_TOKEN}))
            .send()
            .await
            .expect("submit the replacement connection")
    };
    assert_empty_internal_error(response).await;
    let logged = log.0.lock().unwrap().clone();
    // One error is logged, and all it tells of the database's answer is the check-violation code.
    let [event] = &logged[..] else {
        panic!("expected one logged error, found {logged:?}");
    };
    assert_eq!(fields_of(event), ["error", "message"]);
    assert_eq!(event["error"], "23514");
    for told in event.values() {
        assert!(!told.contains("test_token_length_limit")); // allow-text-assert: the constraint is absent
        assert!(!told.contains(ROTATED_TOKEN));
    }
    assert_eq!(read_json(&http, &settings).await, before);
}

type LoggedFields = std::collections::BTreeMap<&'static str, String>;

fn fields_of(event: &LoggedFields) -> Vec<&'static str> {
    event.keys().copied().collect()
}

/// Keeps the fields of every error logged, each as the text the log would show.
#[derive(Clone, Default)]
struct ErrorLog(Arc<Mutex<Vec<LoggedFields>>>);

impl<S: tracing::Subscriber> Layer<S> for ErrorLog {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        if *event.metadata().level() != tracing::Level::ERROR {
            return;
        }
        let mut fields = LoggedFields::new();
        event.record(
            &mut |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
                fields.insert(field.name(), format!("{value:?}"));
            },
        );
        self.0.lock().unwrap().push(fields);
    }
}

#[tokio::test]
async fn connection_save_returns_an_internal_error_if_the_pool_closes_during_validation() {
    let (db, app) = common::serve_with_database().await;
    let mut remote = MonitorRemote::start().await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    let request = http
        .put(&settings)
        .json(&json!({"url": remote.url, "token": TOKEN}))
        .send();
    let ((), response) = tokio::join!(
        async {
            let mut socket = remote.connect().await;
            remote.authenticate(&mut socket, TOKEN, true).await;
            let id = ping(&mut socket).await;
            // Admission and the settings read have finished; lose storage before the write.
            db.pool.close().await;
            assert!(send(&mut socket, json!({"type": "pong", "id": id})).await);
        },
        request,
    );
    assert_empty_internal_error(response.expect("save after losing database access")).await;
}

async fn assert_empty_internal_error(response: Response) {
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(response.bytes().await.unwrap().is_empty());
}

/// The names of an object's fields, in order of name.
fn fields(object: &Value) -> Vec<&str> {
    let object = object.as_object().expect("a JSON object");
    let mut names: Vec<_> = object.keys().map(String::as_str).collect();
    names.sort_unstable();
    names
}

/// A status tells its state, its reason and when it was checked. Tests compare the state and the
/// reason, so a status with only these fields has nowhere to carry a token or a provider's text.
fn assert_only_status_fields(status: &Value) {
    assert_eq!(fields(status), ["checked_at", "reason", "state"]);
    timestamp(&status["checked_at"]);
}

fn timestamp(value: &Value) -> sqlx::types::chrono::DateTime<sqlx::types::chrono::FixedOffset> {
    sqlx::types::chrono::DateTime::parse_from_rfc3339(value.as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn a_slow_saved_test_cannot_stop_a_newer_saved_test_monitor() {
    assert_stale_recheck(
        reqwest::Method::POST,
        AuthReply::Reject,
        reqwest::Method::POST,
    )
    .await;
}

#[tokio::test]
async fn a_slow_saved_test_cannot_stop_a_newer_tokenless_save_monitor() {
    assert_stale_recheck(
        reqwest::Method::POST,
        AuthReply::Reject,
        reqwest::Method::PUT,
    )
    .await;
}

#[tokio::test]
async fn a_slow_tokenless_save_cannot_replace_a_newer_saved_test_monitor() {
    assert_stale_recheck(
        reqwest::Method::PUT,
        AuthReply::Accept,
        reqwest::Method::POST,
    )
    .await;
}

async fn assert_stale_recheck(older: reqwest::Method, reply: AuthReply, newer: reqwest::Method) {
    let (_db, app) = common::serve_with_database().await;
    let ha = start_home_assistant().await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    save_connection(&http, &settings, &ha.url, TOKEN).await;

    let recheck = |method| {
        let endpoint = if method == reqwest::Method::POST {
            format!("{settings}/test")
        } else {
            settings.clone()
        };
        http.request(method, endpoint).json(&json!({"url": ha.url}))
    };
    let (requested, resume) = ha.auth_pause.arm();
    let pending = recheck(older).send();
    tokio::pin!(pending);
    tokio::select! {
        signal = requested => signal.unwrap(),
        result = &mut pending => panic!("older recheck completed before authentication: {result:?}"),
    }
    assert!(recheck(newer).send().await.unwrap().status().is_success());
    let current = read_json(&http, &settings).await;
    resume.send(reply).unwrap();
    assert_connection_changed(pending.await.unwrap()).await;
    assert_eq!(read_json(&http, &settings).await, current);
}

async fn revoke_during_auth(
    pool: &sqlx::PgPool,
    (requested, resume): (oneshot::Receiver<()>, oneshot::Sender<AuthReply>),
) {
    timeout(Duration::from_secs(3), requested)
        .await
        .unwrap()
        .unwrap();
    sqlx::query("update profiles set access_version=access_version+1")
        .execute(pool)
        .await
        .unwrap();
    resume.send(AuthReply::Accept).unwrap();
}

#[tokio::test]
async fn revocation_during_authentication_prevents_saving_the_connection() {
    let (db, app) = common::serve_with_database().await;
    let ha = start_home_assistant().await;
    let revoke = revoke_during_auth(&db.pool, ha.auth_pause.arm());
    let save = common::client()
        .put(format!("{}{SETTINGS}", app.url))
        .json(&json!({"url": ha.url, "token": TOKEN}))
        .send();
    let (response, ()) = tokio::join!(save, revoke);
    assert_eq!(response.unwrap().status(), StatusCode::FORBIDDEN);
    let count: i64 = sqlx::query_scalar("select count(*) from home_assistant_connection")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn revocation_during_discovery_prevents_saving_a_power_binding() {
    let workshop = PowerWorkshop::start().await;
    let revoke = revoke_during_auth(&workshop.db.pool, workshop.ha.auth_pause.arm());
    let url = workshop.binding(workshop.printer);
    let save = workshop.put(&url, "meter", json!({"power":"sensor.watts"}));
    let (response, ()) = tokio::join!(save, revoke);
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let count: i64 = sqlx::query_scalar("select count(*) from printer_power_bindings")
        .fetch_one(&workshop.db.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn an_old_first_save_cannot_recreate_a_connection_after_a_save_and_remove() {
    let (_db, app) = common::serve_with_database().await;
    let slow = start_home_assistant().await;
    let fast = home_assistant().await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    let (requested, resume) = slow.auth_pause.arm();
    let pending = http
        .put(&settings)
        .json(&json!({"url": slow.url, "token": TOKEN}))
        .send();
    tokio::pin!(pending);
    tokio::select! {
        signal = requested => signal.unwrap(),
        result = &mut pending => panic!("first save completed before authentication: {result:?}"),
    }
    save_connection(&http, &settings, &fast, ROTATED_TOKEN).await;
    let displayed = read_json(&http, &settings).await;
    assert_eq!(
        remove_displayed(&http, &settings, &displayed)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    resume.send(AuthReply::Accept).unwrap();
    assert_connection_changed(pending.await.unwrap()).await;
    assert_eq!(
        read_json(&http, &settings).await,
        json!({"url": null, "token_saved": false})
    );
}

#[tokio::test]
async fn a_transient_manual_test_reports_the_error_and_keeps_periodic_checks_running() {
    let mut remote = MonitorRemote::start().await;
    let (_db, app) = remote.serve_with_saved_token().await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    let connected = remote.establish_connection(&http, &settings).await;

    let result = remote
        .fail_manual_check(http.post(format!("{settings}/test")))
        .await;
    assert_eq!(result.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        result.json::<Value>().await.unwrap(),
        json!({"error": "Home Assistant could not be reached."})
    );
    assert_eq!(read_json(&http, &settings).await["status"], connected);

    advance_clock(Duration::from_secs(31)).await;
    let mut periodic = remote.connect().await;
    remote.authenticate(&mut periodic, TOKEN, true).await;
    respond_to_ping(&mut periodic).await;
    wait_for_close(&mut periodic).await;
}

#[tokio::test]
async fn a_rejected_manual_test_immediately_stops_periodic_checks() {
    let mut remote = MonitorRemote::start().await;
    let (_db, app) = remote.serve_with_saved_token().await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    remote.establish_connection(&http, &settings).await;

    let request = http
        .post(format!("{settings}/test"))
        .json(&json!({"url": remote.url}))
        .send();
    let ((), result) = tokio::join!(
        async {
            let mut rejected = remote.connect().await;
            remote.authenticate(&mut rejected, TOKEN, false).await;
            wait_for_close(&mut rejected).await;
        },
        request,
    );
    assert_eq!(result.unwrap().status(), StatusCode::UNPROCESSABLE_ENTITY);
    let failed = read_json(&http, &settings).await["status"].clone();
    assert_eq!(failed["state"], "not_connected");
    assert_eq!(
        failed["reason"],
        "Home Assistant rejected the access token."
    );

    advance_clock(Duration::from_secs(120)).await;
    assert_eq!(read_json(&http, &settings).await["status"], failed);
    assert!(
        remote.incoming.try_recv().is_err(),
        "do not retry rejected tokens"
    );
}

#[tokio::test]
async fn a_transient_try_now_failure_does_not_stop_the_disconnected_monitor() {
    let mut remote = MonitorRemote::start().await;
    let (_db, app) = remote.serve_with_saved_token().await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    remote.establish_connection(&http, &settings).await;

    close_next_check(&mut remote, 31).await;
    close_next_check(&mut remote, 6).await;
    let outage = wait_for_state(&http, &settings, "disconnected").await;
    let result = remote
        .fail_manual_check(http.post(format!("{settings}/test")))
        .await;
    assert_eq!(result.status(), StatusCode::SERVICE_UNAVAILABLE);
    let still_disconnected = wait_for_state(&http, &settings, "disconnected").await;
    assert_eq!(
        still_disconnected["disconnected_at"],
        outage["disconnected_at"]
    );

    advance_clock(Duration::from_secs(11)).await;
    let mut retry = remote.connect().await;
    remote.authenticate(&mut retry, TOKEN, true).await;
    respond_to_ping(&mut retry).await;
    wait_for_state(&http, &settings, "connected").await;
}

#[tokio::test]
async fn checks_close_each_socket_and_retry_without_flapping_after_one_miss() {
    let mut remote = MonitorRemote::start().await;
    let (_db, app) = remote.serve_with_saved_token().await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    let mut socket = remote.connect().await;
    remote.authenticate(&mut socket, TOKEN, true).await;

    let id = ping(&mut socket).await;
    assert_websocket_ping_is_answered(&mut socket).await;
    assert!(send(&mut socket, json!({"type": "pong", "id": id + 1})).await);
    for _ in 0..3 {
        assert_eq!(
            read_json(&http, &settings).await["status"]["state"],
            "checking"
        );
    }
    assert!(
        remote.incoming.try_recv().is_err(),
        "GET must not open a socket"
    );
    assert!(send(&mut socket, json!({"type": "pong", "id": id})).await);
    let connected = wait_for_state(&http, &settings, "connected").await;
    wait_for_close(&mut socket).await;
    assert!(remote.incoming.try_recv().is_err(), "no idle socket");

    close_next_check(&mut remote, 31).await;
    assert_eq!(read_json(&http, &settings).await["status"], connected);

    advance_clock(Duration::from_secs(6)).await;
    let mut missed = remote.connect().await;
    remote.authenticate(&mut missed, TOKEN, true).await;
    ping(&mut missed).await;
    // A transport-layer pong does not satisfy the application heartbeat.
    missed
        .send(Message::Pong(Default::default()))
        .await
        .unwrap();
    advance_clock(Duration::from_secs(6)).await;
    wait_for_close(&mut missed).await;

    let disconnected = wait_for_state(&http, &settings, "disconnected").await;
    timestamp(&disconnected["disconnected_at"]);
    timestamp(&disconnected["checked_at"]);
    assert_eq!(
        disconnected["reason"],
        "Home Assistant did not answer the heartbeat."
    );
    assert!(
        remote.incoming.try_recv().is_err(),
        "reconnect must back off"
    );

    advance_clock(Duration::from_secs(11)).await;
    let mut retry = remote.connect().await;
    remote.authenticate(&mut retry, TOKEN, true).await;
    respond_to_ping(&mut retry).await;
    let recovered = wait_for_state(&http, &settings, "connected").await;
    assert!(recovered.get("disconnected_at").is_none());
    wait_for_close(&mut retry).await;

    close_next_check(&mut remote, 31).await;
    assert_eq!(read_json(&http, &settings).await["status"], recovered);
}

async fn assert_websocket_ping_is_answered(socket: &mut WebSocket) {
    let payload = b"transport ping".to_vec();
    socket
        .send(Message::Ping(payload.clone().into()))
        .await
        .unwrap();
    let frame = timeout(Duration::from_secs(2), socket.recv())
        .await
        .expect("the transport pong must arrive without a JSON heartbeat response");
    assert!(matches!(frame, Some(Ok(Message::Pong(data))) if data.as_ref() == payload));
}

#[tokio::test]
async fn connection_test_distinguishes_revoked_auth_from_an_unexpected_heartbeat_reply() {
    let (_db, app) = common::serve_with_database().await;
    let mut remote = MonitorRemote::start().await;
    let http = common::client();
    let url = format!("{}{SETTINGS}/test", app.url);

    for (kind, status, reason) in [
        (
            "auth_invalid",
            StatusCode::UNPROCESSABLE_ENTITY,
            "Home Assistant rejected the access token.",
        ),
        (
            "result",
            StatusCode::SERVICE_UNAVAILABLE,
            "Home Assistant could not provide the requested data.",
        ),
    ] {
        let request = http
            .post(&url)
            .json(&json!({"url": remote.url, "token": TOKEN}));
        let ((), response) = tokio::join!(
            async {
                let mut socket = remote.connect().await;
                remote.authenticate(&mut socket, TOKEN, true).await;
                let id = ping(&mut socket).await;
                let reply = if kind == "auth_invalid" {
                    json!({"type": kind, "message": TOKEN})
                } else {
                    json!({"type": kind, "id": id})
                };
                assert!(send(&mut socket, reply).await);
                wait_for_close(&mut socket).await;
            },
            request.send(),
        );
        let response = response.expect("check the response to the fixture heartbeat");
        assert_eq!(response.status(), status, "{kind}");
        assert_eq!(
            response.json::<Value>().await.unwrap(),
            json!({"error": reason})
        );
    }
}

#[tokio::test]
async fn connection_test_reports_temporary_http_upgrade_failures_as_unreachable() {
    let (_db, app) = common::serve_with_database().await;
    let http = common::client();
    let test = format!("{}{SETTINGS}/test", app.url);

    for status in [
        StatusCode::REQUEST_TIMEOUT,
        StatusCode::TOO_MANY_REQUESTS,
        StatusCode::BAD_GATEWAY,
    ] {
        let router = Router::new().route(
            "/api/websocket",
            get(move || async move { (status, TOKEN) }),
        );
        let url = format!("http://{}", common::serve_fake(router).await);
        let response = http
            .post(&test)
            .json(&json!({"url": url, "token": TOKEN}))
            .send()
            .await
            .unwrap();
        assert_unreachable(response, status.as_str()).await;
    }
}

#[tokio::test]
async fn connection_test_reports_missing_upgrade_replies_as_unreachable() {
    let (_db, app) = common::serve_with_database().await;
    let http = common::client();
    let test = format!("{}{SETTINGS}/test", app.url);
    let request_for = |address| {
        http.post(&test)
            .json(&json!({"url": format!("http://{address}"), "token": TOKEN}))
            .timeout(Duration::from_secs(5))
            .send()
    };

    let unused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let unused_address = unused.local_addr().unwrap();
    drop(unused);
    let response = request_for(unused_address).await.unwrap();
    assert_unreachable(response, "TCP connect error").await;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ((), response) = tokio::join!(
        close_without_upgrade_reply(&listener),
        request_for(listener.local_addr().unwrap()),
    );
    assert_unreachable(response.unwrap(), "EOF during upgrade").await;
}

async fn close_without_upgrade_reply(listener: &TcpListener) {
    timeout(Duration::from_secs(2), async {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut reader = BufReader::new(tcp);
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        assert_eq!(line, "GET /api/websocket HTTP/1.1\r\n");
        // Drain the headers so the peer sees EOF rather than a TCP reset.
        loop {
            line.clear();
            assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
            if line == "\r\n" {
                break;
            }
        }
    })
    .await
    .expect("receive the WebSocket upgrade before closing");
}

async fn assert_unreachable(response: Response, case: &str) {
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE, "{case}");
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"error": "Home Assistant could not be reached."}),
        "{case}"
    );
}

#[tokio::test]
async fn a_rejected_startup_monitor_waits_for_an_explicit_saved_test() {
    let mut remote = MonitorRemote::start().await;
    let (_db, app) = remote.serve_with_saved_token().await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    let mut socket = remote.connect().await;
    remote.authenticate(&mut socket, TOKEN, false).await;
    let failed = wait_for_state(&http, &settings, "not_connected").await;
    assert_eq!(
        failed["reason"],
        "Home Assistant rejected the access token."
    );
    assert_only_status_fields(&failed);
    advance_clock(Duration::from_secs(120)).await;
    assert_eq!(read_json(&http, &settings).await["status"], failed);
    assert!(
        remote.incoming.try_recv().is_err(),
        "do not retry rejected tokens"
    );
}

#[tokio::test]
async fn a_refused_upgrade_is_terminal_and_provider_text_does_not_escape() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let handler_attempts = attempts.clone();
    let router = Router::new().route(
        "/api/websocket",
        get(move || async move {
            handler_attempts.fetch_add(1, Ordering::Relaxed);
            (StatusCode::FORBIDDEN, TOKEN)
        }),
    );
    let url = format!("http://{}", common::serve_fake(router).await);
    let (_db, app) = serve_with_saved_token(&url).await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    let failed = wait_for_state(&http, &settings, "not_connected").await;
    assert_eq!(
        failed["reason"],
        "Home Assistant refused the WebSocket connection."
    );
    assert_only_status_fields(&failed);

    advance_clock(Duration::from_secs(120)).await;
    assert_eq!(read_json(&http, &settings).await["status"], failed);
    assert_eq!(attempts.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn replacing_or_removing_a_connection_cancels_an_in_flight_check() {
    let mut old = MonitorRemote::start().await;
    let (_db, app) = old.serve_with_saved_token().await;
    let settings = format!("{}{SETTINGS}", app.url);
    let http = common::client();
    let mut old_socket = old.connect().await;
    old.authenticate(&mut old_socket, TOKEN, true).await;
    respond_to_ping(&mut old_socket).await;
    wait_for_state(&http, &settings, "connected").await;
    wait_for_close(&mut old_socket).await;

    advance_clock(Duration::from_secs(31)).await;
    let mut old_probe = old.connect().await;
    old.authenticate(&mut old_probe, TOKEN, true).await;
    ping(&mut old_probe).await;

    let mut new = MonitorRemote::start().await;
    let new_settings = settings.clone();
    let new_url = new.url.clone();
    let save = tokio::spawn(async move {
        save_connection(&common::client(), &new_settings, &new_url, ROTATED_TOKEN).await;
    });
    let mut new_socket = new.connect().await;
    new.authenticate(&mut new_socket, ROTATED_TOKEN, true).await;
    respond_to_ping(&mut new_socket).await;
    save.await.unwrap();
    wait_for_close(&mut old_probe).await;
    wait_for_close(&mut new_socket).await;
    let displayed = read_json(&http, &settings).await;
    assert_eq!(displayed["url"], new.url);

    advance_clock(Duration::from_secs(31)).await;
    let mut new_probe = new.connect().await;
    new.authenticate(&mut new_probe, ROTATED_TOKEN, true).await;
    ping(&mut new_probe).await;
    assert_eq!(
        remove_displayed(&http, &settings, &displayed)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    wait_for_close(&mut new_probe).await;
    assert_eq!(
        read_json(&http, &settings).await,
        json!({"url": null, "token_saved": false})
    );

    advance_clock(Duration::from_secs(120)).await;
    assert!(old.incoming.try_recv().is_err());
    assert!(new.incoming.try_recv().is_err());
}

async fn close_next_check(remote: &mut MonitorRemote, after_seconds: u64) {
    advance_clock(Duration::from_secs(after_seconds)).await;
    let mut socket = remote.connect().await;
    socket.send(Message::Close(None)).await.unwrap();
    wait_for_close(&mut socket).await;
}

async fn respond_to_ping(socket: &mut WebSocket) {
    let id = ping(socket).await;
    assert!(send(socket, json!({"type": "pong", "id": id})).await);
}

async fn wait_for_close(socket: &mut WebSocket) {
    let frame = timeout(Duration::from_secs(2), socket.recv())
        .await
        .expect("check socket stayed open");
    assert!(matches!(
        frame,
        None | Some(Err(_)) | Some(Ok(Message::Close(_)))
    ));
}

async fn advance_clock(duration: Duration) {
    pause();
    advance(duration).await;
    resume();
}

async fn wait_for_state(http: &Client, settings: &str, state: &str) -> Value {
    timeout(Duration::from_secs(2), async {
        loop {
            let value = read_json(http, settings).await;
            if value["status"]["state"] == state {
                return value["status"].clone();
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never reached Home Assistant status {state}"))
}

async fn ping(socket: &mut WebSocket) -> u64 {
    let ping = timeout(Duration::from_secs(2), receive(socket))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ping["type"], "ping");
    ping["id"].as_u64().unwrap()
}

struct MonitorRemote {
    url: String,
    incoming: mpsc::UnboundedReceiver<WebSocket>,
}

impl MonitorRemote {
    async fn start() -> Self {
        let (sessions, incoming) = mpsc::unbounded_channel();
        let router = Router::new().route(
            "/api/websocket",
            get(move |upgrade: WebSocketUpgrade| async {
                upgrade.on_upgrade(move |socket| async move {
                    let _ = sessions.send(socket);
                })
            }),
        );
        let url = format!("http://{}", common::serve_fake(router).await);
        Self { url, incoming }
    }

    async fn serve_with_saved_token(&self) -> (common::Database, common::App) {
        serve_with_saved_token(&self.url).await
    }

    async fn connect(&mut self) -> WebSocket {
        timeout(Duration::from_secs(2), self.incoming.recv())
            .await
            .expect("the saved connection should open a socket")
            .unwrap()
    }

    async fn establish_connection(&mut self, http: &Client, settings: &str) -> Value {
        let mut socket = self.connect().await;
        self.authenticate(&mut socket, TOKEN, true).await;
        respond_to_ping(&mut socket).await;
        let status = wait_for_state(http, settings, "connected").await;
        wait_for_close(&mut socket).await;
        status
    }

    async fn fail_manual_check(&mut self, request: reqwest::RequestBuilder) -> Response {
        let request = request.json(&json!({"url": self.url})).send();
        let ((), result) = tokio::join!(
            async {
                let mut socket = self.connect().await;
                socket.send(Message::Close(None)).await.unwrap();
            },
            request,
        );
        result.unwrap()
    }

    async fn authenticate(&self, socket: &mut WebSocket, token: &str, accept: bool) {
        assert!(
            send(
                socket,
                json!({"type": "auth_required", "ha_version": "2026.12.0"})
            )
            .await
        );
        let auth = timeout(Duration::from_secs(2), receive(socket))
            .await
            .unwrap()
            .unwrap();
        assert!(
            auth == json!({"type": "auth", "access_token": token}),
            "wrong auth request"
        );
        let reply = if accept {
            json!({"type": "auth_ok", "ha_version": "2026.12.0"})
        } else {
            json!({"type": "auth_invalid", "message": token})
        };
        assert!(send(socket, reply).await);
    }
}

async fn serve_with_saved_token(url: &str) -> (common::Database, common::App) {
    let db = common::database().await;
    sqlx::query("insert into home_assistant_connection (url, access_token) values ($1, $2)")
        .bind(url)
        .bind(TOKEN)
        .execute(&db.pool)
        .await
        .unwrap();
    let app = common::serve(&db.pool).await;
    (db, app)
}
