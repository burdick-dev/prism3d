// These are long end-to-end scenarios. They are split by behavior once the tests share one
// harness; until then this file is exempt from the function length limit.
#![allow(clippy::too_many_lines)]

use std::sync::Arc;
use std::sync::Mutex;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use axum::Router;
use axum::extract::Query;
use axum::extract::State;
use axum::routing::get;
use axum::routing::post;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::Algorithm;
use jsonwebtoken::EncodingKey;
use jsonwebtoken::Header;
use prism3d::AppState;
use prism3d::NewProvider;
use rsa::PrivateKey;
use rsa::pkcs8::EncodePrivateKey;
use rsa::traits::PublicKeyParts;
use serde::Deserialize;
use serde::Serialize;
use sqlx::PgPool;
use testcontainers::ContainerAsync;
use testcontainers::GenericImage;
use testcontainers::ImageExt;
use testcontainers::core::IntoContainerPort;
use testcontainers::core::WaitFor;
use testcontainers::runners::AsyncRunner;

struct Database {
    _container: ContainerAsync<GenericImage>,
    pool: PgPool,
}

async fn database() -> Database {
    let container = GenericImage::new("postgres", "17-alpine")
        .with_exposed_port(5432.tcp())
        .with_wait_for(WaitFor::message_on_stderr(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_USER", "postgres")
        .with_env_var("POSTGRES_PASSWORD", "postgres")
        .with_env_var("POSTGRES_DB", "postgres")
        .start()
        .await
        .expect("start disposable postgres");
    let port = container
        .get_host_port_ipv4(5432)
        .await
        .expect("postgres port");
    let url = format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres");
    let pool = connect_when_ready(&url).await;
    prism3d::migrate(&pool).await.expect("migrate");
    Database {
        _container: container,
        pool,
    }
}

async fn connect_when_ready(url: &str) -> PgPool {
    let mut last_error = None;
    for _ in 0..20 {
        match PgPool::connect(url).await {
            Ok(pool) => return pool,
            Err(error) => {
                last_error = Some(error);
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
        }
    }
    panic!("postgres did not accept connections: {last_error:?}");
}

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
        .route(
            "/token",
            post(
                |State(issuer): State<Issuer>,
                 axum::extract::Form(form): axum::extract::Form<TokenForm>| async move {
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
                },
            ),
        )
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

#[tokio::test]
async fn sign_in_accepts_oidc_and_oauth_and_rejects_an_unsigned_printer_call() {
    let db = database().await;
    let private = PrivateKey::new(&mut getrandom::SysRng, 2048).expect("test key");
    let pem = private
        .to_pkcs8_pem(rsa::pkcs8::LineEnding::LF)
        .expect("pem")
        .to_string();
    let n = URL_SAFE_NO_PAD.encode(private.n().to_be_bytes());
    let e = URL_SAFE_NO_PAD.encode(private.e().to_be_bytes());

    let issuer_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let issuer_port = issuer_listener.local_addr().unwrap().port();
    let issuer_url = format!("http://127.0.0.1:{issuer_port}");
    let issuer = Issuer {
        nonce: Arc::new(Mutex::new(None)),
        n,
        e,
        pem,
        issuer: issuer_url.clone(),
    };
    tokio::spawn(async move {
        axum::serve(issuer_listener, issuer_router(issuer))
            .await
            .unwrap();
    });

    let app_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let app_port = app_listener.local_addr().unwrap().port();
    let public_url = format!("http://127.0.0.1:{app_port}");
    let secret = "client-secret-not-for-pages";
    let inserted = prism3d::bootstrap_provider(
        &db.pool,
        &NewProvider {
            name: "Workshop".to_string(),
            protocol: "oidc".to_string(),
            issuer_url: Some(issuer_url.clone()),
            authorize_url: None,
            token_url: None,
            user_url: None,
            scope: Some("openid".to_string()),
            response_mode: "query".to_string(),
            client_id: "client-id".to_string(),
            client_secret: secret.to_string(),
            enabled: true,
        },
    )
    .await
    .expect("bootstrap");
    assert!(inserted);
    let again = prism3d::bootstrap_provider(
        &db.pool,
        &NewProvider {
            name: "Other".to_string(),
            protocol: "oidc".to_string(),
            issuer_url: Some("https://issuer.example".to_string()),
            authorize_url: None,
            token_url: None,
            user_url: None,
            scope: None,
            response_mode: "query".to_string(),
            client_id: "other".to_string(),
            client_secret: "other-secret".to_string(),
            enabled: true,
        },
    )
    .await
    .expect("bootstrap again");
    assert!(!again);

    let state = AppState {
        pool: db.pool.clone(),
        session_key: Arc::new(disposable_session_key()),
        public_url: public_url.clone(),
        http: reqwest::Client::new(),
        sessions: prism3d::Sessions::default(),
        workshop_index: None,
        web_root: std::path::PathBuf::from("web/dist"),
    };
    let browser = prism3d::router(state.clone());
    tokio::spawn(async move {
        axum::serve(app_listener, prism3d::router(state))
            .await
            .unwrap();
    });

    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();

    let open = client
        .get(format!("{public_url}/api/printers"))
        .send()
        .await
        .unwrap();
    assert_eq!(open.status(), 200);
    let required: bool = sqlx::query_scalar("select required from sign_in_policy")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert!(!required);
    let turned_on = client
        .post(format!("{public_url}/api/sign-in-policy"))
        .json(&serde_json::json!({"required": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(turned_on.status(), 204);

    let unsigned = client
        .get(format!("{public_url}/api/printers"))
        .send()
        .await
        .unwrap();
    assert_eq!(unsigned.status(), 401);

    let settings = client
        .get(format!("{public_url}/settings"))
        .send()
        .await
        .unwrap();
    assert_eq!(settings.status(), 303);
    assert_eq!(
        settings
            .headers()
            .get("location")
            .unwrap()
            .to_str()
            .unwrap(),
        "/login?next=/settings"
    );

    let choices = client
        .get(format!("{public_url}/api/sign-in"))
        .send()
        .await
        .unwrap();
    assert_eq!(choices.status(), 200);
    let choices = choices.text().await.unwrap();
    assert!(choices.contains("Workshop"));
    assert!(!choices.contains(secret));
    assert!(!choices.contains("client_secret"));
    assert!(!choices.contains("client_id"));

    let errored = client
        .get(format!("{public_url}/login?error=unavailable"))
        .send()
        .await
        .unwrap();
    assert_eq!(errored.status(), 200);
    let errored = errored.text().await.unwrap();
    assert!(!errored.contains(secret));
    assert!(errored.contains("could not be reached"));
    assert!(!errored.contains("id=\"root\""));

    let cancelled = client
        .get(format!("{public_url}/login/callback?error=access_denied"))
        .send()
        .await
        .unwrap();
    assert_eq!(cancelled.status(), 303);
    assert_eq!(
        cancelled
            .headers()
            .get("location")
            .unwrap()
            .to_str()
            .unwrap(),
        "/login?error=denied"
    );

    let login = client
        .get(format!("{public_url}/login"))
        .send()
        .await
        .unwrap();
    assert_eq!(login.status(), 303);
    let start = login.headers().get("location").unwrap().to_str().unwrap();
    assert!(start.starts_with("/login/start?"));

    let started = client
        .get(format!("{public_url}{start}"))
        .send()
        .await
        .unwrap();
    assert_eq!(started.status(), 303);
    let authorize = started
        .headers()
        .get("location")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(!authorize.contains(secret));
    client.get(&authorize).send().await.unwrap();

    let state = authorize
        .split("state=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap();
    let state = urlencoding::decode(state).unwrap();
    let login_cookie = header_cookie(started.headers(), "prism3d_login");
    let callback = format!("{public_url}/login/callback?code=good-code&state={state}");
    let done = client
        .get(&callback)
        .header("cookie", &login_cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(done.status(), 303);
    let replay = client
        .get(&callback)
        .header("cookie", &login_cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(
        replay.headers().get("location").unwrap().to_str().unwrap(),
        "/login?error=denied"
    );
    let session = done.headers().get("set-cookie").unwrap().to_str().unwrap();
    assert!(session.starts_with("prism3d_session="));
    assert!(!session.contains(secret));
    let cookie = session.split(';').next().unwrap();

    let missing = client
        .get(format!(
            "{public_url}/login/start?provider={}&next=/settings",
            uuid::Uuid::nil()
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 303);
    assert_eq!(
        missing.headers().get("location").unwrap().to_str().unwrap(),
        "/login?error=unavailable&next=%2Fsettings"
    );
    let retry = client
        .get(format!(
            "{public_url}/login/start?provider={}&next=/settings",
            provider_id(&db.pool).await
        ))
        .send()
        .await
        .unwrap();
    let authorize = retry
        .headers()
        .get("location")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    client.get(&authorize).send().await.unwrap();
    let state = authorize
        .split("state=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap();
    let state = urlencoding::decode(state).unwrap();
    let denied = client
        .get(format!(
            "{public_url}/login/callback?code=bad-sig&state={state}"
        ))
        .header("cookie", header_cookie(retry.headers(), "prism3d_login"))
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), 303);
    assert_eq!(
        denied.headers().get("location").unwrap().to_str().unwrap(),
        "/login?error=denied&next=%2Fsettings"
    );

    let printers = client
        .get(format!("{public_url}/api/printers"))
        .header("cookie", cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(printers.status(), 200);

    let blocked = client
        .post(format!(
            "{public_url}/api/identity-providers/{}",
            provider_id(&db.pool).await
        ))
        .header("cookie", cookie)
        .json(&serde_json::json!({"enabled": false}))
        .send()
        .await
        .unwrap();
    assert_eq!(blocked.status(), 409);

    let created = client
        .post(format!("{public_url}/api/identity-providers"))
        .header("cookie", cookie)
        .json(&serde_json::json!({
            "name": "<Forge>",
            "protocol": "oauth2",
            "authorize_url": format!("{issuer_url}/oauth/authorize"),
            "token_url": format!("{issuer_url}/oauth/token"),
            "user_url": format!("{issuer_url}/oauth/user"),
            "client_id": "oauth-client",
            "client_secret": secret
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), 201);
    let created: serde_json::Value = created.json().await.unwrap();
    let oauth_id = created["id"].as_str().unwrap();

    let page = client
        .get(format!("{public_url}/login?next=/printers"))
        .send()
        .await
        .unwrap();
    assert_eq!(page.status(), 200);
    let html = page.text().await.unwrap();
    assert!(html.contains("Workshop"));
    assert!(html.contains("&lt;Forge&gt;"));
    assert!(html.contains("next=%2Fprinters"));
    assert!(!html.contains("id=\"root\""));
    assert!(!html.contains(secret));

    let listed = client
        .get(format!("{public_url}/api/identity-providers"))
        .header("cookie", cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(listed.status(), 200);
    let listed = listed.text().await.unwrap();
    assert!(listed.contains("Workshop"));
    assert!(listed.contains("<Forge>"));
    assert!(!listed.contains(secret));
    assert!(!listed.contains("client_secret"));

    let presets = client
        .get(format!("{public_url}/api/identity-presets"))
        .header("cookie", cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(presets.status(), 200);
    let presets = presets.text().await.unwrap();
    assert!(presets.contains("Google"));
    assert!(presets.contains("Apple"));
    assert!(presets.contains("GitHub"));
    assert!(presets.contains("https://accounts.google.com"));
    assert!(!presets.contains(secret));
    assert!(!presets.contains("client_secret"));
    let hidden = client
        .get(format!("{public_url}/api/identity-presets"))
        .send()
        .await
        .unwrap();
    assert_eq!(hidden.status(), 401);

    let screen = client
        .get(format!("{public_url}/settings"))
        .header("cookie", cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(screen.status(), 200);
    let screen = screen.text().await.unwrap();
    assert!(screen.contains("Sign-in providers are edited"));
    assert!(!screen.contains("id=\"root\""));
    assert!(!screen.contains(secret));

    let built_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let built_port = built_listener.local_addr().unwrap().port();
    let built_url = format!("http://127.0.0.1:{built_port}");
    let built_state = AppState {
        pool: db.pool.clone(),
        session_key: Arc::new(disposable_session_key()),
        public_url: built_url.clone(),
        http: reqwest::Client::new(),
        sessions: prism3d::Sessions::default(),
        workshop_index: Some("<html><body><div id=\"root\"></div></body></html>".to_string()),
        web_root: std::path::PathBuf::from("web/dist"),
    };
    tokio::spawn(async move {
        axum::serve(built_listener, prism3d::router(built_state))
            .await
            .unwrap();
    });
    let built_login = client
        .get(format!("{built_url}/login?error=unavailable"))
        .send()
        .await
        .unwrap();
    assert_eq!(built_login.status(), 200);
    let built_login = built_login.text().await.unwrap();
    assert!(built_login.contains("id=\"root\""));
    assert!(!built_login.contains("could not be reached"));
    assert!(!built_login.contains(secret));
    let built_settings = client
        .get(format!("{built_url}/settings"))
        .header("cookie", cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(built_settings.status(), 200);
    let built_settings = built_settings.text().await.unwrap();
    assert!(built_settings.contains("id=\"root\""));
    assert!(!built_settings.contains("Sign-in providers are edited"));
    assert!(!built_settings.contains(secret));

    let disabled = client
        .post(format!(
            "{public_url}/api/identity-providers/{}",
            provider_id(&db.pool).await
        ))
        .header("cookie", cookie)
        .json(&serde_json::json!({"enabled": false}))
        .send()
        .await
        .unwrap();
    assert_eq!(disabled.status(), 204);
    let choices = client
        .get(format!("{public_url}/api/sign-in"))
        .send()
        .await
        .unwrap();
    assert_eq!(choices.status(), 200);
    let choices: serde_json::Value = choices.json().await.unwrap();
    let names: Vec<&str> = choices
        .as_array()
        .unwrap()
        .iter()
        .map(|provider| provider["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["<Forge>"]);
    let rejected = client
        .get(format!("{public_url}/api/printers"))
        .header("cookie", cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), 401);

    let refused = client
        .post(format!("{public_url}/api/identity-providers"))
        .json(&serde_json::json!({
            "name": "nope",
            "protocol": "oidc",
            "issuer_url": "https://issuer.example",
            "client_id": "id",
            "client_secret": "secret"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), 401);

    use tower::ServiceExt;
    let start = axum::http::Request::get(format!("/login/start?provider={oauth_id}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let start = browser.clone().oneshot(start).await.unwrap();
    let authorize = start.headers().get("location").unwrap().to_str().unwrap();
    let state = authorize
        .split("state=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap();
    let state = urlencoding::decode(state).unwrap();
    let callback = axum::http::Request::get(format!("/login/callback?code=good-code&state={state}"))
        .header("cookie", header_cookie(start.headers(), "prism3d_login"))
        .body(axum::body::Body::empty())
        .unwrap();
    let done = browser.oneshot(callback).await.unwrap();
    assert_eq!(done.status(), 303);
    assert!(
        done.headers()
            .get("set-cookie")
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("prism3d_session=")
    );

    db.pool.close().await;
    let down = client
        .get(format!("{public_url}/login"))
        .send()
        .await
        .unwrap();
    assert_eq!(down.status(), 500);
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

#[tokio::test]
async fn bootstrap_inserts_one_provider_when_two_starts_overlap() {
    let db = database().await;
    let provider = NewProvider {
        name: "Workshop".to_string(),
        protocol: "oidc".to_string(),
        issuer_url: Some("https://issuer.example".to_string()),
        authorize_url: None,
        token_url: None,
        user_url: None,
        scope: None,
        response_mode: "query".to_string(),
        client_id: "client".to_string(),
        client_secret: "secret".to_string(),
        enabled: true,
    };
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

#[tokio::test]
async fn sign_in_starts_off_and_cannot_turn_on_without_a_provider() {
    let db = database().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let key = Arc::new(disposable_session_key());
    let state = AppState {
        pool: db.pool.clone(),
        session_key: key.clone(),
        public_url: format!("http://127.0.0.1:{port}"),
        http: reqwest::Client::new(),
        sessions: prism3d::Sessions::default(),
        workshop_index: None,
        web_root: std::path::PathBuf::from("web/dist"),
    };
    tokio::spawn(async move {
        axum::serve(listener, prism3d::router(state)).await.unwrap();
    });
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let base = format!("http://127.0.0.1:{port}");

    let settings = client.get(format!("{base}/settings")).send().await.unwrap();
    assert_eq!(settings.status(), 200);
    let blocked = client
        .post(format!("{base}/api/sign-in-policy"))
        .json(&serde_json::json!({"required": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(blocked.status(), 409);

    let created = client
        .post(format!("{base}/api/identity-providers"))
        .json(&serde_json::json!({
            "name": "Workshop",
            "protocol": "oidc",
            "issuer_url": "https://issuer.example",
            "client_id": "client",
            "client_secret": "secret"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), 201);
    let created: serde_json::Value = created.json().await.unwrap();
    let id = created["id"].as_str().unwrap();

    let disabled = client
        .post(format!("{base}/api/identity-providers/{id}"))
        .json(&serde_json::json!({"enabled": false}))
        .send()
        .await
        .unwrap();
    assert_eq!(disabled.status(), 204);
    let still_blocked = client
        .post(format!("{base}/api/sign-in-policy"))
        .json(&serde_json::json!({"required": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(still_blocked.status(), 409);

    let enabled = client
        .post(format!("{base}/api/identity-providers/{id}"))
        .json(&serde_json::json!({"enabled": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(enabled.status(), 204);
    let turned_on = client
        .post(format!("{base}/api/sign-in-policy"))
        .json(&serde_json::json!({"required": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(turned_on.status(), 204);
    let gated = client.get(format!("{base}/settings")).send().await.unwrap();
    assert_eq!(gated.status(), 303);
    let unsigned = client
        .post(format!("{base}/api/sign-in-policy"))
        .json(&serde_json::json!({"required": false}))
        .send()
        .await
        .unwrap();
    assert_eq!(unsigned.status(), 401);

    let cookie = format!(
        "prism3d_session={}",
        prism3d::session_cookie(&key, uuid::Uuid::parse_str(id).unwrap(), "person", "Person")
    );
    let turned_off = client
        .post(format!("{base}/api/sign-in-policy"))
        .header("cookie", cookie)
        .json(&serde_json::json!({"required": false}))
        .send()
        .await
        .unwrap();
    assert_eq!(turned_off.status(), 204);
    let open = client.get(format!("{base}/settings")).send().await.unwrap();
    assert_eq!(open.status(), 200);
    let list = client
        .get(format!("{base}/api/identity-providers"))
        .send()
        .await
        .unwrap();
    assert_eq!(list.status(), 200);
    let list = list.text().await.unwrap();
    assert!(list.contains("Workshop"));
    assert!(!list.contains("secret"));
}

#[tokio::test]
async fn a_configured_web_root_serves_its_page_and_asset() {
    let db = database().await;
    let root = std::env::temp_dir().join(format!("prism3d-web-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::write(
        root.join("index.html"),
        "<div id=\"configured-root\"></div>",
    )
    .unwrap();
    std::fs::write(root.join("assets/mark.js"), "configured-asset").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let state = AppState {
        pool: db.pool.clone(),
        session_key: Arc::new(disposable_session_key()),
        public_url: format!("http://127.0.0.1:{port}"),
        http: reqwest::Client::new(),
        sessions: prism3d::Sessions::default(),
        workshop_index: std::fs::read_to_string(root.join("index.html")).ok(),
        web_root: root.clone(),
    };
    tokio::spawn(async move {
        axum::serve(listener, prism3d::router(state)).await.unwrap();
    });
    let client = reqwest::Client::new();
    let base = format!("http://127.0.0.1:{port}");
    let page = client.get(format!("{base}/login")).send().await.unwrap();
    assert_eq!(page.status(), 200);
    assert!(page.text().await.unwrap().contains("configured-root"));
    let asset = client
        .get(format!("{base}/assets/mark.js"))
        .send()
        .await
        .unwrap();
    assert_eq!(asset.status(), 200);
    assert_eq!(asset.text().await.unwrap(), "configured-asset");
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn a_provider_field_can_be_cleared_and_two_disables_never_lock_everyone_out() {
    let db = database().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let key = Arc::new(disposable_session_key());
    let state = AppState {
        pool: db.pool.clone(),
        session_key: key.clone(),
        public_url: format!("http://127.0.0.1:{port}"),
        http: reqwest::Client::new(),
        sessions: prism3d::Sessions::default(),
        workshop_index: None,
        web_root: std::path::PathBuf::from("web/dist"),
    };
    tokio::spawn(async move {
        axum::serve(listener, prism3d::router(state)).await.unwrap();
    });
    let client = reqwest::Client::new();
    let base = format!("http://127.0.0.1:{port}");
    let mut ids = Vec::new();
    for name in ["Alpha", "Beta"] {
        let created: serde_json::Value = client
            .post(format!("{base}/api/identity-providers"))
            .json(&serde_json::json!({
                "name": name,
                "protocol": "oidc",
                "issuer_url": "https://issuer.example",
                "scope": "openid email",
                "client_id": "client",
                "client_secret": "secret"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        ids.push(uuid::Uuid::parse_str(created["id"].as_str().unwrap()).unwrap());
    }
    let (alpha, beta) = (ids[0], ids[1]);
    let scope = |id| {
        let pool = db.pool.clone();
        async move {
            sqlx::query_scalar::<_, Option<String>>(
                "select scope from identity_providers where id = $1",
            )
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };

    // `null` clears a field; leaving it out keeps it.
    let cleared = client
        .post(format!("{base}/api/identity-providers/{alpha}"))
        .json(&serde_json::json!({"scope": null}))
        .send()
        .await
        .unwrap();
    assert_eq!(cleared.status(), 204);
    assert_eq!(scope(alpha).await, None);
    let renamed = client
        .post(format!("{base}/api/identity-providers/{beta}"))
        .json(&serde_json::json!({"name": "Beta two"}))
        .send()
        .await
        .unwrap();
    assert_eq!(renamed.status(), 204);
    assert_eq!(scope(beta).await.as_deref(), Some("openid email"));

    // With sign-in required, disabling both at once leaves one enabled.
    let on = client
        .post(format!("{base}/api/sign-in-policy"))
        .json(&serde_json::json!({"required": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(on.status(), 204);
    let cookie = |id| {
        format!(
            "prism3d_session={}",
            prism3d::session_cookie(&key, id, "p", "P")
        )
    };
    let disable = |id, signed_by| {
        let request = client
            .post(format!("{base}/api/identity-providers/{id}"))
            .header("cookie", cookie(signed_by))
            .json(&serde_json::json!({"enabled": false}));
        async move { request.send().await.unwrap().status().as_u16() }
    };
    for _ in 0..20 {
        let (a, b) = tokio::join!(disable(alpha, beta), disable(beta, alpha));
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

fn disposable_session_key() -> Vec<u8> {
    let mut key = vec![0; 32];
    getrandom::fill(&mut key).expect("generate a disposable session key");
    key
}
