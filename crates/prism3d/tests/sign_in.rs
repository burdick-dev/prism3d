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
use html::Page;
use html::texts;
use jsonwebtoken::Algorithm;
use jsonwebtoken::EncodingKey;
use jsonwebtoken::Header;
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
#[path = "sign_in/html.rs"]
mod html;
#[path = "sign_in/pages.rs"]
mod pages;
#[path = "sign_in/permissions.rs"]
mod permissions;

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

/// The app with the "Workshop" OIDC provider in its providers file, served by a fake issuer, and
/// with the "<Forge>" OAuth provider there too when a test asks for it.
struct Workshop {
    app: App,
    issuer: String,
    provider: Uuid,
    providers: Vec<prism3d::Provider>,
}

impl Workshop {
    /// The listed provider named `name`.
    fn listed(&self, name: &str) -> prism3d::Provider {
        self.providers
            .iter()
            .find(|provider| provider.name == name)
            .cloned()
            .expect("listed provider")
    }
}

/// The workshop's providers file, its secrets in environment variables.
fn providers_file(issuer: &str, forge: bool) -> String {
    let mut file = format!(
        "[providers.workshop]\nname = \"Workshop\"\nissuer = \"{issuer}\"\nscope = \"openid\"\n\
         client_id = \"client-id\"\nclient_secret_env = \"WORKSHOP_SECRET\"\n"
    );
    if forge {
        file.push_str(&format!(
            "[providers.forge]\nname = \"<Forge>\"\nprotocol = \"oauth2\"\n\
             authorize_url = \"{issuer}/oauth/authorize\"\ntoken_url = \"{issuer}/oauth/token\"\n\
             user_url = \"{issuer}/oauth/user\"\nclient_id = \"oauth-client\"\n\
             client_secret_env = \"FORGE_SECRET\"\n"
        ));
    }
    file
}

async fn workshop_with(db: &Database, options: Options) -> Workshop {
    workshop_listing(db, options, false).await
}

async fn workshop_listing(db: &Database, options: Options, forge: bool) -> Workshop {
    let issuer = start_issuer().await;
    let providers = common::providers(&providers_file(&issuer, forge), SECRET);
    let options = Options {
        providers: providers.clone(),
        ..options
    };
    let mut workshop = Workshop {
        app: common::serve_with(db, options).await,
        provider: Uuid::nil(),
        providers,
        issuer,
    };
    workshop.provider = workshop.listed("Workshop").id;
    workshop
}

/// The Workshop app listing <Forge> too, with sign-in required and `user-1` linked to a profile.
async fn signed_in_forge_workshop(db: &Database) -> Workshop {
    let workshop = workshop_listing(db, Options::default(), true).await;
    require_sign_in(&db.host_pool).await;
    link(&db.host_pool, &workshop.issuer, "user-1").await;
    workshop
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
    require_sign_in(&db.host_pool).await;
    link(&db.host_pool, &workshop.issuer, "user-1").await;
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

async fn member_cookie(app: &App, provider: Uuid) -> String {
    let id = common::add_profile(app.host_postgres(), "Ada").await;
    linked(app, provider, id).await
}

async fn linked(app: &App, provider: Uuid, profile: Uuid) -> String {
    let issuer = app
        .host
        .providers
        .iter()
        .find(|p| p.id == provider)
        .unwrap()
        .issuer();
    common::linked_cookie(app.host_postgres(), provider, profile, issuer).await
}

async fn admin_cookie(app: &App, provider: Uuid) -> String {
    let id: Uuid = sqlx::query_scalar(
        "insert into profiles(id,name,workshop_role) values(gen_random_uuid(),'Ada','admin') returning id",
    )
    .fetch_one(app.host_postgres())
    .await
    .unwrap();
    linked(app, provider, id).await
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

fn location(response: &reqwest::Response) -> String {
    response
        .headers()
        .get("location")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string()
}

/// An address on this server, as its path and its query's names and values.
fn address(relative: &str) -> (String, Vec<(String, String)>) {
    let url = url::Url::parse("http://workshop.invalid")
        .and_then(|base| base.join(relative))
        .expect("an address");
    (
        url.path().to_string(),
        url.query_pairs().into_owned().collect(),
    )
}

/// Where sign-in with `provider` starts, coming back to `next` afterwards.
fn start_of(provider: Uuid, next: &str) -> (String, Vec<(String, String)>) {
    let pairs = [
        ("provider", provider.to_string()),
        ("next", next.to_string()),
    ];
    (
        "/login/start".to_string(),
        pairs
            .map(|(name, value)| (name.to_string(), value))
            .to_vec(),
    )
}

/// A `Set-Cookie` header as the cookie's name, its value and its attributes.
fn set_cookie(header: &str) -> (&str, &str, Vec<&str>) {
    let mut parts = header.split("; ");
    let (name, value) = parts
        .next()
        .and_then(|pair| pair.split_once('='))
        .expect("a cookie");
    (name, value, parts.collect())
}

/// The session cookie a browser at a plain `http` address is given: kept from scripts and other
/// sites, for the whole workshop, for two weeks.
const SESSION_ATTRIBUTES: [&str; 4] = ["HttpOnly", "SameSite=Lax", "Path=/", "Max-Age=1209600"];

/// The printers the page served without the web app lists: each card's name and its line.
fn printer_cards(page: &Page) -> Vec<(&str, &str)> {
    let names = texts(&page.inside("article", "h2"));
    let lines = texts(&page.inside("article", "p"));
    assert_eq!(names.len(), page.named("article").len());
    names.into_iter().zip(lines).collect()
}

/// What the page served without the web app says below its heading, apart from its cards.
fn workshop_notes(page: &Page) -> Vec<&str> {
    texts(&page.inside("main", "p"))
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

#[tokio::test]
async fn sign_in_starts_off_and_once_on_gates_the_api_and_settings() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = workshop_with(&db, Options::default()).await;
    let open = fetch(format!("{}/api/printers", app.url), None).await;
    assert_eq!(open.status(), 200);
    let required: bool = sqlx::query_scalar("select required from sign_in_policy")
        .fetch_one(&db.host_pool)
        .await
        .unwrap();
    assert!(!required);
    assert_eq!(
        set_required(&app, None, true).await,
        403,
        "only someone signed in turns it on"
    );
    let cookie = admin_cookie(&app, provider).await;
    assert_eq!(set_required(&app, Some(&cookie), true).await, 204);

    let unsigned = fetch(format!("{}/api/printers", app.url), None).await;
    assert_eq!(unsigned.status(), 401);
    let settings = fetch(format!("{}/settings", app.url), None).await;
    assert_eq!(settings.status(), 303);
    assert_eq!(location(&settings), "/login?next=/settings");

    let category = fetch(format!("{}/settings?category=projects", app.url), None).await;
    assert_eq!(category.status(), 303);
    assert_eq!(
        location(&category),
        "/login?next=%2Fsettings%3Fcategory%3Dprojects"
    );
}

#[tokio::test]
async fn the_sign_in_choices_name_providers_without_their_client_details() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = signed_in_workshop(&db).await;
    let choices = fetch(format!("{}/api/sign-in", app.url), None).await;
    assert_eq!(choices.status(), 200);
    let choices = choices.text().await.unwrap();
    assert!(!choices.contains(SECRET));
    // A provider is its id and name and nothing else. The address the page compares itself with
    // is the configured one, not the one it was asked at.
    let choices: Value = serde_json::from_str(&choices).unwrap();
    assert_eq!(
        choices,
        json!({
            "address": app.state.public_url.as_str(),
            "passkeys": true,
            "providers": [{ "id": provider, "name": "Workshop" }],
            "setup": false,
        })
    );
}

#[tokio::test]
async fn an_unreachable_provider_is_explained_on_a_page_without_the_web_app() {
    let db = common::database().await;
    let Workshop { app, .. } = signed_in_workshop(&db).await;
    let errored = fetch(format!("{}/login?error=unavailable", app.url), None).await;
    assert_eq!(errored.status(), 200);
    let errored = errored.text().await.unwrap();
    assert!(!errored.contains(SECRET));
    let page = Page::parse(&errored);
    assert_eq!(
        texts(&page.having("class", "error")),
        ["The provider could not be reached."]
    );
    assert!(page.having("id", "root").is_empty());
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
    let Workshop { app, provider, .. } = signed_in_bare_workshop(&db).await;
    let login = fetch(format!("{}/login", app.url), None).await;
    assert_eq!(login.status(), 303);
    let start = location(&login);
    assert_eq!(address(&start), start_of(provider, "/"));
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
    let (name, value, attributes) = set_cookie(session);
    assert_eq!(name, "prism3d_session");
    assert!(!value.is_empty());
    assert_eq!(attributes, SESSION_ATTRIBUTES);
    assert!(!session.contains(SECRET));
    let cookie = session.split(';').next().unwrap();

    let printers = fetch(format!("{}/api/printers", app.url), Some(cookie)).await;
    assert_eq!(printers.status(), 200);
}

#[tokio::test]
async fn a_form_post_callback_requires_the_starting_browser_and_keeps_the_destination() {
    let db = common::database().await;
    let issuer = start_issuer().await;
    let mut providers = common::providers(&providers_file(&issuer, false), SECRET);
    providers[0].scope = None;
    providers[0].response_mode = "form_post".into();
    let provider = providers[0].id;
    let app = common::serve_with(
        &db,
        Options {
            providers,
            ..Options::default()
        },
    )
    .await;
    link(&db.host_pool, &issuer, "user-1").await;
    require_sign_in(&db.host_pool).await;

    let url = format!("{}/login/start?provider={provider}&next=/settings", app.url);
    let started = fetch(url, None).await;
    let redirect = url::Url::parse(&location(&started)).unwrap();
    let query: std::collections::HashMap<_, _> = redirect.query_pairs().collect();
    assert_eq!(query["response_mode"], "form_post");
    assert_eq!(query["scope"], "openid");
    let (state, cookie) = authorize(&started).await;
    let callback = || {
        common::client()
            .post(format!("{}/login/callback", app.url))
            .form(&[("state", state.as_str()), ("code", "good-code")])
    };
    let denied = callback().send().await.unwrap();
    assert_eq!(location(&denied), "/login?error=denied&next=%2Fsettings");
    assert!(!denied.headers().contains_key("set-cookie"));

    let done = callback().header("cookie", cookie).send().await.unwrap();
    assert_eq!(location(&done), "/settings");
    let signed_in = fetch(
        format!("{}/login?next=/settings", app.url),
        Some(&session_of(&done)),
    )
    .await;
    assert_eq!(location(&signed_in), "/settings");
}

#[tokio::test]
async fn missing_discovery_returns_to_login_without_starting_a_session() {
    let db = common::database().await;
    let issuer = format!("http://{}", common::serve_fake(Router::new()).await);
    let providers = common::providers(&providers_file(&issuer, false), SECRET);
    let provider = providers[0].id;
    let app = common::serve_with(
        &db,
        Options {
            providers,
            ..Options::default()
        },
    )
    .await;
    let url = format!("{}/login/start?provider={provider}&next=/settings", app.url);
    let failed = fetch(url, None).await;
    assert_eq!(failed.status(), 303);
    assert_eq!(
        location(&failed),
        "/login?error=unavailable&next=%2Fsettings"
    );
    assert!(!failed.headers().contains_key("set-cookie"));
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

    require_sign_in(&db.host_pool).await;
    assert_eq!(fetch(url.clone(), None).await.status(), 401);
    let forged = "prism3d_session=forged";
    assert_eq!(fetch(url.clone(), Some(forged)).await.status(), 401);
    let cookie = member_cookie(&app, provider).await;
    assert_eq!(fetch(url.clone(), Some(&cookie)).await.status(), 204);

    let restarted = common::serve(&db).await;
    let url = format!("{}/api/session/check", restarted.url);
    assert_eq!(
        fetch(url, Some(&cookie)).await.status(),
        401,
        "the deployment no longer lists its provider"
    );
}

#[tokio::test]
async fn the_public_filament_api_is_offered_only_while_sign_in_is_required() {
    let db = common::database().await;
    let Workshop { app, .. } = workshop_with(&db, Options::default()).await;
    let url = format!("{}/api/session/public-api", app.url);
    let open = fetch(url.clone(), None).await;
    assert_eq!(open.status(), 404);
    assert_eq!(
        open.headers()["content-type"],
        "application/problem+json",
        "the proxy hands this answer to the API's caller"
    );
    let problem: Value = open.json().await.unwrap();
    assert_eq!(problem["type"], "urn:prism3d:problem:unavailable");
    assert_eq!(problem["status"], 404);
    assert!(problem["instance"].is_null() && problem["errors"].is_null());

    require_sign_in(&db.host_pool).await;
    assert_eq!(
        fetch(url, None).await.status(),
        204,
        "callers bring the filament service's tokens, not a session"
    );
}

#[tokio::test]
async fn the_login_page_lists_every_provider_escaped_and_keeps_next() {
    let db = common::database().await;
    let workshop = signed_in_forge_workshop(&db).await;
    let page = fetch(format!("{}/login?next=/printers", workshop.app.url), None).await;
    assert_eq!(page.status(), 200);
    let html = page.text().await.unwrap();
    assert!(!html.contains(SECRET));
    let page = Page::parse(&html);
    let links: Vec<_> = page
        .named("a")
        .into_iter()
        .map(|link| (link.text.as_str(), address(link.attr("href").unwrap())))
        .collect();
    let forge = workshop.listed("<Forge>").id;
    assert_eq!(
        links,
        vec![
            ("<Forge>", start_of(forge, "/printers")),
            ("Workshop", start_of(workshop.provider, "/printers")),
        ]
    );
    assert!(page.named("forge").is_empty(), "a name is never markup");
    assert!(page.having("id", "root").is_empty());
}

#[tokio::test]
async fn the_provider_list_shows_every_listed_provider_by_name_and_protocol_only() {
    let db = common::database().await;
    let workshop = signed_in_forge_workshop(&db).await;
    let member = member_cookie(&workshop.app, workshop.provider).await;
    let cookie = admin_cookie(&workshop.app, workshop.provider).await;
    let url = format!("{}/api/identity-providers", workshop.app.url);
    assert_eq!(fetch(url.clone(), Some(&member)).await.status(), 403);
    let listed = fetch(url, Some(&cookie)).await;
    assert_eq!(listed.status(), 200);
    let listed: Value = listed.json().await.unwrap();
    let shown: Vec<(&str, &str)> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|provider| {
            (
                provider["name"].as_str().unwrap(),
                provider["protocol"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(shown, vec![("<Forge>", "oauth2"), ("Workshop", "oidc")]);
    let text = listed.to_string();
    for hidden in [
        SECRET,
        "client-id",
        "oauth-client",
        workshop.issuer.as_str(),
    ] {
        assert!(!text.contains(hidden), "{hidden} is not shown");
    }
}

#[tokio::test]
async fn settings_cannot_add_change_or_offer_presets_for_a_provider() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = signed_in_workshop(&db).await;
    let cookie = admin_cookie(&app, provider).await;
    let body = json!({
        "name": "Another",
        "protocol": "oidc",
        "issuer_url": "https://issuer.example",
        "client_id": "prism3d",
        "client_secret": "secret",
        "enabled": false
    });
    let providers = format!("{}/api/identity-providers", app.url);
    let added = send_json(providers.clone(), Some(&cookie), &body).await;
    assert_eq!(added.status(), 405);
    let changed = send_json(format!("{providers}/{provider}"), Some(&cookie), &body).await;
    assert_eq!(changed.status(), 404);
    let presets = fetch(format!("{}/api/identity-presets", app.url), Some(&cookie)).await;
    assert_eq!(presets.status(), 404);
    let listed: Value = fetch(providers, Some(&cookie)).await.json().await.unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["name"], "Workshop");
}

#[tokio::test]
async fn without_a_web_build_settings_says_where_sign_in_is_set() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = signed_in_workshop(&db).await;
    assert_eq!(
        fetch(format!("{}/overlay", app.url), None).await.status(),
        404
    );
    let cookie = member_cookie(&app, provider).await;
    let screen = fetch(format!("{}/settings", app.url), Some(&cookie)).await;
    assert_eq!(screen.status(), 200);
    let screen = screen.text().await.unwrap();
    assert!(!screen.contains(SECRET));
    let page = Page::parse(&screen);
    assert_eq!(texts(&page.named("h1")), ["Settings"]);
    assert_eq!(
        texts(&page.named("p")),
        [
            "Whether sign-in is required is set from the workshop screen. Sign-in providers come \
          from the deployment's providers file."
        ]
    );
    assert!(page.having("id", "root").is_empty());
}

#[tokio::test]
async fn the_public_overlay_never_falls_back_to_the_workshop_printer_list() {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let page = |path: &str| fetch(format!("{}{path}", app.url), None);
    assert_eq!(page("/health").await.status(), 200);
    let empty = Page::parse(&page("/").await.text().await.unwrap());
    assert_eq!(printer_cards(&empty), []);
    assert_eq!(
        workshop_notes(&empty).last(),
        Some(&"No printers connected.")
    );
    crate::machines_sql!(
        &db.pool,
        sqlx::query(
            "insert into printers(id, name, address, status, job_name, job_state) values
             ($1, 'Studio <A>', 'http://printer.invalid', 'connected', 'private.gcode', 'printing'),
             ($2, 'Idle', 'http://other.invalid', 'connected', null, null)"
        )
        .bind(Uuid::new_v4())
        .bind(Uuid::new_v4()),
        execute
    )
    .unwrap();
    let list = Page::parse(&page("/").await.text().await.unwrap());
    assert_eq!(
        printer_cards(&list),
        [
            ("Idle", "connected · No job"),
            ("Studio <A>", "connected · private.gcode (printing)"),
        ]
    );
    assert_eq!(page("/overlay").await.status(), 404);
    require_sign_in(&db.host_pool).await;
    assert_eq!(page("/").await.status(), 303);
    assert_eq!(page("/overlay").await.status(), 404);
}

#[tokio::test]
async fn a_web_build_serves_its_app_for_login_and_settings() {
    let db = common::database().await;
    let index = "<html><body><div id=\"root\"></div></body></html>";
    let options = Options {
        web_root: prism3d::web_root(),
        workshop_index: Some(index.to_string()),
        ..Default::default()
    };
    let Workshop { app, provider, .. } = workshop_with(&db, options).await;
    require_sign_in(&db.host_pool).await;
    let overlay = fetch(format!("{}/overlay?layout=portrait", app.url), None).await;
    assert_eq!(overlay.status(), 200);
    assert_eq!(overlay.headers()["referrer-policy"], "no-referrer");
    assert_eq!(overlay.headers()["cache-control"], "private, no-store");
    assert_eq!(overlay.text().await.unwrap(), index);
    let built_login = fetch(format!("{}/login?error=unavailable", app.url), None).await;
    assert_eq!(built_login.status(), 200);
    let built_login = built_login.text().await.unwrap();
    assert!(!built_login.contains(SECRET));
    let shell = Page::parse(&built_login);
    assert_eq!(shell.having("id", "root").len(), 1);
    assert!(shell.having("class", "error").is_empty());
    assert_eq!(
        texts(&shell.inside("main", "p")).first(),
        Some(&"Sign in to the workshop.")
    );
    for (path, destination) in [
        ("/projects/library", "Library"),
        ("/library/import?source=listing", "Library"),
        ("/projects/", "Library"),
        ("/workspace?add=clip", "Workspace"),
    ] {
        let url = format!(
            "{}/login?stay=1&next={}",
            app.url,
            urlencoding::encode(path)
        );
        let page = Page::parse(&fetch(url, None).await.text().await.unwrap());
        let intro =
            format!("{destination} requires sign-in, even when the rest of the workshop is open.");
        assert_eq!(
            texts(&page.inside("main", "p")).first(),
            Some(&intro.as_str()),
            "{path}"
        );
        let back: Vec<_> = page
            .named("a")
            .into_iter()
            .map(|link| (link.text.as_str(), link.attr("href")))
            .collect();
        assert_eq!(back, [("Back to workshop", Some("/"))]);
    }
    let cookie = member_cookie(&app, provider).await;
    let home = fetch(format!("{}/", app.url), Some(&cookie)).await;
    assert_eq!(home.status(), 200);
    assert_eq!(home.text().await.unwrap(), index);
    let built_settings = fetch(format!("{}/settings", app.url), Some(&cookie)).await;
    assert_eq!(built_settings.status(), 200);
    let built_settings = built_settings.text().await.unwrap();
    assert_eq!(
        built_settings, index,
        "the app, not the page that stands in for it"
    );
    assert!(!built_settings.contains(SECRET));
}

#[tokio::test]
async fn a_provider_the_deployment_stops_listing_is_not_offered_and_its_sessions_are_refused() {
    let db = common::database().await;
    let workshop = signed_in_forge_workshop(&db).await;
    let cookie = member_cookie(&workshop.app, workshop.provider).await;
    let options = Options {
        providers: vec![workshop.listed("<Forge>")],
        ..Options::default()
    };
    let app = common::serve_with(&db, options).await;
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
    let start = format!("{}/login/start?provider={}", app.url, workshop.provider);
    assert_eq!(
        location(&fetch(start, None).await),
        "/login?error=unavailable"
    );
}

#[tokio::test]
async fn an_oauth_sign_in_sets_a_session() {
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    let db = common::database().await;
    let workshop = signed_in_forge_workshop(&db).await;
    let oauth_id = workshop.listed("<Forge>").id;
    link(
        &db.host_pool,
        &format!("{}/oauth/user", workshop.issuer),
        "7",
    )
    .await;
    // Exercise both browser requests without sending the login state or cookie over HTTP.
    let router = workshop.app.router();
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
    let session = done.headers()["set-cookie"].to_str().unwrap();
    let (name, value, attributes) = set_cookie(session);
    assert_eq!(name, "prism3d_session");
    assert!(!value.is_empty());
    assert_eq!(attributes, SESSION_ATTRIBUTES);
}

#[tokio::test]
async fn the_login_page_fails_when_the_host_database_is_gone() {
    let db = common::database().await;
    let Workshop { app, .. } = signed_in_workshop(&db).await;
    db.host_pool.close().await;
    let down = fetch(format!("{}/login", app.url), None).await;
    assert_eq!(down.status(), 500);
}

#[tokio::test]
async fn only_an_admin_can_change_the_sign_in_switch_in_either_mode() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = workshop_with(&db, Options::default()).await;
    let member = member_cookie(&app, provider).await;
    assert_eq!(set_required(&app, Some(&member), true).await, 403);
    let cookie = admin_cookie(&app, provider).await;
    assert_eq!(set_required(&app, Some(&cookie), true).await, 204);
    let gated = fetch(format!("{}/settings", app.url), None).await;
    assert_eq!(gated.status(), 303);
    assert_eq!(set_required(&app, None, false).await, 401);
    assert_eq!(set_required(&app, Some(&member), false).await, 403);

    assert_eq!(set_required(&app, Some(&cookie), false).await, 204);
    let open = fetch(format!("{}/settings", app.url), None).await;
    assert_eq!(open.status(), 303);
    assert_eq!(location(&open), "/login?next=/settings");
    let list = fetch(format!("{}/api/identity-providers", app.url), Some(&cookie)).await;
    assert_eq!(list.status(), 200);
    let list = list.text().await.unwrap();
    assert!(!list.contains(SECRET));
    let list: Value = serde_json::from_str(&list).unwrap();
    assert_eq!(
        list,
        json!([{ "id": provider, "name": "Workshop", "protocol": "oidc" }])
    );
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
    let app = common::serve_with(&db, options).await;
    // Follows redirects, as a browser would.
    let client = reqwest::Client::new();
    let page = client
        .get(format!("{}/login", app.url))
        .send()
        .await
        .unwrap();
    assert_eq!(page.status(), 200);
    let page = Page::parse(&page.text().await.unwrap());
    let roots: Vec<_> = page
        .named("div")
        .into_iter()
        .map(|div| div.attr("id"))
        .collect();
    assert_eq!(roots, [Some("configured-root")]);
    let asset = client
        .get(format!("{}/assets/mark.js", app.url))
        .send()
        .await
        .unwrap();
    assert_eq!(asset.status(), 200);
    assert_eq!(asset.text().await.unwrap(), "configured-asset");
    let _ = std::fs::remove_dir_all(&root);
}

// The proxy sends a signed-out browser opening a filament page here, with the page's path and
// query as typed (deploy/charts/prism3d/Caddyfile). Sign-in must come back to the same search.
#[tokio::test]
async fn a_page_opened_signed_out_returns_after_sign_in_with_its_search() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = signed_in_bare_workshop(&db).await;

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
    assert_eq!(
        address(&location(&login)),
        start_of(provider, "/filament/catalog?q=bambu+basic&material=PLA")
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
        ..
    } = workshop_with(&db, Options::default()).await;
    require_sign_in(&db.host_pool).await;
    link(&db.host_pool, &issuer, "someone-else").await;

    let url = format!("{}/login/start?provider={provider}&next=/settings", app.url);
    let done = finish(&app, &fetch(url, None).await).await;
    assert_eq!(location(&done), "/login?error=unknown&next=%2Fsettings");
    assert!(done.headers().get("set-cookie").is_none());
}

#[tokio::test]
async fn the_setup_code_makes_the_first_profile_once() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = workshop_with(&db, Options::default()).await;
    require_sign_in(&db.host_pool).await;
    let code = prism3d::setup_code(&db.host_store())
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
    assert_eq!(prism3d::setup_code(&db.host_store()).await.unwrap(), None);
}

#[tokio::test]
async fn an_invite_code_works_once_is_never_listed_and_not_after_it_ends_or_is_withdrawn() {
    let db = common::database().await;
    let Workshop { app, provider, .. } = workshop_with(&db, Options::default()).await;
    require_sign_in(&db.host_pool).await;
    let cookie = admin_cookie(&app, provider).await;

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
    assert!(!listed.to_string().contains(code)); // allow-text-assert: proves the invite code is absent from the listing
    let used = join(&app, provider, code, "Grace").await;
    assert_eq!(location(&used), "/login?error=code&next=%2Fsettings");

    let ended = create_invite(&app, &cookie).await;
    sqlx::query("update join_codes set expires_at = now() - interval '1 second'")
        .execute(&db.host_pool)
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
    let cookie = admin_cookie(app, provider).await;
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
    let code = prism3d::setup_code(&db.host_store())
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
    sqlx::query("update profiles set workshop_role='admin' where id=$1")
        .bind(profile)
        .execute(pool)
        .await
        .unwrap();
    let link = sqlx::query_scalar("select link_id from profile_sign_ins where profile_id=$1")
        .bind(profile)
        .fetch_one(pool)
        .await
        .unwrap();
    let cookie =
        prism3d::session_cookie(common::session_key(), workshop.provider, link, profile, 0);
    (profile.to_string(), format!("prism3d_session={cookie}"))
}

#[tokio::test]
async fn removing_a_profile_ends_its_sessions_and_someone_who_can_sign_in_stays() {
    let db = common::database().await;
    let workshop = workshop_with(&db, Options::default()).await;
    let app = &workshop.app;
    require_sign_in(&db.host_pool).await;
    let (you, mine) = signed_in_as(&workshop, &db.host_pool, "ada").await;
    let (other, theirs) = signed_in_as(&workshop, &db.host_pool, "grace").await;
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
async fn a_profile_is_not_removed_when_everyone_left_signs_in_with_a_provider_no_longer_listed() {
    let db = common::database().await;
    let workshop = workshop_with(&db, Options::default()).await;
    require_sign_in(&db.host_pool).await;
    let app = &workshop.app;
    let (you, mine) = signed_in_as(&workshop, &db.host_pool, "ada").await;
    let stranded = link(&db.host_pool, "https://old.example", "grace").await;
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
    let host = db.host_store();
    let first = prism3d::setup_code(&host).await.unwrap().expect("first");
    let second = prism3d::setup_code(&host).await.unwrap().expect("second");
    assert_ne!(first, second);
    assert_eq!(first.len(), 14, "{first}");
    assert!(
        first
            .chars()
            .all(|c| c == '-' || "ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(c))
    );
    let left: i64 = sqlx::query_scalar("select count(*) from join_codes")
        .fetch_one(&db.host_pool)
        .await
        .unwrap();
    assert_eq!(left, 1, "only the newest setup code works");
    link(&db.host_pool, "https://issuer.example", "someone").await;
    assert_eq!(prism3d::setup_code(&host).await.unwrap(), None);
}

#[tokio::test]
async fn a_setup_code_stops_working_once_someone_is_in() {
    let db = common::database().await;
    let Workshop {
        app,
        provider,
        issuer,
        ..
    } = workshop_with(&db, Options::default()).await;
    let code = prism3d::setup_code(&db.host_store())
        .await
        .unwrap()
        .expect("setup code");
    link(&db.host_pool, &issuer, "someone-else").await;
    let refused = join(&app, provider, &code, "Mallory").await;
    assert_eq!(location(&refused), "/login?error=code&next=%2Fsettings");
}

#[tokio::test]
async fn without_the_web_app_the_login_page_says_setup_needs_it() {
    let db = common::database().await;
    let Workshop { app, .. } = workshop_with(&db, Options::default()).await;
    require_sign_in(&db.host_pool).await;
    let page = fetch(format!("{}/login", app.url), None).await;
    assert_eq!(page.status(), 200, "the setup page is shown, not skipped");
    let page = Page::parse(&page.text().await.unwrap());
    assert_eq!(
        texts(&page.having("class", "error")),
        [
            "No one has signed in yet. Signing in with the setup code needs the web app, and this \
          server was started without it."
        ]
    );
    assert!(
        page.named("a").is_empty(),
        "a provider is not offered when its sign-in could only be refused"
    );
}

#[tokio::test]
async fn guests_cannot_see_or_manage_people_in_an_open_workshop() {
    let db = common::database().await;
    let Workshop { app, .. } = workshop_with(&db, Options::default()).await;
    let someone = link(&db.host_pool, "https://issuer.example", "ada").await;
    let invite: Uuid = sqlx::query_scalar(
        "insert into join_codes (id, code_hash, kind, expires_at) \
         values (gen_random_uuid(), 'hash', 'invite', now() + interval '1 day') returning id",
    )
    .fetch_one(&db.host_pool)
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
    assert_eq!(listed["people"], json!([]));
    assert_eq!(listed["invites"], json!([]));
}

#[tokio::test]
async fn opening_a_workshop_preserves_identity_but_does_not_grant_invite_rights() {
    let db = common::database().await;
    let workshop = signed_in_workshop(&db).await;
    let cookie = member_cookie(&workshop.app, workshop.provider).await;
    sqlx::query("update sign_in_policy set required = false")
        .execute(&db.host_pool)
        .await
        .unwrap();

    let invited = send_json(
        format!("{}/api/people/invites", workshop.app.url),
        Some(&cookie),
        &json!({}),
    )
    .await;
    assert_eq!(invited.status(), 403);
    let listed = people(&workshop.app, Some(&cookie)).await;
    assert_eq!(listed["people"].as_array().unwrap().len(), 1);
    assert_eq!(listed["you"], listed["people"][0]["id"]);
    let admin = admin_cookie(&workshop.app, workshop.provider).await;
    create_invite(&workshop.app, &admin).await;
    assert_eq!(
        people(&workshop.app, Some(&cookie)).await["invites"],
        json!([])
    );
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

/// Sends a change as Ada while her profile is held, then removes her. Grace is someone else in the
/// workshop; Linus stays so removals are allowed. `change` gets the workshop URL and Grace's
/// profile, and returns the request; this returns its status.
async fn under_way_as(
    change: impl FnOnce(&str, &str) -> reqwest::RequestBuilder,
) -> (reqwest::StatusCode, Database) {
    let db = common::database().await;
    let workshop = workshop_with(&db, Options::default()).await;
    require_sign_in(&db.host_pool).await;
    let (ada, cookie) = signed_in_as(&workshop, &db.host_pool, "ada").await;
    let (grace, _) = signed_in_as(&workshop, &db.host_pool, "grace").await;
    signed_in_as(&workshop, &db.host_pool, "linus").await;
    let (hold, end, row) = (
        "select id from profiles where id = $1 for update",
        "delete from profiles where id = $1",
        ada.parse::<Uuid>().unwrap(),
    );

    let mut ended = db.host_pool.begin().await.unwrap();
    sqlx::query(hold)
        .bind(row)
        .execute(&mut *ended)
        .await
        .unwrap();
    let sent = tokio::spawn(
        change(&workshop.app.url, &grace)
            .header("cookie", cookie)
            .send(),
    );
    someone_waits_on_a_lock(&db.host_pool).await;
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
        .fetch_one(&db.host_pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn turning_sign_in_off_under_way_is_refused_once_its_caller_is_removed() {
    let (status, db) = under_way_as(|url, _| {
        common::client()
            .post(format!("{url}/api/sign-in-policy"))
            .json(&json!({ "required": false }))
    })
    .await;
    assert_eq!(status, 403);
    let required: bool = sqlx::query_scalar("select required from sign_in_policy")
        .fetch_one(&db.host_pool)
        .await
        .unwrap();
    assert!(required, "the workshop stays closed");
}

#[tokio::test]
async fn an_invite_under_way_is_refused_once_its_maker_is_removed() {
    let (status, db) =
        under_way_as(|url, _| common::client().post(format!("{url}/api/people/invites"))).await;
    assert_eq!(status, 403);
    assert_eq!(invites(&db).await, 0);
}

#[tokio::test]
async fn a_removal_under_way_is_refused_once_its_caller_is_removed() {
    let (status, db) =
        under_way_as(|url, grace| common::client().delete(format!("{url}/api/people/{grace}")))
            .await;
    assert_eq!(status, 403);
    let left: i64 = sqlx::query_scalar("select count(*) from profiles")
        .fetch_one(&db.host_pool)
        .await
        .unwrap();
    assert_eq!(left, 2, "Grace and Linus are still in");
}
