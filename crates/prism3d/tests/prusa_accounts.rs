//! The workshop shares a Prusa client registration, not grants or pending consent.

// Host fixtures still use PostgreSQL directly. Machines fixtures use the same
// SQL with typed SQLx bindings on the selected engine.
macro_rules! machines_query {
    ($pool:expr, $query:ident, $method:ident, $sql:literal $(, $arg:expr)* $(,)?) => {
        match $pool {
            printer_service::database::Pool::Postgres(pool) => {
                sqlx::$query($sql)$(.bind($arg))*.$method(pool).await
            }
            printer_service::database::Pool::Sqlite(pool) => {
                sqlx::$query($sql)$(.bind($arg))*.$method(pool).await
            }
        }
    };
    ($pool:expr, execute, $sql:literal $(, $arg:expr)* $(,)?) => {
        match $pool {
            printer_service::database::Pool::Postgres(pool) => {
                sqlx::query($sql)$(.bind($arg))*.execute(pool).await.map(|_| ())
            }
            printer_service::database::Pool::Sqlite(pool) => {
                sqlx::query($sql)$(.bind($arg))*.execute(pool).await.map(|_| ())
            }
        }
    };
}

#[path = "prusa_accounts/camera.rs"]
mod camera;
mod common;
#[path = "prusa_accounts/database.rs"]
mod database;
#[path = "prusa_accounts/edit.rs"]
mod edit;
#[path = "prusa_accounts/enrollment.rs"]
mod enrollment;
#[path = "prusa_accounts/fake.rs"]
mod fake;
#[path = "prusa_accounts/local.rs"]
mod local;
#[path = "prusa_accounts/poll.rs"]
mod poll;
#[path = "prusa_accounts/poll_session.rs"]
mod poll_session;
#[path = "prusa_accounts/printers.rs"]
mod printers;
#[path = "prusa_accounts/races.rs"]
mod races;
#[path = "prusa_accounts/snapshot.rs"]
mod snapshot;
#[path = "prusa_accounts/supplements.rs"]
mod supplements;
#[path = "prusa_accounts/telemetry.rs"]
mod telemetry;

use std::collections::HashMap;

use printer_service::database::Pool;
use reqwest::{StatusCode, Url, header};
use sea_query::{Expr, ExprTrait};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::types::chrono::{DateTime, Utc};
use uuid::Uuid;

const API: &str = "/api/connected-accounts/prusa";
const ISSUER: &str = "https://mcp.prusa3d.com/";

#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Accounts {
    enabled: bool,
    connections: Vec<Account>,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Account {
    id: Uuid,
    name: String,
    status: String,
    revision: Uuid,
    checked_at: DateTime<Utc>,
    prusa_connect_verified: bool,
    printables_verified: bool,
}

fn new_connection(name: &str, return_to: &str) -> Value {
    json!({ "name": name, "return_to": return_to })
}

impl Account {
    fn target(&self) -> Value {
        json!({ "id": self.id, "revision": self.revision })
    }

    fn replacement(&self, name: &str) -> Value {
        let mut form = self.target();
        form["name"] = json!(name);
        form["return_to"] = json!("library");
        form
    }
}

struct Workshop {
    url: String,
    origin: String,
    provider: Uuid,
    pool: Pool,
    host_pool: PgPool,
    cookies: tokio::sync::Mutex<HashMap<Uuid, String>>,
    prusa: fake::Prusa,
}

impl Workshop {
    async fn new(db: &common::Database) -> Self {
        Self::serve(db, common::Options::default()).await
    }

    async fn serve(db: &common::Database, defaults: common::Options) -> Self {
        let prusa = fake::Prusa::default();
        let provider = common::test_provider();
        let id = provider.id;
        let options = common::Options {
            providers: vec![provider],
            prusa: prusa.serve().await,
            ..defaults
        };
        let app = common::serve_with(db, options).await;
        Self {
            url: format!("{}{API}", app.url),
            origin: app.state.public_url,
            provider: id,
            pool: app.state.pool,
            host_pool: db.host_pool.clone(),
            cookies: Default::default(),
            prusa,
        }
    }

    // Keep the browser's original session even if its profile is removed
    // while the provider has a callback in flight.
    async fn cookie(&self, profile: Uuid) -> String {
        let mut cookies = self.cookies.lock().await;
        if let Some(cookie) = cookies.get(&profile) {
            return cookie.clone();
        }
        let cookie = common::profile_cookie(&self.host_pool, self.provider, profile).await;
        cookies.insert(profile, cookie.clone());
        cookie
    }

    async fn status(&self, profile: Uuid) -> Accounts {
        let before = self.prusa.calls();
        let body = common::read_profile_preference(&self.url, &self.cookie(profile).await).await;
        assert_eq!(self.prusa.calls(), before, "GET contacted Prusa");
        assert!(!body.to_string().contains(fake::PRIVATE)); // allow-text-assert: no token is told
        serde_json::from_value(body).expect("only the public account fields")
    }

    async fn only_account(&self, profile: Uuid) -> Account {
        let accounts = self.status(profile).await;
        let [account]: [Account; 1] = accounts.connections.try_into().unwrap();
        account
    }

    async fn post(&self, profile: Uuid, action: &str, body: Value) -> reqwest::Response {
        common::client()
            .post(format!("{}/{action}", self.url))
            .header(header::COOKIE, self.cookie(profile).await)
            .header(header::ORIGIN, &self.origin)
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    async fn action(&self, profile: Uuid, action: &str, account: &Account, expected: StatusCode) {
        let response = self.post(profile, action, account.target()).await;
        assert_eq!(response.status(), expected, "{action}");
        assert!(!response.text().await.unwrap().contains(fake::PRIVATE));
    }

    async fn begin(&self, profile: Uuid, form: Value) -> String {
        let response = self.post(profile, "connect", form).await;
        self.handoff(response).await
    }

    /// Inspect the browser handoff, but never follow it off loopback.
    async fn handoff(&self, response: reqwest::Response) -> String {
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = response.json().await.unwrap();
        assert_eq!(body.as_object().unwrap().len(), 1);
        let url = Url::parse(body["authorization_url"].as_str().unwrap()).unwrap();
        assert_eq!(
            url.origin().ascii_serialization(),
            "https://mcp.prusa3d.com"
        );
        assert_eq!(url.path(), "/authorize");
        let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(query.len(), 8);
        assert_eq!(query["client_id"], fake::CLIENT);
        assert_eq!(
            query["redirect_uri"],
            format!("{}{API}/callback", self.origin)
        );
        assert_eq!(query["response_type"], "code");
        assert_eq!(query["resource"], format!("{ISSUER}mcp"));
        assert_eq!(query["scope"], "basic_info openid");
        assert_eq!(query["code_challenge_method"], "S256");
        assert!(!query["code_challenge"].is_empty());
        assert!(!query["state"].is_empty());
        query["state"].clone()
    }

    async fn callback_response(
        &self,
        profile: Uuid,
        state: &str,
        answer: (&str, &str),
    ) -> reqwest::Response {
        common::client()
            .get(format!("{}/callback", self.url))
            .header(header::COOKIE, self.cookie(profile).await)
            .query(&[("state", state), ("iss", ISSUER), answer])
            .send()
            .await
            .unwrap()
    }

    async fn callback(
        &self,
        profile: Uuid,
        state: &str,
        answer: (&str, &str),
        expected: &str,
    ) -> String {
        let response = self.callback_response(profile, state, answer).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
        let location = response.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .to_owned();
        let origin = Url::parse(&self.origin).unwrap();
        let target = origin.join(&location).unwrap();
        assert_eq!(target.origin(), origin.origin());
        assert!(["/settings", "/"].contains(&target.path()), "{location}");
        let query: HashMap<_, _> = target.query_pairs().into_owned().collect();
        assert_eq!(query["prusa"], expected);
        for secret in [state, answer.1, fake::PRIVATE] {
            assert!(!location.contains(secret));
        }
        assert!(response.text().await.unwrap().is_empty());
        location
    }

    async fn connect(&self, profile: Uuid, name: &str, code: &str) -> Account {
        let state = self.begin(profile, new_connection(name, "general")).await;
        let location = self
            .callback(profile, &state, ("code", code), "connected")
            .await;
        let accounts = self.status(profile).await;
        assert!(accounts.enabled);
        let account = accounts
            .connections
            .into_iter()
            .find(|account| account.name == name.trim())
            .expect("saved under the trimmed connection name");
        assert_eq!(
            location,
            format!(
                "/settings?category=general&prusa=connected&prusa_id={}#connected-accounts",
                account.id
            )
        );
        assert_eq!(account.status, "connected");
        assert!(!account.prusa_connect_verified);
        assert!(!account.printables_verified);
        assert!(!account.id.is_nil());
        assert!(!account.revision.is_nil());
        account
    }
}

async fn sealed(pool: &Pool, id: Uuid) -> Option<Vec<u8>> {
    machines_query!(
        pool,
        query_scalar,
        fetch_optional,
        "select sealed_grant from prusa_accounts where id = $1 and sealed_grant is not null",
        id,
    )
    .unwrap()
}

#[tokio::test]
async fn sign_in_is_available_before_registration_and_reading_settings_never_contacts_prusa() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let accounts = workshop.status(ada).await;
    assert!(accounts.enabled);
    assert!(accounts.connections.is_empty());
    assert_eq!(workshop.prusa.calls(), fake::Calls::default());

    workshop
        .begin(ada, new_connection("Studio", "general"))
        .await;
    assert_eq!(workshop.prusa.calls().registrations, 1);
    assert_eq!(workshop.status(ada).await, accounts);
}

#[tokio::test]
async fn a_workshop_without_a_settings_key_cannot_begin_authorization() {
    let db = common::database().await;
    let workshop = Workshop::serve(
        &db,
        common::Options {
            settings_key: None,
            ..Default::default()
        },
    )
    .await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let accounts = workshop.status(ada).await;
    assert!(!accounts.enabled);
    assert!(accounts.connections.is_empty());
    let form = new_connection("Studio", "library");
    let response = workshop.post(ada, "connect", form).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(workshop.status(ada).await, accounts);
    assert_eq!(workshop.prusa.calls().registrations, 0);
}

#[tokio::test]
async fn an_open_workshop_still_requires_a_session_and_same_origin_json() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let client = common::client();
    for path in ["", "/callback?state=unknown&code=private"] {
        let url = format!("{}{path}", workshop.url);
        let response = client.get(url).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
    let origin = &workshop.origin;
    let cookie = workshop.cookie(ada).await;
    for action in [
        "connect",
        "test",
        "printers",
        "test-printers",
        "enroll",
        "disconnect",
        "cancel",
    ] {
        let url = format!("{}/{action}", workshop.url);
        let body = match action {
            "connect" => new_connection("Studio", "library"),
            "cancel" => json!({ "state": "pending" }),
            _ => json!({ "id": Uuid::new_v4(), "revision": Uuid::new_v4() }),
        };
        let guest = client.post(&url).header(header::ORIGIN, origin).json(&body);
        assert_eq!(
            guest.send().await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        let signed_in = || client.post(&url).header(header::COOKIE, &cookie);
        for request in [
            signed_in(),
            signed_in().header(header::ORIGIN, "https://elsewhere.example"),
        ] {
            let response = request.json(&body).send().await.unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{action}");
        }
        let text = signed_in()
            .header(header::ORIGIN, origin)
            .body(body.to_string());
        assert!(matches!(
            text.send().await.unwrap().status(),
            StatusCode::BAD_REQUEST | StatusCode::UNSUPPORTED_MEDIA_TYPE
        ));
    }
    let form = new_connection("Studio", "https://elsewhere.example");
    let response = workshop.post(ada, "connect", form).await;
    assert!(response.status().is_client_error());
    assert_eq!(workshop.prusa.calls(), fake::Calls::default());
}

#[tokio::test]
async fn connect_requires_a_valid_name() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    for form in [
        new_connection("  ", "general"),
        new_connection("A\nB", "general"),
        new_connection(&"é".repeat(61), "general"),
        json!({"return_to":"general"}),
    ] {
        let response = workshop.post(ada, "connect", form).await;
        assert!(matches!(
            response.status(),
            StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY
        ));
    }
    workshop.connect(ada, &"é".repeat(60), "valid-code").await;
}

#[tokio::test]
async fn connect_rejects_incomplete_or_malformed_replacement_targets_before_registration() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    for mut form in [
        json!({"revision": Uuid::new_v4()}),
        json!({"id": Uuid::new_v4()}),
        json!({"id": Uuid::nil(), "revision": Uuid::new_v4()}),
        json!({"id": Uuid::new_v4(), "revision": Uuid::nil()}),
        json!({"id": "invalid", "revision": Uuid::new_v4()}),
        json!({"id": Uuid::new_v4(), "revision": "invalid"}),
    ] {
        form["name"] = json!("Studio");
        form["return_to"] = json!("general");
        let response = workshop.post(ada, "connect", form).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
    let mut missing = new_connection("Studio", "general");
    missing["id"] = json!(Uuid::new_v4());
    missing["revision"] = json!(Uuid::new_v4());
    let response = workshop.post(ada, "connect", missing).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(workshop.prusa.calls(), fake::Calls::default());
}

#[tokio::test]
async fn a_profile_manages_multiple_named_grants_independently_by_id_and_revision() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let first = workshop.connect(ada, "  Studio  ", "studio-code").await;
    let stored = sealed(&db.pool, first.id).await.unwrap();
    assert!(!stored.is_empty());
    assert!(!String::from_utf8_lossy(&stored).contains(fake::PRIVATE));
    assert_eq!(workshop.only_account(ada).await, first);
    let second = workshop.connect(ada, "Lab", "lab-code").await;
    assert_ne!(first.id, second.id);
    assert_ne!(first.revision, second.revision);
    let saved = workshop.status(ada).await;
    assert_eq!(saved.connections.len(), 2);
    assert!(saved.connections.contains(&first));
    assert!(saved.connections.contains(&second));
    let mixed = json!({ "id": first.id, "revision": second.revision });
    for action in ["test", "disconnect"] {
        let response = workshop.post(ada, action, mixed.clone()).await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }
    let clients: Vec<(String, String)> = machines_query!(
        &db.pool,
        query_as,
        fetch_all,
        "select redirect_uri, client_id from prusa_clients"
    )
    .unwrap();
    assert_eq!(
        clients,
        [(
            format!("{}{API}/callback", workshop.origin),
            fake::CLIENT.to_owned()
        )]
    );
    workshop
        .action(ada, "test", &first, StatusCode::NO_CONTENT)
        .await;
    workshop
        .action(ada, "test", &second, StatusCode::NO_CONTENT)
        .await;
    let calls = workshop.prusa.calls();
    assert_eq!(calls.registrations, 1);
    assert_eq!(calls.exchanges, ["studio-code", "lab-code"]);
    assert_eq!(
        calls.verified,
        ["studio-code", "lab-code", "studio-code", "lab-code"]
            .map(|code| format!("Bearer {}{code}", fake::PRIVATE))
    );
    assert_eq!(
        calls.methods,
        [
            "initialize",
            "notifications/initialized",
            "tools/list",
            "tools/call"
        ]
        .repeat(4)
    );
    workshop
        .action(ada, "disconnect", &first, StatusCode::NO_CONTENT)
        .await;
    assert_eq!(workshop.only_account(ada).await.id, second.id);
}

#[tokio::test]
async fn a_foreign_grant_is_indistinguishable_from_a_missing_one_even_with_its_revision() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let grace = common::add_profile(&db.host_pool, "Grace").await;
    let saved = workshop.connect(ada, "Studio", "studio-code").await;
    let grant = sealed(&db.pool, saved.id).await.unwrap();
    let before = workshop.prusa.calls();
    assert!(workshop.status(grace).await.connections.is_empty());
    for (action, foreign) in [
        ("test", saved.target()),
        ("printers", saved.target()),
        ("connect", saved.replacement("Lab")),
        ("disconnect", saved.target()),
    ] {
        let mut missing = foreign.clone();
        missing["id"] = json!(Uuid::new_v4());
        let absent = workshop.post(grace, action, missing).await;
        let denied = workshop.post(grace, action, foreign).await;
        assert_eq!(absent.status(), StatusCode::CONFLICT, "{action}");
        assert_eq!(denied.status(), StatusCode::CONFLICT, "{action}");
        assert_eq!(denied.text().await.unwrap(), absent.text().await.unwrap());
    }
    assert_eq!(workshop.prusa.calls(), before);
    assert!(workshop.status(grace).await.connections.is_empty());
    assert_eq!(workshop.only_account(ada).await, saved);
    assert_eq!(sealed(&db.pool, saved.id).await.unwrap(), grant);
    workshop
        .action(ada, "test", &saved, StatusCode::NO_CONTENT)
        .await;
}

#[tokio::test]
async fn request_fields_cannot_select_another_profile() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let grace = common::add_profile(&db.host_pool, "Grace").await;
    let saved = workshop.connect(ada, "Studio", "studio-code").await;
    let state = workshop.begin(ada, saved.replacement("Lab")).await;
    let before = workshop.prusa.calls();
    let url = format!("{}?profile_id={ada}", workshop.url);
    let body = common::read_profile_preference(&url, &workshop.cookie(grace).await).await;
    assert_eq!(body, json!({"enabled": true, "connections": []}));
    for (action, mut form) in [
        ("connect", new_connection("Home", "general")),
        ("connect", saved.replacement("Lab")),
        ("test", saved.target()),
        ("printers", saved.target()),
        ("disconnect", saved.target()),
        ("cancel", json!({"state": state})),
    ] {
        form["profile_id"] = json!(ada);
        let response = workshop.post(grace, action, form).await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{action}"
        );
    }
    assert_eq!(workshop.prusa.calls(), before);
    assert_eq!(workshop.only_account(ada).await, saved);
    workshop
        .callback(ada, &state, ("code", "lab-code"), "connected")
        .await;
}

#[tokio::test]
async fn two_profiles_can_use_the_same_name_and_prusa_identity_but_not_each_others_tokens() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let grace = common::add_profile(&db.host_pool, "Grace").await;
    let first = workshop.connect(ada, "Studio", "studio.ada").await;
    let second = workshop.connect(grace, "Studio", "studio.grace").await;
    assert_ne!(first.id, second.id);
    assert_ne!(first.revision, second.revision);
    let distinct: i64 = machines_query!(
        &db.pool,
        query_scalar,
        fetch_one,
        "select count(distinct subject_hash) from prusa_accounts"
    )
    .unwrap();
    assert_eq!(distinct, 2, "no shared subject fingerprint across profiles");
    assert_eq!(workshop.only_account(ada).await, first);
    assert_eq!(workshop.only_account(grace).await, second);
    workshop
        .action(ada, "test", &first, StatusCode::NO_CONTENT)
        .await;
    workshop
        .action(ada, "disconnect", &first, StatusCode::NO_CONTENT)
        .await;
    assert!(workshop.status(ada).await.connections.is_empty());
    assert_eq!(workshop.only_account(grace).await, second);
    workshop
        .action(grace, "test", &second, StatusCode::NO_CONTENT)
        .await;
    let calls = workshop.prusa.calls();
    assert_eq!(calls.registrations, 1);
    assert_eq!(
        calls.verified,
        ["studio.ada", "studio.grace", "studio.ada", "studio.grace"]
            .map(|code| format!("Bearer {}{code}", fake::PRIVATE))
    );
}

#[tokio::test]
async fn removing_a_profile_blocks_only_its_prusa_grants_and_pending_consent() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let grace = common::add_profile(&db.host_pool, "Grace").await;
    let removed = workshop.connect(ada, "Studio", "studio.ada").await;
    workshop.connect(ada, "Lab", "lab.ada").await;
    let saved = workshop.connect(grace, "Studio", "studio.grace").await;
    let state = workshop.begin(ada, new_connection("Home", "general")).await;
    let pending = workshop.begin(grace, saved.replacement("Lab")).await;
    sqlx::query("delete from profiles where id = $1")
        .bind(ada)
        .execute(&db.host_pool)
        .await
        .unwrap();
    workshop
        .action(ada, "test", &removed, StatusCode::UNAUTHORIZED)
        .await;
    let response = workshop
        .callback_response(ada, &state, ("code", "late-code"))
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let new_ada = common::add_profile(&db.host_pool, "Ada").await;
    assert!(workshop.status(new_ada).await.connections.is_empty());
    assert_eq!(workshop.only_account(grace).await, saved);
    workshop
        .action(grace, "test", &saved, StatusCode::NO_CONTENT)
        .await;
    assert_eq!(
        workshop.prusa.calls().exchanges,
        ["studio.ada", "lab.ada", "studio.grace"]
    );
    workshop
        .callback(grace, &pending, ("code", "lab.grace"), "connected")
        .await;
    assert_eq!(workshop.only_account(grace).await.name, "Lab");
}

#[tokio::test]
async fn duplicate_prusa_identities_and_case_insensitive_names_are_rejected_within_a_profile() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let saved = workshop.connect(ada, "Studio", "studio.first").await;
    let grant = sealed(&db.pool, saved.id).await.unwrap();
    for (name, code) in [("Lab", "studio.second"), (" sTuDiO ", "lab-code")] {
        let state = workshop.begin(ada, new_connection(name, "library")).await;
        let path = workshop
            .callback(ada, &state, ("code", code), "duplicate")
            .await;
        assert_eq!(
            path,
            "/settings?category=projects&prusa=duplicate#community-accounts"
        );
        assert_eq!(workshop.only_account(ada).await, saved);
        assert_eq!(sealed(&db.pool, saved.id).await.unwrap(), grant);
    }
}

#[tokio::test]
async fn replacement_can_reuse_its_own_identity_and_name_but_not_a_siblings() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let studio = workshop.connect(ada, "Studio", "studio.first").await;
    let lab = workshop.connect(ada, "Lab", "lab.first").await;
    let before = workshop.status(ada).await;
    for (name, code) in [("Studio", "lab.second"), ("LAB", "studio.second")] {
        let state = workshop.begin(ada, studio.replacement(name)).await;
        workshop
            .callback(ada, &state, ("code", code), "duplicate")
            .await;
        assert_eq!(workshop.status(ada).await, before);
    }
    let state = workshop.begin(ada, studio.replacement("Studio")).await;
    workshop
        .callback(ada, &state, ("code", "studio.third"), "connected")
        .await;
    let accounts = workshop.status(ada).await.connections;
    assert_eq!(accounts.len(), 2);
    assert!(accounts.contains(&lab));
    let replaced = accounts.iter().find(|a| a.id == studio.id).unwrap();
    assert_ne!(replaced.revision, studio.revision);
    workshop
        .action(ada, "test", replaced, StatusCode::NO_CONTENT)
        .await;
    assert_eq!(
        workshop.prusa.calls().verified.last().unwrap(),
        &format!("Bearer {}studio.third", fake::PRIVATE)
    );
}

#[tokio::test]
async fn a_callback_is_profile_bound_and_cancellation_consumes_the_attempt() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let grace = common::add_profile(&db.host_pool, "Grace").await;
    let state = workshop
        .begin(ada, new_connection("Studio", "library"))
        .await;
    let answer = ("code", "private-code");
    let next = workshop.begin(ada, new_connection("Lab", "printers")).await;
    assert_ne!(next, state);
    workshop.callback(ada, &state, answer, "stale").await;
    let response = workshop.post(grace, "cancel", json!({"state":next})).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let switched = workshop.callback(grace, &next, answer, "stale").await;
    // A different profile must not learn the initiating profile's return destination.
    assert_eq!(
        switched,
        "/settings?category=general&prusa=stale#connected-accounts"
    );
    assert!(workshop.status(grace).await.connections.is_empty());
    let cancelled = ("error", "access_denied");
    let path = workshop.callback(ada, &next, cancelled, "cancelled").await;
    assert_eq!(path, "/?prusa=cancelled");
    workshop.callback(ada, &next, answer, "stale").await;
    assert!(workshop.prusa.calls().exchanges.is_empty());
    assert!(workshop.status(ada).await.connections.is_empty());
}

#[tokio::test]
async fn failed_replacements_leave_the_verified_grant_in_place() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let saved = workshop.connect(ada, "Studio", "original-code").await;
    let grant = sealed(&db.pool, saved.id).await.unwrap();
    for (status, outcome) in [
        (StatusCode::UNAUTHORIZED, "rejected"),
        (StatusCode::FORBIDDEN, "rejected"),
        (StatusCode::SERVICE_UNAVAILABLE, "failed"),
        (StatusCode::TOO_MANY_REQUESTS, "limited"),
    ] {
        let state = workshop.begin(ada, saved.replacement("Draft")).await;
        workshop.prusa.fail_next_check(status);
        workshop
            .callback(ada, &state, ("code", "draft-code"), outcome)
            .await;
        assert_eq!(workshop.only_account(ada).await, saved);
        assert_eq!(sealed(&db.pool, saved.id).await.unwrap(), grant);
    }
    workshop
        .action(ada, "test", &saved, StatusCode::NO_CONTENT)
        .await;
    let calls = workshop.prusa.calls();
    assert_eq!(
        calls.exchanges,
        [
            "original-code",
            "draft-code",
            "draft-code",
            "draft-code",
            "draft-code"
        ]
    );
    assert_eq!(
        calls.verified,
        vec![format!("Bearer {}original-code", fake::PRIVATE); 2]
    );
}

#[tokio::test]
async fn stale_actions_and_pending_callbacks_cannot_restore_a_disconnected_account() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let saved = workshop.connect(ada, "Studio", "first-code").await;
    let pending = workshop.begin(ada, saved.replacement("Lab")).await;
    workshop
        .action(ada, "disconnect", &saved, StatusCode::NO_CONTENT)
        .await;
    let removed = workshop.status(ada).await;
    assert!(removed.connections.is_empty());
    for action in ["test", "disconnect"] {
        workshop
            .action(ada, action, &saved, StatusCode::CONFLICT)
            .await;
    }
    workshop
        .callback(ada, &pending, ("code", "late-code"), "stale")
        .await;
    assert_eq!(workshop.status(ada).await, removed);
    assert!(sealed(&db.pool, saved.id).await.is_none());
    assert_eq!(workshop.prusa.calls().exchanges, ["first-code"]);
}

#[tokio::test]
async fn transient_checks_can_recover_but_a_rejected_unrenewable_token_expires() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let account = workshop.connect(ada, "Studio", "no-refresh").await;
    for (upstream, expected) in [
        (StatusCode::TOO_MANY_REQUESTS, StatusCode::TOO_MANY_REQUESTS),
        (StatusCode::SERVICE_UNAVAILABLE, StatusCode::BAD_GATEWAY),
    ] {
        workshop.prusa.fail_next_check(upstream);
        workshop.action(ada, "test", &account, expected).await;
        assert_eq!(workshop.only_account(ada).await, account);
    }
    // Backdate the last check so the test needn't wait for a clock tick.
    let previous = database::set_time(
        &db.pool,
        "prusa_accounts",
        "checked_at",
        -86_400,
        Some(Expr::col("id").eq(account.id)),
    )
    .await;
    workshop
        .action(ada, "test", &account, StatusCode::NO_CONTENT)
        .await;
    let verified = workshop.only_account(ada).await;
    assert_eq!(verified.status, "connected");
    assert!(verified.checked_at > previous);
    workshop.prusa.fail_next_check(StatusCode::UNAUTHORIZED);
    workshop
        .action(ada, "test", &verified, StatusCode::CONFLICT)
        .await;
    assert_eq!(workshop.only_account(ada).await.status, "expired");
    assert_eq!(workshop.prusa.calls().exchanges, ["no-refresh"]);
}

#[tokio::test]
async fn a_prusa_grant_prevents_implicit_key_rotation_and_explicit_replacement_forgets_it() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let account = workshop.connect(ada, "Studio", "stored-code").await;
    let grant = sealed(&db.pool, account.id).await.unwrap();

    let other = prism3d::SettingsKey::from_hex(&"6b".repeat(32));
    let checked = |replace| prism3d::checked_settings_key(&db.pool, other.clone(), replace);
    assert!(checked(false).await.unwrap().is_none());
    assert_eq!(sealed(&db.pool, account.id).await.unwrap(), grant);
    workshop
        .action(ada, "test", &account, StatusCode::NO_CONTENT)
        .await;

    assert!(checked(true).await.unwrap().is_some());
    assert!(sealed(&db.pool, account.id).await.is_none());
    assert!(checked(false).await.unwrap().is_some());
}

#[tokio::test]
async fn a_failed_replacement_key_write_keeps_the_original_prusa_grant_usable() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let account = workshop.connect(ada, "Studio", "stored-code").await;
    let grant = sealed(&db.pool, account.id).await.unwrap();
    reject_key_adoption(&db.pool).await;

    let different = prism3d::SettingsKey::from_hex(&"6b".repeat(32));
    let error = match prism3d::checked_settings_key(&db.pool, different, true).await {
        Err(error) => error,
        Ok(_) => panic!("key adoption must fail while its write is refused"),
    };
    let code = error.as_database_error().and_then(|error| error.code());
    assert_eq!(
        code.as_deref(),
        Some(match db.pool.engine() {
            printer_service::database::Engine::Postgres => "23514",
            printer_service::database::Engine::Sqlite => "1811",
        })
    );
    assert_eq!(sealed(&db.pool, account.id).await.unwrap(), grant);
    workshop
        .action(ada, "test", &account, StatusCode::NO_CONTENT)
        .await;
}

async fn reject_key_adoption(pool: &Pool) {
    match pool {
        Pool::Postgres(pool) => sqlx::raw_sql(
            "create function refuse_adoption() returns trigger language plpgsql as $$
              begin raise check_violation; end $$;
             create trigger refuse_adoption before update on ai_settings_key_check
             for each row execute function refuse_adoption()",
        )
        .execute(pool)
        .await
        .map(drop),
        Pool::Sqlite(pool) => sqlx::raw_sql(
            "create trigger refuse_adoption before update on ai_settings_key_check
             begin select raise(abort, 'fixture refuses key adoption'); end;",
        )
        .execute(pool)
        .await
        .map(drop),
    }
    .unwrap();
}
