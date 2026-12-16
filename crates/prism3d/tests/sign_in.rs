use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use axum::Router;
use axum::extract::Query;
use axum::extract::State;
use axum::routing::get;
use axum::routing::post;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use common::App;
use common::Database;
use common::Options;
use jsonwebtoken::Algorithm;
use jsonwebtoken::EncodingKey;
use jsonwebtoken::Header;
use prism3d::NewProvider;
use rsa::PrivateKey;
use rsa::pkcs8::EncodePrivateKey;
use rsa::traits::PublicKeyParts;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

mod common;

#[derive(Clone, Default)]
struct Issuer {
    nonce: Arc<Mutex<Option<String>>>,
    n: String,
    e: String,
    pem: String,
    issuer: String,
}

#[derive(Deserialize)]
struct AuthorizeQuery {
    nonce: String,
    code_challenge: String,
}

#[derive(Deserialize)]
struct TokenForm {
    code: String,
    code_verifier: String,
}

fn issuer_router(issuer: Issuer) -> Router {
    Router::new()
        .route(
            "/.well-known/openid-configuration",
            get(|State(issuer): State<Issuer>| async move {
                axum::Json(serde_json::json!({
                    "issuer": issuer.issuer,
                    "authorization_endpoint": format!("{}/authorize", issuer.issuer),
                    "token_endpoint": format!("{}/token", issuer.issuer),
                    "jwks_uri": format!("{}/jwks", issuer.issuer),
                }))
            }),
        )
        .route(
            "/jwks",
            get(|State(issuer): State<Issuer>| async move {
                axum::Json(serde_json::json!({
                    "keys": [{
                        "kty": "RSA",
                        "kid": "test",
                        "alg": "RS256",
                        "n": issuer.n,
                        "e": issuer.e,
                    }]
                }))
            }),
        )
        .route(
            "/authorize",
            get(
                |State(issuer): State<Issuer>, Query(query): Query<AuthorizeQuery>| async move {
                    assert!(!query.code_challenge.is_empty());
                    *issuer.nonce.lock().expect("nonce") = Some(query.nonce);
                    StatusNoContent
                },
            ),
        )
        .route("/token", post(issue_token))
        .route(
            "/oauth/token",
            post(
                |axum::extract::Form(form): axum::extract::Form<TokenForm>| async move {
                    assert_eq!(form.code, "good-code");
                    assert!(!form.code_verifier.is_empty());
                    axum::Json(serde_json::json!({"access_token": "oauth-access"}))
                },
            ),
        )
        .route(
            "/oauth/user",
            get(|| async { axum::Json(serde_json::json!({"id": 7, "login": "ada"})) }),
        )
        .with_state(issuer)
}

/// Answers the code exchange with an ID token for the recorded nonce, or a broken one.
async fn issue_token(
    State(issuer): State<Issuer>,
    axum::extract::Form(form): axum::extract::Form<TokenForm>,
) -> axum::Json<Value> {
    assert!(!form.code_verifier.is_empty());
    let nonce = issuer
        .nonce
        .lock()
        .expect("nonce")
        .clone()
        .expect("nonce recorded");
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some("test".to_string());
    let exp = if form.code == "expired" {
        1
    } else {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 600
    };
    let aud = if form.code == "no-aud" {
        None
    } else {
        Some("client-id")
    };
    let token = if form.code == "bad-sig" {
        "not.a.jwt".to_string()
    } else {
        jsonwebtoken::encode(
            &header,
            &IdToken {
                sub: "user-1",
                iss: &issuer.issuer,
                aud,
                exp,
                nonce: &nonce,
                name: "Ada",
            },
            &EncodingKey::from_rsa_pem(issuer.pem.as_bytes()).expect("pem"),
        )
        .expect("sign")
    };
    axum::Json(serde_json::json!({"id_token": token, "access_token": "access"}))
}

struct StatusNoContent;

impl axum::response::IntoResponse for StatusNoContent {
    fn into_response(self) -> axum::response::Response {
        axum::http::StatusCode::NO_CONTENT.into_response()
    }
}

#[derive(Serialize)]
struct IdToken<'a> {
    sub: &'a str,
    iss: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    aud: Option<&'a str>,
    exp: u64,
    nonce: &'a str,
    name: &'a str,
}

fn header_cookie(headers: &axum::http::HeaderMap, name: &str) -> String {
    headers
        .get_all("set-cookie")
        .iter()
        .find_map(|value| {
            let value = value.to_str().ok()?;
            let prefix = format!("{name}=");
            value
                .strip_prefix(&prefix)?
                .split(';')
                .next()
                .map(|cookie| format!("{name}={cookie}"))
        })
        .expect("cookie")
}

async fn provider_id(pool: &PgPool) -> uuid::Uuid {
    sqlx::query_scalar("select id from identity_providers where protocol = 'oidc'")
        .fetch_one(pool)
        .await
        .expect("oidc provider")
}

const SECRET: &str = "client-secret-not-for-pages";

/// The issuer's signing key, as PEM and as the JWKS modulus and exponent.
struct SigningKey {
    pem: String,
    n: String,
    e: String,
}

/// One RSA key for every test in this file: generating one is slow, and it holds no state.
fn signing_key() -> &'static SigningKey {
    static KEY: OnceLock<SigningKey> = OnceLock::new();
    KEY.get_or_init(|| {
        let private = PrivateKey::new(&mut getrandom::SysRng, 2048).expect("test key");
        SigningKey {
            pem: private
                .to_pkcs8_pem(rsa::pkcs8::LineEnding::LF)
                .expect("pem")
                .to_string(),
            n: URL_SAFE_NO_PAD.encode(private.n().to_be_bytes()),
            e: URL_SAFE_NO_PAD.encode(private.e().to_be_bytes()),
        }
    })
}

/// Starts the fake OIDC/OAuth issuer and returns its base URL.
async fn start_issuer() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let key = signing_key();
    let issuer = Issuer {
        nonce: Arc::new(Mutex::new(None)),
        n: key.n.clone(),
        e: key.e.clone(),
        pem: key.pem.clone(),
        issuer: url.clone(),
    };
    tokio::spawn(async move {
        axum::serve(listener, issuer_router(issuer)).await.unwrap();
    });
    url
}

fn oidc_provider(name: &str, issuer_url: &str, client_id: &str, secret: &str) -> NewProvider {
    NewProvider {
        name: name.to_string(),
        protocol: "oidc".to_string(),
        issuer_url: Some(issuer_url.to_string()),
        authorize_url: None,
        token_url: None,
        user_url: None,
        scope: None,
        response_mode: "query".to_string(),
        client_id: client_id.to_string(),
        client_secret: secret.to_string(),
        enabled: true,
    }
}

/// The app with the bootstrapped "Workshop" OIDC provider, served by a fake issuer.
struct Workshop {
    app: App,
    issuer: String,
    provider: Uuid,
}

async fn workshop_with(db: &Database, options: Options) -> Workshop {
    let issuer = start_issuer().await;
    let mut provider = oidc_provider("Workshop", &issuer, "client-id", SECRET);
    provider.scope = Some("openid".to_string());
    let inserted = prism3d::bootstrap_provider(&db.pool, &provider)
        .await
        .expect("bootstrap");
    assert!(inserted);
    Workshop {
        app: common::serve_with(&db.pool, options).await,
        provider: provider_id(&db.pool).await,
        issuer,
    }
}

/// The Workshop app with sign-in already required, and the issuer's `user-1` linked to a profile.
async fn signed_in_workshop(db: &Database) -> Workshop {
    signed_in_workshop_with(db, Options::default()).await
}

/// At a bare address no passkey is offered, so /login goes straight to the only provider.
async fn signed_in_bare_workshop(db: &Database) -> Workshop {
    let options = Options {
        bare_address: true,
        ..Options::default()
    };
    signed_in_workshop_with(db, options).await
}

async fn signed_in_workshop_with(db: &Database, options: Options) -> Workshop {
    let workshop = workshop_with(db, options).await;
    require_sign_in(&db.pool).await;
    link(&db.pool, &workshop.issuer, "user-1").await;
    workshop
}

/// A profile named Ada, linked to `subject` at `issuer`.
async fn link(pool: &PgPool, issuer: &str, subject: &str) -> Uuid {
    let profile = Uuid::new_v4();
    sqlx::query("insert into profiles (id, name) values ($1, 'Ada')")
        .bind(profile)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into profile_sign_ins (issuer, subject, profile_id, provider_name) \
         values ($1, $2, $3, 'Workshop')",
    )
    .bind(issuer)
    .bind(subject)
    .bind(profile)
    .execute(pool)
    .await
    .unwrap();
    profile
}

async fn require_sign_in(pool: &PgPool) {
    sqlx::query("update sign_in_policy set required = true")
        .execute(pool)
        .await
        .unwrap();
}

async fn fetch(url: String, cookie: Option<&str>) -> reqwest::Response {
    let mut request = common::client().get(url);
    if let Some(cookie) = cookie {
        request = request.header("cookie", cookie);
    }
    request.send().await.unwrap()
}

async fn send_json(url: String, cookie: Option<&str>, body: &Value) -> reqwest::Response {
    let mut request = common::client().post(url).json(body);
    if let Some(cookie) = cookie {
        request = request.header("cookie", cookie);
    }
    request.send().await.unwrap()
}

async fn set_required(app: &App, cookie: Option<&str>, required: bool) -> u16 {
    let url = format!("{}/api/sign-in-policy", app.url);
    let body = json!({ "required": required });
    send_json(url, cookie, &body).await.status().as_u16()
}

async fn set_enabled(app: &App, id: Uuid, cookie: Option<&str>, enabled: bool) -> u16 {
    let url = format!("{}/api/identity-providers/{id}", app.url);
    let body = json!({ "enabled": enabled });
    send_json(url, cookie, &body).await.status().as_u16()
}

fn location(response: &reqwest::Response) -> String {
    response
        .headers()
        .get("location")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string()
}

/// The `state` an authorize URL carries back to the callback.
fn state_of(authorize: &str) -> String {
    let state = authorize
        .split("state=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap();
    urlencoding::decode(state).unwrap().into_owned()
}

/// Visits the issuer from a sign-in start, as a browser would, so it records the nonce.
/// Returns the callback state and the login cookie.
async fn authorize(start: &reqwest::Response) -> (String, String) {
    let authorize = location(start);
    common::client().get(&authorize).send().await.unwrap();
    (
        state_of(&authorize),
        header_cookie(start.headers(), "prism3d_login"),
    )
}

/// Adds the `<Forge>` OAuth provider and returns its id.
async fn add_forge(workshop: &Workshop, cookie: &str) -> String {
    let issuer = &workshop.issuer;
    let body = json!({
        "name": "<Forge>",
        "protocol": "oauth2",
        "authorize_url": format!("{issuer}/oauth/authorize"),
        "token_url": format!("{issuer}/oauth/token"),
        "user_url": format!("{issuer}/oauth/user"),
        "client_id": "oauth-client",
        "client_secret": SECRET
    });
    let url = format!("{}/api/identity-providers", workshop.app.url);
    let created = send_json(url, Some(cookie), &body).await;
    assert_eq!(created.status(), 201);
    let created: Value = created.json().await.unwrap();
    created["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn bootstrap_adds_a_provider_only_when_there_is_none() {
    let db = common::database().await;
    let first = oidc_provider("Workshop", "https://issuer.example", "client-id", SECRET);
    let inserted = prism3d::bootstrap_provider(&db.pool, &first)
        .await
        .expect("bootstrap");
    assert!(inserted);
    let other = oidc_provider("Other", "https://issuer.example", "other", "other-secret");
    let again = prism3d::bootstrap_provider(&db.pool, &other)
        .await
        .expect("bootstrap again");
    assert!(!again);
}

#[tokio::test]
async fn sign_in_starts_off_and_once_on_gates_the_api_and_settings() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = workshop_with(&db, Options::default()).await;
    let open = fetch(format!("{}/api/printers", app.url), None).await;
    assert_eq!(open.status(), 200);
    let required: bool = sqlx::query_scalar("select required from sign_in_policy")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert!(!required);
    assert_eq!(
        set_required(&app, None, true).await,
        403,
        "only someone signed in turns it on"
    );
    let cookie = common::session_cookie(&db.pool, provider).await;
    assert_eq!(set_required(&app, Some(&cookie), true).await, 204);

    let unsigned = fetch(format!("{}/api/printers", app.url), None).await;
    assert_eq!(unsigned.status(), 401);
    let settings = fetch(format!("{}/settings", app.url), None).await;
    assert_eq!(settings.status(), 303);
    assert_eq!(location(&settings), "/login?next=/settings");
}

#[tokio::test]
async fn the_sign_in_choices_name_providers_without_their_client_details() {
    let db = common::database().await;
    let Workshop { app, .. } = signed_in_workshop(&db).await;
    let choices = fetch(format!("{}/api/sign-in", app.url), None).await;
    assert_eq!(choices.status(), 200);
    let choices = choices.text().await.unwrap();
    assert!(choices.contains("Workshop"));
    assert!(!choices.contains(SECRET));
    assert!(!choices.contains("client_secret"));
    assert!(!choices.contains("client_id"));
}

#[tokio::test]
async fn an_unreachable_provider_is_explained_on_a_page_without_the_web_app() {
    let db = common::database().await;
    let Workshop { app, .. } = signed_in_workshop(&db).await;
    let errored = fetch(format!("{}/login?error=unavailable", app.url), None).await;
    assert_eq!(errored.status(), 200);
    let errored = errored.text().await.unwrap();
    assert!(!errored.contains(SECRET));
    assert!(errored.contains("could not be reached"));
    assert!(!errored.contains("id=\"root\""));
}

#[tokio::test]
async fn a_cancelled_sign_in_is_reported_as_denied() {
    let db = common::database().await;
    let Workshop { app, .. } = signed_in_workshop(&db).await;
    let url = format!("{}/login/callback?error=access_denied", app.url);
    let cancelled = fetch(url, None).await;
    assert_eq!(cancelled.status(), 303);
    assert_eq!(location(&cancelled), "/login?error=denied");
}

#[tokio::test]
async fn an_oidc_sign_in_sets_a_session_once_and_cannot_be_replayed() {
    let db = common::database().await;
    let Workshop { app, .. } = signed_in_bare_workshop(&db).await;
    let login = fetch(format!("{}/login", app.url), None).await;
    assert_eq!(login.status(), 303);
    let start = location(&login);
    assert!(start.starts_with("/login/start?"));
    let started = fetch(format!("{}{start}", app.url), None).await;
    assert_eq!(started.status(), 303);
    assert!(!location(&started).contains(SECRET));

    let (state, login_cookie) = authorize(&started).await;
    let callback = format!("{}/login/callback?code=good-code&state={state}", app.url);
    let done = fetch(callback.clone(), Some(&login_cookie)).await;
    assert_eq!(done.status(), 303);
    let replay = fetch(callback, Some(&login_cookie)).await;
    assert_eq!(location(&replay), "/login?error=denied");
    let session = done.headers().get("set-cookie").unwrap().to_str().unwrap();
    assert!(session.starts_with("prism3d_session="));
    assert!(!session.contains(SECRET));
    let cookie = session.split(';').next().unwrap();

    let printers = fetch(format!("{}/api/printers", app.url), Some(cookie)).await;
    assert_eq!(printers.status(), 200);
}

#[tokio::test]
async fn an_unknown_provider_is_reported_as_unavailable_and_keeps_next() {
    let db = common::database().await;
    let Workshop { app, .. } = signed_in_workshop(&db).await;
    let url = format!(
        "{}/login/start?provider={}&next=/settings",
        app.url,
        Uuid::nil()
    );
    let missing = fetch(url, None).await;
    assert_eq!(missing.status(), 303);
    assert_eq!(
        location(&missing),
        "/login?error=unavailable&next=%2Fsettings"
    );
}

#[tokio::test]
async fn a_badly_signed_id_token_is_denied_and_keeps_next() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = signed_in_workshop(&db).await;
    let url = format!("{}/login/start?provider={provider}&next=/settings", app.url);
    let retry = fetch(url, None).await;
    let (state, login_cookie) = authorize(&retry).await;
    let callback = format!("{}/login/callback?code=bad-sig&state={state}", app.url);
    let denied = fetch(callback, Some(&login_cookie)).await;
    assert_eq!(denied.status(), 303);
    assert_eq!(location(&denied), "/login?error=denied&next=%2Fsettings");
}

#[tokio::test]
async fn the_session_check_lets_in_whoever_the_api_lets_in() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = workshop_with(&db, Options::default()).await;
    let url = format!("{}/api/session/check", app.url);
    assert_eq!(fetch(url.clone(), None).await.status(), 204);

    require_sign_in(&db.pool).await;
    assert_eq!(fetch(url.clone(), None).await.status(), 401);
    let forged = "prism3d_session=forged";
    assert_eq!(fetch(url.clone(), Some(forged)).await.status(), 401);
    let cookie = common::session_cookie(&db.pool, provider).await;
    assert_eq!(fetch(url.clone(), Some(&cookie)).await.status(), 204);

    sqlx::query("update identity_providers set enabled = false")
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(fetch(url, Some(&cookie)).await.status(), 401);
}

#[tokio::test]
async fn a_profile_check_requires_a_session_even_in_an_open_workshop() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = workshop_with(&db, Options::default()).await;
    let url = format!("{}/api/session/check?require_profile=true", app.url);
    let check = |cookie: Option<String>| {
        let mut request = common::client()
            .get(&url)
            .header("X-Prism3D-Profile", Uuid::nil().to_string());
        if let Some(cookie) = cookie {
            request = request.header("Cookie", cookie);
        }
        request.send()
    };
    let refused = check(None).await.expect("response");
    assert_eq!(refused.status(), 401);
    assert!(!refused.headers().contains_key("X-Prism3D-Profile"));

    let cookie = common::session_cookie(&db.pool, provider).await;
    let profile = sqlx::query_scalar::<_, Uuid>("select id from profiles where name = 'Ada'")
        .fetch_one(&db.pool)
        .await
        .expect("signed-in profile");
    let accepted = check(Some(cookie)).await.expect("response");
    assert_eq!(accepted.status(), 204);
    assert_eq!(accepted.headers()["X-Prism3D-Profile"], profile.to_string());
}

#[tokio::test]
async fn the_last_enabled_provider_cannot_be_disabled_while_sign_in_is_required() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = signed_in_workshop(&db).await;
    let cookie = common::session_cookie(&db.pool, provider).await;
    assert_eq!(set_enabled(&app, provider, Some(&cookie), false).await, 409);
}

#[tokio::test]
async fn the_login_page_lists_every_provider_escaped_and_keeps_next() {
    let db = common::database().await;
    let workshop = signed_in_workshop(&db).await;
    add_forge(
        &workshop,
        &common::session_cookie(&db.pool, workshop.provider).await,
    )
    .await;
    let page = fetch(format!("{}/login?next=/printers", workshop.app.url), None).await;
    assert_eq!(page.status(), 200);
    let html = page.text().await.unwrap();
    assert!(html.contains("Workshop"));
    assert!(html.contains("&lt;Forge&gt;"));
    assert!(html.contains("next=%2Fprinters"));
    assert!(!html.contains("id=\"root\""));
    assert!(!html.contains(SECRET));
}

#[tokio::test]
async fn the_provider_list_shows_every_provider_without_secrets() {
    let db = common::database().await;
    let workshop = signed_in_workshop(&db).await;
    let cookie = common::session_cookie(&db.pool, workshop.provider).await;
    add_forge(&workshop, &cookie).await;
    let url = format!("{}/api/identity-providers", workshop.app.url);
    let listed = fetch(url, Some(&cookie)).await;
    assert_eq!(listed.status(), 200);
    let listed = listed.text().await.unwrap();
    assert!(listed.contains("Workshop"));
    assert!(listed.contains("<Forge>"));
    assert!(!listed.contains(SECRET));
    assert!(!listed.contains("client_secret"));
}

#[tokio::test]
async fn provider_presets_are_shown_only_to_a_signed_in_caller() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = signed_in_workshop(&db).await;
    let url = format!("{}/api/identity-presets", app.url);
    let presets = fetch(
        url.clone(),
        Some(&common::session_cookie(&db.pool, provider).await),
    )
    .await;
    assert_eq!(presets.status(), 200);
    let presets = presets.text().await.unwrap();
    assert!(presets.contains("Google"));
    assert!(presets.contains("Apple"));
    assert!(presets.contains("GitHub"));
    assert!(presets.contains("https://accounts.google.com"));
    assert!(!presets.contains(SECRET));
    assert!(!presets.contains("client_secret"));
    let hidden = fetch(url, None).await;
    assert_eq!(hidden.status(), 401);
}

#[tokio::test]
async fn without_a_web_build_settings_says_where_providers_are_edited() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = signed_in_workshop(&db).await;
    let cookie = common::session_cookie(&db.pool, provider).await;
    let screen = fetch(format!("{}/settings", app.url), Some(&cookie)).await;
    assert_eq!(screen.status(), 200);
    let screen = screen.text().await.unwrap();
    assert!(screen.contains("Sign-in providers are edited"));
    assert!(!screen.contains("id=\"root\""));
    assert!(!screen.contains(SECRET));
}

#[tokio::test]
async fn a_web_build_serves_its_app_for_login_and_settings() {
    let db = common::database().await;
    let options = Options {
        workshop_index: Some("<html><body><div id=\"root\"></div></body></html>".to_string()),
        ..Default::default()
    };
    let Workshop { app, provider, .. } = workshop_with(&db, options).await;
    require_sign_in(&db.pool).await;
    let built_login = fetch(format!("{}/login?error=unavailable", app.url), None).await;
    assert_eq!(built_login.status(), 200);
    let built_login = built_login.text().await.unwrap();
    assert!(built_login.contains("id=\"root\""));
    assert!(!built_login.contains("could not be reached"));
    assert!(!built_login.contains(SECRET));
    let cookie = common::session_cookie(&db.pool, provider).await;
    let built_settings = fetch(format!("{}/settings", app.url), Some(&cookie)).await;
    assert_eq!(built_settings.status(), 200);
    let built_settings = built_settings.text().await.unwrap();
    assert!(built_settings.contains("id=\"root\""));
    assert!(!built_settings.contains("Sign-in providers are edited"));
    assert!(!built_settings.contains(SECRET));
}

#[tokio::test]
async fn a_disabled_provider_is_not_offered_and_its_sessions_are_refused() {
    let db = common::database().await;
    let workshop = signed_in_workshop(&db).await;
    let (app, provider) = (&workshop.app, workshop.provider);
    let cookie = common::session_cookie(&db.pool, provider).await;
    add_forge(&workshop, &cookie).await;
    assert_eq!(set_enabled(app, provider, Some(&cookie), false).await, 204);
    let choices = fetch(format!("{}/api/sign-in", app.url), None).await;
    assert_eq!(choices.status(), 200);
    let choices: Value = choices.json().await.unwrap();
    let names: Vec<&str> = choices["providers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|provider| provider["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["<Forge>"]);
    let rejected = fetch(format!("{}/api/printers", app.url), Some(&cookie)).await;
    assert_eq!(rejected.status(), 401);
}

#[tokio::test]
async fn an_unsigned_caller_cannot_add_a_provider_once_sign_in_is_required() {
    let db = common::database().await;
    let Workshop { app, .. } = signed_in_workshop(&db).await;
    let body = json!({
        "name": "nope",
        "protocol": "oidc",
        "issuer_url": "https://issuer.example",
        "client_id": "id",
        "client_secret": "secret"
    });
    let refused = send_json(format!("{}/api/identity-providers", app.url), None, &body).await;
    assert_eq!(refused.status(), 401);
}

#[tokio::test]
async fn an_oauth_sign_in_sets_a_session() {
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    let db = common::database().await;
    let workshop = signed_in_workshop(&db).await;
    let oauth_id = add_forge(
        &workshop,
        &common::session_cookie(&db.pool, workshop.provider).await,
    )
    .await;
    link(&db.pool, &format!("{}/oauth/user", workshop.issuer), "7").await;
    // Exercise both browser requests without sending the login state or cookie over HTTP.
    let router = prism3d::router(workshop.app.state.clone());
    let start = Request::get(format!("/login/start?provider={oauth_id}"))
        .body(Body::empty())
        .unwrap();
    let start = router.clone().oneshot(start).await.unwrap();
    assert_eq!(start.status(), 303);
    let state = state_of(start.headers()["location"].to_str().unwrap());
    let callback = Request::get(format!("/login/callback?code=good-code&state={state}"))
        .header("cookie", header_cookie(start.headers(), "prism3d_login"))
        .body(Body::empty())
        .unwrap();
    let done = router.oneshot(callback).await.unwrap();
    assert_eq!(done.status(), 303);
    assert!(
        done.headers()
            .get("set-cookie")
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("prism3d_session=")
    );
}

#[tokio::test]
async fn the_login_page_fails_when_the_database_is_gone() {
    let db = common::database().await;
    let Workshop { app, .. } = signed_in_workshop(&db).await;
    db.pool.close().await;
    let down = fetch(format!("{}/login", app.url), None).await;
    assert_eq!(down.status(), 500);
}

#[tokio::test]
async fn bootstrap_inserts_one_provider_when_two_starts_overlap() {
    let db = common::database().await;
    let provider = oidc_provider("Workshop", "https://issuer.example", "client", "secret");
    let first = prism3d::bootstrap_provider(&db.pool, &provider);
    let second = prism3d::bootstrap_provider(&db.pool, &provider);
    let (first, second) = tokio::join!(first, second);
    assert!(first.unwrap() ^ second.unwrap());
    let count: i64 = sqlx::query_scalar("select count(*) from identity_providers")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let required: bool = sqlx::query_scalar("select required from sign_in_policy")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert!(!required);
}

/// Adds an OIDC provider through the API and returns its id.
async fn create_provider(app: &App, name: &str, scope: Option<&str>) -> Uuid {
    let mut body = json!({
        "name": name,
        "protocol": "oidc",
        "issuer_url": "https://issuer.example",
        "client_id": "client",
        "client_secret": "secret"
    });
    if let Some(scope) = scope {
        body["scope"] = scope.into();
    }
    let created = send_json(format!("{}/api/identity-providers", app.url), None, &body).await;
    assert_eq!(created.status(), 201);
    let created: Value = created.json().await.unwrap();
    Uuid::parse_str(created["id"].as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn once_on_sign_in_is_turned_off_only_by_a_signed_in_caller() {
    let db = common::database().await;
    let app = common::serve(&db.pool).await;
    let id = create_provider(&app, "Workshop", None).await;
    let cookie = common::session_cookie(&db.pool, id).await;
    assert_eq!(set_required(&app, Some(&cookie), true).await, 204);
    let gated = fetch(format!("{}/settings", app.url), None).await;
    assert_eq!(gated.status(), 303);
    assert_eq!(set_required(&app, None, false).await, 401);

    assert_eq!(set_required(&app, Some(&cookie), false).await, 204);
    let open = fetch(format!("{}/settings", app.url), None).await;
    assert_eq!(open.status(), 200);
    let list = fetch(format!("{}/api/identity-providers", app.url), None).await;
    assert_eq!(list.status(), 200);
    let list = list.text().await.unwrap();
    assert!(list.contains("Workshop"));
    assert!(!list.contains("secret"));
}

#[tokio::test]
async fn a_configured_web_root_serves_its_page_and_asset() {
    let db = common::database().await;
    let root = std::env::temp_dir().join(format!("prism3d-web-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::write(
        root.join("index.html"),
        "<div id=\"configured-root\"></div>",
    )
    .unwrap();
    std::fs::write(root.join("assets/mark.js"), "configured-asset").unwrap();
    let options = Options {
        sessions: prism3d::Sessions::default(),
        workshop_index: std::fs::read_to_string(root.join("index.html")).ok(),
        web_root: root.clone(),
        ..Options::default()
    };
    let app = common::serve_with(&db.pool, options).await;
    // Follows redirects, as a browser would.
    let client = reqwest::Client::new();
    let page = client
        .get(format!("{}/login", app.url))
        .send()
        .await
        .unwrap();
    assert_eq!(page.status(), 200);
    assert!(page.text().await.unwrap().contains("configured-root"));
    let asset = client
        .get(format!("{}/assets/mark.js", app.url))
        .send()
        .await
        .unwrap();
    assert_eq!(asset.status(), 200);
    assert_eq!(asset.text().await.unwrap(), "configured-asset");
    let _ = std::fs::remove_dir_all(&root);
}

async fn scope_of(pool: &PgPool, id: Uuid) -> Option<String> {
    sqlx::query_scalar("select scope from identity_providers where id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn null_clears_a_provider_field_and_leaving_it_out_keeps_it() {
    let db = common::database().await;
    let app = common::serve(&db.pool).await;
    let alpha = create_provider(&app, "Alpha", Some("openid email")).await;
    let beta = create_provider(&app, "Beta", Some("openid email")).await;
    let url = |id| format!("{}/api/identity-providers/{id}", app.url);
    let cleared = send_json(url(alpha), None, &json!({ "scope": null })).await;
    assert_eq!(cleared.status(), 204);
    assert_eq!(scope_of(&db.pool, alpha).await, None);
    let renamed = send_json(url(beta), None, &json!({ "name": "Beta two" })).await;
    assert_eq!(renamed.status(), 204);
    assert_eq!(
        scope_of(&db.pool, beta).await.as_deref(),
        Some("openid email")
    );
}

#[tokio::test]
async fn two_simultaneous_disables_never_lock_everyone_out() {
    let db = common::database().await;
    let app = common::serve(&db.pool).await;
    let alpha = create_provider(&app, "Alpha", Some("openid email")).await;
    let beta = create_provider(&app, "Beta", Some("openid email")).await;
    // With sign-in required, disabling both at once leaves one enabled.
    let (alpha_cookie, beta_cookie) = (
        common::session_cookie(&db.pool, alpha).await,
        common::session_cookie(&db.pool, beta).await,
    );
    assert_eq!(set_required(&app, Some(&alpha_cookie), true).await, 204);
    for _ in 0..20 {
        let (a, b) = tokio::join!(
            set_enabled(&app, alpha, Some(&beta_cookie), false),
            set_enabled(&app, beta, Some(&alpha_cookie), false)
        );
        let enabled: i64 =
            sqlx::query_scalar("select count(*) from identity_providers where enabled")
                .fetch_one(&db.pool)
                .await
                .unwrap();
        assert_eq!(enabled, 1, "statuses {a} and {b}");
        sqlx::query("update identity_providers set enabled = true")
            .execute(&db.pool)
            .await
            .unwrap();
    }
}

// The proxy sends a signed-out browser opening a filament page here, with the page's path and
// query as typed (docker/Caddyfile). Sign-in must come back to the same search.
#[tokio::test]
async fn a_page_opened_signed_out_returns_after_sign_in_with_its_search() {
    let db = common::database().await;
    let Workshop { app, .. } = signed_in_bare_workshop(&db).await;

    let page = format!(
        "{}/login/return/filament/catalog?q=bambu+basic&material=PLA",
        app.url
    );
    let sent = fetch(page, None).await;
    assert_eq!(sent.status(), 303);
    assert_eq!(
        location(&sent),
        "/login?next=%2Ffilament%2Fcatalog%3Fq%3Dbambu%2Bbasic%26material%3DPLA"
    );

    let login = fetch(format!("{}{}", app.url, location(&sent)), None).await;
    assert!(
        location(&login)
            .ends_with("&next=%2Ffilament%2Fcatalog%3Fq%3Dbambu%2Bbasic%26material%3DPLA"),
        "{}",
        location(&login)
    );

    let plain = fetch(format!("{}/login/return/filament", app.url), None).await;
    assert_eq!(location(&plain), "/login?next=%2Ffilament");

    // Another site is never a place to return to.
    let elsewhere = fetch(format!("{}/login/return//evil.example/", app.url), None).await;
    assert_eq!(location(&elsewhere), "/login?next=%2F");
}

/// Posts the join form: a code, a chosen name, and the provider to sign in with.
async fn join(app: &App, provider: Uuid, code: &str, name: &str) -> reqwest::Response {
    common::client()
        .post(format!("{}/login/join", app.url))
        .form(&[
            ("code", code),
            ("name", name),
            ("provider", &provider.to_string()),
            ("next", "/settings"),
        ])
        .send()
        .await
        .unwrap()
}

/// Finishes a sign-in the provider accepted, from its start, as the browser would.
async fn finish(app: &App, started: &reqwest::Response) -> reqwest::Response {
    let (state, login_cookie) = authorize(started).await;
    let callback = format!("{}/login/callback?code=good-code&state={state}", app.url);
    fetch(callback, Some(&login_cookie)).await
}

fn session_of(done: &reqwest::Response) -> String {
    header_cookie(done.headers(), "prism3d_session")
}

async fn create_invite(app: &App, cookie: &str) -> Value {
    let url = format!("{}/api/people/invites", app.url);
    let created = send_json(url, Some(cookie), &json!({})).await;
    assert_eq!(created.status(), 201);
    created.json().await.unwrap()
}

async fn people(app: &App, cookie: Option<&str>) -> Value {
    let listed = fetch(format!("{}/api/people", app.url), cookie).await;
    assert_eq!(listed.status(), 200);
    listed.json().await.unwrap()
}

#[tokio::test]
async fn an_identity_with_no_profile_is_refused_and_asked_for_a_code() {
    let db = common::database().await;
    let Workshop {
        app,
        provider,
        issuer,
    } = workshop_with(&db, Options::default()).await;
    require_sign_in(&db.pool).await;
    link(&db.pool, &issuer, "someone-else").await;

    let url = format!("{}/login/start?provider={provider}&next=/settings", app.url);
    let done = finish(&app, &fetch(url, None).await).await;
    assert_eq!(location(&done), "/login?error=unknown&next=%2Fsettings");
    assert!(done.headers().get("set-cookie").is_none());
}

#[tokio::test]
async fn the_setup_code_makes_the_first_profile_once() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = workshop_with(&db, Options::default()).await;
    require_sign_in(&db.pool).await;
    let code = prism3d::setup_code(&db.pool)
        .await
        .unwrap()
        .expect("setup code");
    let choices: Value = fetch(format!("{}/api/sign-in", app.url), None)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(choices["setup"], true);
    let login = fetch(format!("{}/login", app.url), None).await;
    assert_eq!(login.status(), 200, "the setup form is shown, not skipped");

    let started = join(&app, provider, &code.to_lowercase(), "  Max ").await;
    let done = finish(&app, &started).await;
    assert_eq!(location(&done), "/settings");
    let cookie = session_of(&done);
    let listed = people(&app, Some(&cookie)).await;
    assert_eq!(listed["people"][0]["name"], "Max");
    assert_eq!(listed["people"][0]["sign_ins"], json!(["Workshop"]));
    assert_eq!(listed["you"], listed["people"][0]["id"]);
    let choices: Value = fetch(format!("{}/api/sign-in", app.url), None)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(choices["setup"], false);

    let again = join(&app, provider, &code, "Mallory").await;
    assert_eq!(location(&again), "/login?error=code&next=%2Fsettings");
    assert_eq!(prism3d::setup_code(&db.pool).await.unwrap(), None);
}

#[tokio::test]
async fn an_invite_code_works_once_and_not_after_it_ends_or_is_withdrawn() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = workshop_with(&db, Options::default()).await;
    require_sign_in(&db.pool).await;
    let cookie = common::session_cookie(&db.pool, provider).await;

    let invite = create_invite(&app, &cookie).await;
    let code = invite["code"].as_str().unwrap();
    assert_eq!(
        people(&app, Some(&cookie)).await["invites"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let done = finish(&app, &join(&app, provider, code, "Grace").await).await;
    assert_eq!(location(&done), "/settings");
    let listed = people(&app, Some(&cookie)).await;
    assert_eq!(listed["people"].as_array().unwrap().len(), 2);
    assert_eq!(listed["invites"], json!([]));
    assert!(!listed.to_string().contains(code), "a code is never listed");
    let used = join(&app, provider, code, "Grace").await;
    assert_eq!(location(&used), "/login?error=code&next=%2Fsettings");

    let ended = create_invite(&app, &cookie).await;
    sqlx::query("update join_codes set expires_at = now() - interval '1 second'")
        .execute(&db.pool)
        .await
        .unwrap();
    let late = join(&app, provider, ended["code"].as_str().unwrap(), "Grace").await;
    assert_eq!(location(&late), "/login?error=code&next=%2Fsettings");

    let withdrawn = create_invite(&app, &cookie).await;
    let url = format!(
        "{}/api/people/invites/{}",
        app.url,
        withdrawn["id"].as_str().unwrap()
    );
    let gone = common::client()
        .delete(url)
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(gone.status(), 204);
    let refused = join(&app, provider, withdrawn["code"].as_str().unwrap(), "Grace").await;
    assert_eq!(location(&refused), "/login?error=code&next=%2Fsettings");
}

#[tokio::test]
async fn an_identity_already_linked_signs_in_as_itself_and_leaves_the_code_unused() {
    let db = common::database().await;
    let workshop = signed_in_workshop(&db).await;
    let (app, provider) = (&workshop.app, workshop.provider);
    let cookie = common::session_cookie(&db.pool, provider).await;
    let invite = create_invite(app, &cookie).await;

    let done = finish(
        app,
        &join(app, provider, invite["code"].as_str().unwrap(), "Again").await,
    )
    .await;
    assert_eq!(location(&done), "/settings");
    let listed = people(app, Some(&cookie)).await;
    assert_eq!(
        listed["people"].as_array().unwrap().len(),
        2,
        "no profile was made"
    );
    assert_eq!(
        listed["invites"].as_array().unwrap().len(),
        1,
        "the code is still open"
    );
}

#[tokio::test]
async fn a_name_that_is_blank_or_too_long_is_refused_before_the_provider() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = workshop_with(&db, Options::default()).await;
    let code = prism3d::setup_code(&db.pool)
        .await
        .unwrap()
        .expect("setup code");
    for name in ["   ", &"x".repeat(61)] {
        let refused = join(&app, provider, &code, name).await;
        assert_eq!(location(&refused), "/login?error=name&next=%2Fsettings");
    }
}

/// A session for a new profile linked to `subject` at the Workshop issuer.
async fn signed_in_as(workshop: &Workshop, pool: &PgPool, subject: &str) -> (String, String) {
    let profile = link(pool, &workshop.issuer, subject).await;
    let cookie = prism3d::session_cookie(common::session_key(), workshop.provider, profile);
    (profile.to_string(), format!("prism3d_session={cookie}"))
}

#[tokio::test]
async fn removing_a_profile_ends_its_sessions_and_someone_who_can_sign_in_stays() {
    let db = common::database().await;
    let workshop = workshop_with(&db, Options::default()).await;
    let app = &workshop.app;
    require_sign_in(&db.pool).await;
    let (you, mine) = signed_in_as(&workshop, &db.pool, "ada").await;
    let (other, theirs) = signed_in_as(&workshop, &db.pool, "grace").await;
    let remove = |id: &str| {
        common::client()
            .delete(format!("{}/api/people/{id}", app.url))
            .header("cookie", &mine)
            .send()
    };

    assert_eq!(remove(&other).await.unwrap().status(), 204);
    let printers = format!("{}/api/printers", app.url);
    assert_eq!(fetch(printers.clone(), Some(&theirs)).await.status(), 401);
    assert_eq!(fetch(printers, Some(&mine)).await.status(), 200);
    assert_eq!(remove(&you).await.unwrap().status(), 409);
    assert_eq!(remove(&other).await.unwrap().status(), 404);
}

#[tokio::test]
async fn a_profile_is_not_removed_when_everyone_left_signs_in_with_a_disabled_provider() {
    let db = common::database().await;
    let workshop = workshop_with(&db, Options::default()).await;
    require_sign_in(&db.pool).await;
    let app = &workshop.app;
    let (you, mine) = signed_in_as(&workshop, &db.pool, "ada").await;
    sqlx::query(
        "insert into identity_providers
         (id, name, protocol, enabled, issuer_url, response_mode, client_id, client_secret)
         values ($1, 'Old', 'oidc', false, 'https://old.example', 'query', 'id', 'secret')",
    )
    .bind(Uuid::new_v4())
    .execute(&db.pool)
    .await
    .unwrap();
    let stranded = link(&db.pool, "https://old.example", "grace").await;
    let remove = |id: String| {
        common::client()
            .delete(format!("{}/api/people/{id}", app.url))
            .header("cookie", &mine)
            .send()
    };

    assert_eq!(remove(you).await.unwrap().status(), 409);
    assert_eq!(remove(stranded.to_string()).await.unwrap().status(), 204);
}

#[tokio::test]
async fn setup_codes_are_replaced_at_each_start_and_end_once_someone_is_in() {
    let db = common::database().await;
    let first = prism3d::setup_code(&db.pool).await.unwrap().expect("first");
    let second = prism3d::setup_code(&db.pool)
        .await
        .unwrap()
        .expect("second");
    assert_ne!(first, second);
    assert_eq!(first.len(), 14, "{first}");
    assert!(
        first
            .chars()
            .all(|c| c == '-' || "ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(c))
    );
    let left: i64 = sqlx::query_scalar("select count(*) from join_codes")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(left, 1, "only the newest setup code works");
    link(&db.pool, "https://issuer.example", "someone").await;
    assert_eq!(prism3d::setup_code(&db.pool).await.unwrap(), None);
}

#[tokio::test]
async fn a_setup_code_stops_working_once_someone_is_in() {
    let db = common::database().await;
    let Workshop {
        app,
        provider,
        issuer,
    } = workshop_with(&db, Options::default()).await;
    let code = prism3d::setup_code(&db.pool)
        .await
        .unwrap()
        .expect("setup code");
    link(&db.pool, &issuer, "someone-else").await;
    let refused = join(&app, provider, &code, "Mallory").await;
    assert_eq!(location(&refused), "/login?error=code&next=%2Fsettings");
}

#[tokio::test]
async fn without_the_web_app_the_login_page_says_setup_needs_it() {
    let db = common::database().await;
    let Workshop { app, .. } = workshop_with(&db, Options::default()).await;
    require_sign_in(&db.pool).await;
    let page = fetch(format!("{}/login", app.url), None).await;
    assert_eq!(page.status(), 200, "the setup page is shown, not skipped");
    let page = page.text().await.unwrap();
    assert!(page.contains("needs the web app"));
    assert!(
        !page.contains("/login/start"),
        "a provider is not offered when its sign-in could only be refused"
    );
}

#[tokio::test]
async fn while_sign_in_is_off_no_one_can_invite_or_remove_people() {
    let db = common::database().await;
    let Workshop { app, .. } = workshop_with(&db, Options::default()).await;
    let someone = link(&db.pool, "https://issuer.example", "ada").await;
    let invite: Uuid = sqlx::query_scalar(
        "insert into join_codes (id, code_hash, kind, expires_at) \
         values (gen_random_uuid(), 'hash', 'invite', now() + interval '1 day') returning id",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let client = common::client();

    let invited = client
        .post(format!("{}/api/people/invites", app.url))
        .send()
        .await
        .unwrap();
    let withdrawn = client
        .delete(format!("{}/api/people/invites/{invite}", app.url))
        .send()
        .await
        .unwrap();
    let removed = client
        .delete(format!("{}/api/people/{someone}", app.url))
        .send()
        .await
        .unwrap();

    assert_eq!(invited.status(), 403);
    assert_eq!(withdrawn.status(), 403);
    assert_eq!(removed.status(), 403);
    let listed = people(&app, None).await;
    assert_eq!(listed["people"].as_array().unwrap().len(), 1);
    assert_eq!(listed["invites"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_session_from_before_sign_in_was_turned_off_cannot_invite() {
    let db = common::database().await;
    let workshop = signed_in_workshop(&db).await;
    let cookie = common::session_cookie(&db.pool, workshop.provider).await;
    sqlx::query("update sign_in_policy set required = false")
        .execute(&db.pool)
        .await
        .unwrap();

    let invited = send_json(
        format!("{}/api/people/invites", workshop.app.url),
        Some(&cookie),
        &json!({}),
    )
    .await;
    assert_eq!(invited.status(), 403);
    assert!(people(&workshop.app, Some(&cookie)).await["you"].is_null());
}

/// Waits until some connection is waiting on a row lock, which a held removal makes a request
/// do. Postgres does the waiting, in one statement that gives up after ten seconds.
async fn someone_waits_on_a_lock(pool: &PgPool) {
    let mut wait = pool.begin().await.unwrap();
    sqlx::query("set local statement_timeout = '10s'")
        .execute(&mut *wait)
        .await
        .unwrap();
    sqlx::query(
        "do $$ begin \
           while not exists (select 1 from pg_stat_activity \
             where wait_event_type = 'Lock' and datname = current_database()) loop \
             perform pg_stat_clear_snapshot(); \
           end loop; \
         end $$",
    )
    .execute(&mut *wait)
    .await
    .expect("the request waits for the removal");
    wait.commit().await.unwrap();
}

/// What ends while Ada's change is under way.
enum Ending {
    /// Ada's own profile is removed.
    AdaRemoved,
    /// The provider Ada signed in with is disabled.
    ProviderDisabled,
}

/// Sends a change as Ada while the row `ending` changes is held, then lets that change finish.
/// Grace is someone else in the workshop; Linus stays so removals are allowed. `change` gets the
/// workshop URL, Grace's profile and the provider, and returns the request; this returns its
/// status.
async fn under_way_as(
    ending: Ending,
    change: impl FnOnce(&str, &str, Uuid) -> reqwest::RequestBuilder,
) -> (reqwest::StatusCode, Database) {
    let db = common::database().await;
    let workshop = workshop_with(&db, Options::default()).await;
    require_sign_in(&db.pool).await;
    let (ada, cookie) = signed_in_as(&workshop, &db.pool, "ada").await;
    let (grace, _) = signed_in_as(&workshop, &db.pool, "grace").await;
    signed_in_as(&workshop, &db.pool, "linus").await;
    let (hold, end, row) = match ending {
        Ending::AdaRemoved => (
            "select id from profiles where id = $1 for update",
            "delete from profiles where id = $1",
            ada.parse::<Uuid>().unwrap(),
        ),
        Ending::ProviderDisabled => (
            "select id from identity_providers where id = $1 for update",
            "update identity_providers set enabled = false where id = $1",
            workshop.provider,
        ),
    };

    let mut ended = db.pool.begin().await.unwrap();
    sqlx::query(hold)
        .bind(row)
        .execute(&mut *ended)
        .await
        .unwrap();
    let sent = tokio::spawn(
        change(&workshop.app.url, &grace, workshop.provider)
            .header("cookie", cookie)
            .send(),
    );
    someone_waits_on_a_lock(&db.pool).await;
    sqlx::query(end)
        .bind(row)
        .execute(&mut *ended)
        .await
        .unwrap();
    ended.commit().await.unwrap();
    let status = sent.await.unwrap().unwrap().status();
    (status, db)
}

async fn invites(db: &Database) -> i64 {
    sqlx::query_scalar("select count(*) from join_codes where kind = 'invite'")
        .fetch_one(&db.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn an_invite_under_way_is_refused_once_its_makers_provider_is_disabled() {
    let (status, db) = under_way_as(Ending::ProviderDisabled, |url, _, _| {
        common::client().post(format!("{url}/api/people/invites"))
    })
    .await;
    assert_eq!(status, 403);
    assert_eq!(invites(&db).await, 0);
}

#[tokio::test]
async fn turning_sign_in_off_under_way_is_refused_once_its_caller_is_removed() {
    let (status, db) = under_way_as(Ending::AdaRemoved, |url, _, _| {
        common::client()
            .post(format!("{url}/api/sign-in-policy"))
            .json(&json!({ "required": false }))
    })
    .await;
    assert_eq!(status, 403);
    let required: bool = sqlx::query_scalar("select required from sign_in_policy")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert!(required, "the workshop stays closed");
}

#[tokio::test]
async fn an_invite_under_way_is_refused_once_its_maker_is_removed() {
    let (status, db) = under_way_as(Ending::AdaRemoved, |url, _, _| {
        common::client().post(format!("{url}/api/people/invites"))
    })
    .await;
    assert_eq!(status, 403);
    assert_eq!(invites(&db).await, 0);
}

#[tokio::test]
async fn a_removal_under_way_is_refused_once_its_caller_is_removed() {
    let (status, db) = under_way_as(Ending::AdaRemoved, |url, grace, _| {
        common::client().delete(format!("{url}/api/people/{grace}"))
    })
    .await;
    assert_eq!(status, 403);
    let left: i64 = sqlx::query_scalar("select count(*) from profiles")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(left, 2, "Grace and Linus are still in");
}

#[tokio::test]
async fn a_provider_change_under_way_is_refused_once_its_caller_is_removed() {
    let (status, db) = under_way_as(Ending::AdaRemoved, |url, _, provider| {
        common::client()
            .post(format!("{url}/api/identity-providers/{provider}"))
            .json(&json!({ "name": "Renamed" }))
    })
    .await;
    assert_eq!(status, 403);
    let renamed: i64 =
        sqlx::query_scalar("select count(*) from identity_providers where name = 'Renamed'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(renamed, 0, "the provider keeps its name");
}

#[tokio::test]
async fn a_provider_added_under_way_is_refused_once_its_caller_is_removed() {
    let (status, db) = under_way_as(Ending::AdaRemoved, |url, _, _| {
        common::client()
            .post(format!("{url}/api/identity-providers"))
            .json(&json!({
                "name": "Another",
                "protocol": "oidc",
                "issuer_url": "https://issuer.example",
                "client_id": "prism3d",
                "client_secret": SECRET,
            }))
    })
    .await;
    assert_eq!(status, 403);
    let providers: i64 = sqlx::query_scalar("select count(*) from identity_providers")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(providers, 1, "no provider is added");
}
