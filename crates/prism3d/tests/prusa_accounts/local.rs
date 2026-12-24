//! A personal binding can authorize a comparison, not supply workshop details.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, Uri};
use axum::response::{IntoResponse, Response};
use reqwest::{StatusCode, header};
use serde_json::{Value, json};
use tokio::sync::Notify;
use uuid::Uuid;

use super::{API, Workshop, common, edit::edit_body, enrollment::SERIAL};

const KEY: &str = "fixture-local-password";

#[derive(Clone, Default)]
struct Link {
    calls: Arc<AtomicUsize>,
    reads: Arc<AtomicUsize>,
    cleartext: Arc<AtomicUsize>,
    info_delay: Duration,
    key_only: bool,
    info: Value,
    anonymous: bool,
    offline: bool,
    pause: Option<Arc<Pause>>,
}

#[derive(Default)]
struct Pause {
    waiting: Notify,
    resume: Notify,
}

impl Link {
    fn matching() -> Self {
        Self {
            info: json!({"serial_number": SERIAL}),
            ..Self::default()
        }
    }

    async fn serve(&self) -> String {
        common::serve_fake(
            axum::Router::new()
                .fallback(prusalink)
                .with_state(self.clone()),
        )
        .await
    }
}

fn signed(headers: &HeaderMap, uri: &Uri) -> bool {
    let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Digest "))
    else {
        return false;
    };
    let mut answer = digest_auth::AuthorizationHeader::parse(value).unwrap();
    assert_eq!(answer.username, "maker");
    assert_eq!(answer.uri, uri.path());
    let received = std::mem::take(&mut answer.response);
    answer.digest(&digest_auth::AuthContext::new("maker", KEY, uri.path()));
    answer.response == received
}

fn challenge(link: &Link, headers: &HeaderMap, uri: &Uri) -> Option<Response> {
    if headers.contains_key("x-api-key") {
        link.cleartext.fetch_add(1, Ordering::Relaxed);
    }
    if link.key_only {
        return Some(StatusCode::UNAUTHORIZED.into_response());
    }
    if signed(headers, uri) {
        return None;
    }
    Some(
        (
            StatusCode::UNAUTHORIZED,
            [(
                header::WWW_AUTHENTICATE,
                r#"Digest realm="Printer API", nonce="fixture", algorithm=SHA-256"#,
            )],
        )
            .into_response(),
    )
}

async fn prusalink(State(link): State<Link>, uri: Uri, headers: HeaderMap) -> Response {
    link.calls.fetch_add(1, Ordering::Relaxed);
    if uri.path() == "/api/v1/info" && link.anonymous {
        return Json(link.info).into_response();
    }
    if let Some(response) = challenge(&link, &headers, &uri) {
        return response;
    }
    match uri.path() {
        "/api/version" => {
            if let Some(pause) = link.pause {
                pause.waiting.notify_one();
                pause.resume.notified().await;
            }
            Json(json!({"api":"1.0.0"})).into_response()
        }
        "/api/v1/status" if link.offline => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        "/api/v1/status" => Json(json!({
            "printer":{"state":"PRINTING","temp_bed":23},
            "job":{"id":42,"progress":10}
        }))
        .into_response(),
        "/api/v1/job" => Json(json!({"file":{"name":"local.gcode"}})).into_response(),
        "/api/v1/info" => {
            if link.reads.fetch_add(1, Ordering::Relaxed) == 0 {
                tokio::time::sleep(link.info_delay).await;
                Json(link.info).into_response()
            } else {
                // The live session must retain evidence from this setup,
                // even if the optional nozzle lookup then fails.
                StatusCode::SERVICE_UNAVAILABLE.into_response()
            }
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn draft(printer: &Value, address: &str) -> Value {
    json!({
        "id":printer["id"], "account_id":printer["account_id"], "revision":printer["revision"],
        "address":address, "token":KEY, "model":"prusa-xl", "name":" Shared XL ",
        "location":" Workshop ", "share_with_workshop":true
    })
}

impl Workshop {
    fn shared_url(&self) -> String {
        format!("{}/api/printers", self.url.strip_suffix(API).unwrap())
    }

    async fn role(&self, id: Uuid, role: &str) {
        sqlx::query("update profiles set workshop_role = $2 where id = $1")
            .bind(id)
            .bind(role)
            .execute(&self.host_pool)
            .await
            .unwrap();
    }

    async fn owner(&self, name: &str) -> (Uuid, Value) {
        let profile = common::add_profile(&self.host_pool, name).await;
        self.role(profile, "admin").await;
        (profile, self.enrolled(profile).await.1)
    }

    async fn add_local(&self, profile: Uuid, body: &Value) -> reqwest::Response {
        let before = self.prusa.calls();
        let response = common::client()
            .post(format!("{}/add-local", self.fleet_url()))
            .header(header::COOKIE, self.cookie(profile).await)
            .header(header::ORIGIN, &self.origin)
            .json(body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(self.prusa.calls(), before, "setup contacted Prusa Connect");
        response
    }

    async fn no_local(&self) {
        let count: i64 = machines_query!(
            &self.pool,
            query_scalar,
            fetch_one,
            "select count(*) from printers"
        )
        .unwrap();
        assert_eq!(count, 0);
    }
}

async fn assert_code(response: reqwest::Response, status: StatusCode, code: &str) {
    assert_eq!(response.status(), status);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], code);
    assert!(!body["error"].as_str().unwrap().is_empty());
    for secret in [KEY, SERIAL, "127.0.0.1", "CZPX"] {
        assert!(!body.to_string().contains(secret)); // allow-text-assert: no secret is told
    }
}

#[tokio::test]
async fn setup_waits_for_required_info_and_never_sends_the_raw_key_over_http() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, desk) = w.owner("Ada").await;
    let link = Link {
        info_delay: Duration::from_millis(2250),
        ..Link::matching()
    };
    let address = link.serve().await;
    let response = w.add_local(ada, &draft(&desk, &address)).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    tokio::time::timeout(Duration::from_secs(5), observed_jobs(&db.pool))
        .await
        .unwrap();
    assert_eq!(link.cleartext.load(Ordering::Relaxed), 0);
    assert!(w.fleet(ada).await[0]["local_id"].is_string());
    let user: String = machines_query!(
        &db.pool,
        query_scalar,
        fetch_one,
        "select access_user from printers"
    )
    .unwrap();
    assert_eq!(user, "maker");
}

#[tokio::test]
async fn a_missing_digest_challenge_cannot_trigger_an_http_key_fallback() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, desk) = w.owner("Ada").await;
    let link = Link {
        key_only: true,
        ..Link::matching()
    };
    let response = w.add_local(ada, &draft(&desk, &link.serve().await)).await;
    assert_code(response, StatusCode::BAD_GATEWAY, "prusalink_auth").await;
    assert_eq!(link.cleartext.load(Ordering::Relaxed), 0);
    w.no_local().await;
}

async fn assert_monitoring_views(w: &Workshop, revision: &Value) {
    let member = common::add_profile(&w.host_pool, "Member").await;
    for cookie in [None, Some(w.cookie(member).await)] {
        let mut request = common::client().get(w.shared_url());
        if let Some(value) = &cookie {
            request = request.header(header::COOKIE, value);
        }
        let list = request.send().await.unwrap().json::<Value>().await.unwrap();
        assert_eq!(list[0]["address"], "");
        assert_eq!(list[0]["has_token"], false);
        if cookie.is_some() {
            assert_eq!(&list[0]["connection_revision"], revision);
        } else {
            assert!(list[0].get("connection_revision").is_none());
        }
    }
}

#[tokio::test]
async fn only_the_confirmed_labels_and_local_connection_are_shared() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, desk) = w.owner("Ada").await;
    let mut edit = edit_body(&desk);
    edit["buddy_camera"] = json!("10.0.0.8");
    assert_eq!(w.edit(ada, &edit).await, StatusCode::NO_CONTENT);
    let private = w.fleet(ada).await.remove(0);
    let account = w.only_account(ada).await;
    let address = Link::matching().serve().await;
    let reply = w.add_local(ada, &draft(&private, &address)).await;
    assert_eq!(reply.status(), StatusCode::CREATED);
    let saved: Value = reply.json().await.unwrap();
    let id = saved["id"].as_str().unwrap();
    assert_eq!(saved, json!({"id":id}));
    assert_ne!(private["id"], id);
    let shared: Vec<Value> = common::client()
        .get(w.shared_url())
        .header(header::COOKIE, w.cookie(ada).await)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(shared.len(), 1);
    let printer = &shared[0];
    assert_eq!(printer["id"], id);
    let linked = &w.fleet(ada).await[0];
    assert_eq!(linked["local_id"], id);
    assert_eq!(linked["local_revision"], printer["connection_revision"]);
    assert_monitoring_views(&w, &linked["local_revision"]).await;
    assert_eq!(linked["camera"], private["camera"]);
    assert_eq!(linked["can_add_local"], false);
    assert_eq!(printer["address"], format!("http://{address}"));
    assert_eq!(printer["name"], "Shared XL");
    assert_eq!(printer["location"], "Workshop");
    assert_eq!(printer["model"]["id"], "prusa-xl");
    assert_eq!(printer["has_token"], true);
    assert!(printer["camera"].is_null());
    for private_field in [
        KEY,
        SERIAL,
        "New name",
        "New location",
        "10.0.0.8",
        private["id"].as_str().unwrap(),
        private["account_id"].as_str().unwrap(),
    ] {
        assert!(!printer.to_string().contains(private_field)); // allow-text-assert: it is not shared
    }
    let history = common::client()
        .get(format!(
            "{}/{id}/history?series=bed&range=24h",
            w.shared_url()
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(history.status(), StatusCode::OK);
    let kept: (String, String, Uuid, bool) = machines_query!(
        &db.pool, query_as, fetch_one,
        "select p.name, p.location, p.buddy_camera_id, p.hardware = l.prusa_hardware
         from prusa_printers p cross join printers l where l.camera_url is null and l.serial is null",
    ).unwrap();
    assert_eq!(kept.0, "New name");
    assert_eq!(kept.1, "New location");
    assert_eq!(json!(kept.2), private["camera"]["id"]);
    assert!(kept.3);
    assert_eq!(w.only_account(ada).await, account);
}

#[tokio::test]
async fn validates_confirmation_credentials_model_and_labels_before_network() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, printer) = w.owner("Ada").await;
    let link = Link::matching();
    let body = draft(&printer, &link.serve().await);
    for (field, value) in [
        ("share_with_workshop", json!(false)),
        ("share_with_workshop", json!("true")),
        ("address", json!("http://name:key@127.0.0.1/")),
        ("token", json!("  ")),
        ("model", json!("snapmaker-u1")),
        ("name", json!("")),
        ("name", json!("a".repeat(257))),
        ("location", json!("x".repeat(81))),
        ("location", json!("one\ntwo")),
        ("serial", json!(SERIAL)),
        ("camera", json!("10.0.0.8")),
    ] {
        let mut bad = body.clone();
        bad[field] = value;
        let reply = w.add_local(ada, &bad).await;
        assert_eq!(reply.status(), StatusCode::UNPROCESSABLE_ENTITY, "{field}");
        assert!(!reply.text().await.unwrap().contains(KEY));
    }
    for field in ["share_with_workshop", "token", "name"] {
        let mut missing = body.clone();
        missing.as_object_mut().unwrap().remove(field);
        assert_eq!(
            w.add_local(ada, &missing).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(link.calls.load(Ordering::Relaxed), 0);
    w.no_local().await;
}

#[tokio::test]
async fn only_same_origin_admin_owner_with_a_current_verified_binding_may_probe() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, printer) = w.owner("Ada").await;
    let (bob, _) = w.owner("Bob").await;
    let link = Link::matching();
    let body = draft(&printer, &link.serve().await);
    let url = format!("{}/add-local", w.fleet_url());
    let guest = common::client()
        .post(&url)
        .header(header::ORIGIN, &w.origin)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(guest.status(), StatusCode::UNAUTHORIZED);
    let foreign = common::client()
        .post(&url)
        .header(header::COOKIE, w.cookie(ada).await)
        .header(header::ORIGIN, "https://other.example")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
    assert_eq!(w.add_local(bob, &body).await.status(), StatusCode::CONFLICT);
    for field in ["id", "account_id", "revision"] {
        let mut stale = body.clone();
        stale[field] = json!(Uuid::new_v4());
        assert_eq!(
            w.add_local(ada, &stale).await.status(),
            StatusCode::CONFLICT
        );
    }
    w.role(ada, "member").await;
    assert_eq!(
        w.add_local(ada, &body).await.status(),
        StatusCode::FORBIDDEN
    );
    w.role(ada, "admin").await;
    machines_query!(
        &db.pool,
        execute,
        "update prusa_printers set hardware = null where profile_id = $1",
        ada
    )
    .unwrap();
    assert_code(
        w.add_local(ada, &body).await,
        StatusCode::CONFLICT,
        "prusa_cloud_identity_missing",
    )
    .await;
    machines_query!(
        &db.pool,
        execute,
        "update prusa_printers set verified_revision = $1",
        Uuid::new_v4()
    )
    .unwrap();
    assert_eq!(w.add_local(ada, &body).await.status(), StatusCode::CONFLICT);
    assert_eq!(link.calls.load(Ordering::Relaxed), 0);
    w.no_local().await;
}

#[tokio::test]
async fn requires_authenticated_info_healthy_status_and_the_same_reliable_serial() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, printer) = w.owner("Ada").await;
    for (link, code) in [
        (Link::default(), "prusa_local_identity_missing"),
        (
            Link {
                anonymous: true,
                ..Link::matching()
            },
            "prusa_local_identity_missing",
        ),
        (
            Link {
                info: json!({"serial":"CZPX00000000"}),
                ..Link::default()
            },
            "prusa_local_identity_missing",
        ),
        (
            Link {
                info: json!({"serial":"CZPX0422X003XC01235"}),
                ..Link::default()
            },
            "prusa_identity_mismatch",
        ),
    ] {
        let mut body = draft(&printer, &link.serve().await);
        body["name"] = printer["name"].clone();
        assert_code(w.add_local(ada, &body).await, StatusCode::CONFLICT, code).await;
    }
    let offline = Link {
        offline: true,
        ..Link::matching()
    };
    let mut body = draft(&printer, &offline.serve().await);
    assert_code(
        w.add_local(ada, &body).await,
        StatusCode::BAD_GATEWAY,
        "prusalink_unavailable",
    )
    .await;
    body["token"] = json!("wrong");
    assert_code(
        w.add_local(ada, &body).await,
        StatusCode::BAD_GATEWAY,
        "prusalink_auth",
    )
    .await;
    w.no_local().await;
    assert_eq!(w.fleet(ada).await, [printer]);
}

#[tokio::test]
async fn rechecks_role_binding_and_hardware_after_the_probe_without_blocking_revocation() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, printer) = w.owner("Ada").await;
    enum Revoke {
        Role,
        Hardware,
        Account,
    }
    for (change, expected) in [
        (Revoke::Role, StatusCode::FORBIDDEN),
        (Revoke::Hardware, StatusCode::CONFLICT),
        (Revoke::Account, StatusCode::CONFLICT),
    ] {
        w.role(ada, "admin").await;
        let pause = Arc::new(Pause::default());
        let link = Link {
            pause: Some(pause.clone()),
            ..Link::matching()
        };
        let body = draft(&printer, &link.serve().await);
        let revoke = async {
            pause.waiting.notified().await;
            match change {
                Revoke::Role => w.role(ada, "member").await,
                Revoke::Hardware => replace_hardware(&db.pool).await,
                Revoke::Account => remove_accounts(&db.pool).await,
            }
            pause.resume.notify_one();
        };
        let (reply, ()) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(w.add_local(ada, &body), revoke)
        })
        .await
        .unwrap();
        assert_eq!(reply.status(), expected);
        w.no_local().await;
    }
}

async fn replace_hardware(pool: &printer_service::database::Pool) {
    machines_query!(
        pool,
        execute,
        "update prusa_printers set hardware = $1",
        vec![b'x'; 32]
    )
    .unwrap()
}

async fn remove_accounts(pool: &printer_service::database::Pool) {
    machines_query!(pool, execute, "delete from prusa_accounts").unwrap()
}

#[tokio::test]
async fn concurrent_confirmations_from_different_profiles_reuse_one_verified_connection() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, first) = w.owner("Ada").await;
    let (bob, second) = w.owner("Bob").await;
    let a = draft(&first, &Link::matching().serve().await);
    let mut b = draft(&second, &Link::matching().serve().await);
    b["name"] = json!("Other XL");
    b["location"] = Value::Null;
    let (one, two) = tokio::join!(w.add_local(ada, &a), w.add_local(bob, &b));
    let winner = if one.status() == StatusCode::CREATED {
        assert_eq!(two.status(), StatusCode::OK);
        &a
    } else {
        assert_eq!(one.status(), StatusCode::OK);
        assert_eq!(two.status(), StatusCode::CREATED);
        &b
    };
    let saved = one.json::<Value>().await.unwrap();
    assert_eq!(saved, two.json::<Value>().await.unwrap());
    let rows: Vec<(Uuid, String, Option<String>, String)> = machines_query!(
        &db.pool,
        query_as,
        fetch_all,
        "select id, name, location, address from printers"
    )
    .unwrap();
    assert_eq!(rows.len(), 1);
    let (id, name, location, address) = &rows[0];
    assert_eq!(saved, json!({"id":id}));
    assert_eq!(name, winner["name"].as_str().unwrap().trim());
    assert_eq!(
        location.as_deref(),
        winner["location"].as_str().map(str::trim)
    );
    assert_eq!(
        address,
        &format!("http://{}", winner["address"].as_str().unwrap())
    );
    let jobs = tokio::time::timeout(Duration::from_secs(5), observed_jobs(&db.pool))
        .await
        .expect("the single workshop session did not record the local job");
    assert_eq!(jobs, [(*id, "local.gcode".into(), "started".into())]);
}

async fn observed_jobs(pool: &printer_service::database::Pool) -> Vec<(Uuid, String, String)> {
    loop {
        let jobs: Vec<_> = machines_query!(
            pool,
            query_as,
            fetch_all,
            "select j.printer_id, j.name, e.kind from jobs j join job_events e on j.id = e.job_id",
        )
        .unwrap();
        if !jobs.is_empty() {
            return jobs;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_label_edit_keeps_the_verified_identity_of_a_legacy_prusalink_origin() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let admin = common::admin_cookie(&db.host_pool, w.provider).await;
    let link = Link::matching();
    let address = link.serve().await;
    let legacy = format!("http://{}", address.replace(':', ":0"));
    let id = Uuid::new_v4();
    machines_query!(
        &db.pool,
        execute,
        "insert into printers (id, name, protocol, address, access_token, prusa_hardware)
         values ($1, 'Original', 'prusalink', $2, $3, $4)",
        id,
        &legacy,
        KEY,
        vec![42_u8; 32],
    )
    .unwrap();
    let edit = common::client()
        .post(format!("{}/{id}", w.shared_url()))
        .header(header::COOKIE, &admin)
        .json(&json!({"address":address,"name":"New label","model":"prusa-xl"}))
        .send()
        .await
        .unwrap();
    assert_eq!(edit.status(), StatusCode::NO_CONTENT);
    assert_eq!(link.calls.load(Ordering::Relaxed), 0);
    let row: (String, String, Vec<u8>) = machines_query!(
        &db.pool,
        query_as,
        fetch_one,
        "select name, address, prusa_hardware from printers"
    )
    .unwrap();
    assert_eq!(row, ("New label".into(), legacy, vec![42_u8; 32]));
    let duplicate = common::client()
        .post(w.shared_url())
        .header(header::COOKIE, &admin)
        .json(&json!({"address":address,"name":"Duplicate","model":"prusa-xl","token":KEY}))
        .send()
        .await
        .unwrap();
    assert_code(duplicate, StatusCode::CONFLICT, "prusalink_address_in_use").await;
}

#[tokio::test]
async fn an_address_alone_neither_proves_a_match_nor_permits_another_local() {
    let db = common::database().await;
    let w = Workshop::new(&db).await;
    let (ada, printer) = w.owner("Ada").await;
    let address = Link::matching().serve().await;
    let id = Uuid::new_v4();
    machines_query!(
        &db.pool,
        execute,
        "insert into printers (id, name, protocol, address, access_token, serial)
         values ($1, 'Original', 'prusalink', $2, 'fixture-saved', $3)",
        id,
        format!("http://{address}"),
        SERIAL,
    )
    .unwrap();
    let body = draft(&printer, &format!("{address}/"));
    let reply = w.add_local(ada, &body).await;
    assert_code(reply, StatusCode::CONFLICT, "prusalink_address_in_use").await;
    let ordinary = common::client()
        .post(w.shared_url())
        .header(header::COOKIE, w.cookie(ada).await)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_code(ordinary, StatusCode::CONFLICT, "prusalink_address_in_use").await;
    machines_query!(
        &db.pool,
        execute,
        "update printers set prusa_hardware = (select hardware from prusa_printers)"
    )
    .unwrap();
    let other = draft(&printer, &Link::matching().serve().await);
    let reused = w.add_local(ada, &other).await;
    assert_eq!(reused.status(), StatusCode::OK);
    assert_eq!(reused.json::<Value>().await.unwrap(), json!({"id":id}));
    let stored: Vec<(Uuid, String, String, String)> = machines_query!(
        &db.pool,
        query_as,
        fetch_all,
        "select id, name, access_token, address from printers"
    )
    .unwrap();
    assert_eq!(
        stored,
        [(
            id,
            "Original".into(),
            "fixture-saved".into(),
            format!("http://{address}")
        )]
    );
    machines_query!(
        &db.pool,
        execute,
        "insert into printers (id,name,protocol,address,prusa_hardware)
         select $1,'Duplicate','prusalink','http://other.test',hardware from prusa_printers",
        Uuid::new_v4(),
    )
    .unwrap();
    let ambiguous = draft(&printer, &Link::matching().serve().await);
    assert_code(
        w.add_local(ada, &ambiguous).await,
        StatusCode::CONFLICT,
        "prusalink_ambiguous",
    )
    .await;
    assert!(w.fleet(ada).await[0].get("local_id").is_none());
}
