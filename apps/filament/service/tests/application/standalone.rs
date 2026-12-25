//! The standalone sign-in host, exercised without Prism3D or an external provider.

use std::cell::{Cell, RefCell};
use std::net::SocketAddr;
use std::process::Command;

use axum::{
    Json, Router,
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use filament_service::{Database, Mode, Settings, StartError, start_with_identity};
use html5ever::tokenizer::{
    BufferQueue, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, states::RawKind,
};
use prism3d_host::StartupError;
use prism3d_identity::{Secrets, cookie, profiles, sign_in};
use reqwest::{Client, Response, Url, header, redirect::Policy};
use serde_json::{Value, json};

use super::migrations::relation_exists;
use crate::support::{self, OwnerDatabase};

#[tokio::test]
async fn standalone_requires_its_own_valid_key_and_provider_file_before_connecting() {
    let run =
        |key: Option<String>, file: Option<String>, settings_key: Option<&str>, replace: bool| {
            let settings_key = settings_key.map(str::to_owned);
            filament_service::run(move |name| match name {
                "FILAMENT_MODE" => Some("standalone".into()),
                "DATABASE_URL" => Some("postgres://[".into()),
                "PRISM3D_FILAMENT_DATABASE_URL" => Some("postgres://unused".into()),
                "PRISM3D_PUBLIC_URL" => Some("http://localhost:18080".into()),
                "PRISM3D_SESSION_KEY" => key.clone(),
                "PRISM3D_PROVIDERS_FILE" => file.clone(),
                "PRISM3D_SETTINGS_KEY_FILE" => settings_key.clone(),
                "PRISM3D_SETTINGS_KEY_REPLACE" => Some(replace.to_string()),
                _ => None,
            })
        };
    for key in [None, Some(STANDARD.encode([0; 31])), Some("bad".into())] {
        assert!(matches!(
            run(key, None, None, false).await,
            Err(StartError::Host(StartupError::SessionKey))
        ));
    }
    let key = Some(STANDARD.encode([0; 32]));
    let error = run(
        key.clone(),
        Some("/nonexistent/providers.toml".into()),
        None,
        false,
    )
    .await;
    assert!(matches!(
        error,
        Err(StartError::Host(StartupError::ProvidersFile(_)))
    ));
    for (file, replace) in [(Some("/nonexistent/settings-key"), false), (None, true)] {
        let error = run(key.clone(), None, file, replace).await;
        assert!(
            matches!(
                error,
                Err(StartError::Host(StartupError::SettingsKeyFile(_)))
            ),
            "{file:?}"
        );
    }
    assert!(matches!(
        run(key, None, None, false).await,
        Err(StartError::HostDatabase(_))
    ));
}

/// The test build's page as a standalone host serves it: marked for that host, under its name.
const STANDALONE_INDEX: &str = r#"<!doctype html><html data-filament-host="standalone"><title>Filament by Prism3D</title><div id="root"></div></html>"#;

#[derive(Default)]
struct LoginShell {
    host: Option<String>,
    title: String,
    links: Vec<String>,
    paragraphs: Vec<String>,
}

#[derive(Clone, Copy)]
enum LoginText {
    Title,
    Paragraph,
}

#[derive(Default)]
struct LoginTokens {
    shell: RefCell<LoginShell>,
    text: Cell<Option<LoginText>>,
}

impl TokenSink for LoginTokens {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        let mut shell = self.shell.borrow_mut();
        match token {
            Token::TagToken(tag) => {
                let tag_name: &str = &tag.name;
                let attribute = |name: &str| {
                    tag.attrs
                        .iter()
                        .find(|attribute| attribute.name.local.as_str() == name)
                        .map(|attribute| attribute.value.to_string())
                };
                match (tag.kind, tag_name) {
                    (TagKind::StartTag, "html") => shell.host = attribute("data-filament-host"),
                    (TagKind::StartTag, "a") => shell.links.extend(attribute("href")),
                    (TagKind::StartTag, "title") => {
                        self.text.set(Some(LoginText::Title));
                        return TokenSinkResult::RawData(RawKind::Rcdata);
                    }
                    (TagKind::StartTag, "p") => {
                        shell.paragraphs.push(String::new());
                        self.text.set(Some(LoginText::Paragraph));
                    }
                    (TagKind::EndTag, "title" | "p") => self.text.set(None),
                    (TagKind::StartTag, "script") => {
                        return TokenSinkResult::RawData(RawKind::ScriptData);
                    }
                    (TagKind::StartTag, "style") => {
                        return TokenSinkResult::RawData(RawKind::Rawtext);
                    }
                    _ => {}
                }
            }
            Token::CharacterTokens(text) => match self.text.get() {
                Some(LoginText::Title) => shell.title.push_str(&text),
                Some(LoginText::Paragraph) => shell.paragraphs.last_mut().unwrap().push_str(&text),
                None => {}
            },
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

fn login_shell(html: &str) -> LoginShell {
    let queue = BufferQueue::default();
    queue.push_back(html.into());
    let tokenizer = Tokenizer::new(LoginTokens::default(), Default::default());
    let _ = tokenizer.feed(&queue);
    tokenizer.end();
    tokenizer.sink.shell.into_inner()
}

fn command(database: &str, mode: &str, action: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_filament-service"))
        .args(["permissions", action])
        .env("DATABASE_URL", database)
        .env("FILAMENT_MODE", mode)
        .output()
        .unwrap()
}

#[tokio::test]
async fn standalone_recovery_command_is_local_to_a_migrated_installation() {
    let db = test_support::postgres().await;
    let host = db.pool.clone().into();
    let run = |action| command(&db.url, "standalone", action);
    assert!(!run("list").status.success());
    prism3d_host::migrate_postgres(&db.pool).await.unwrap();
    assert!(!run("unknown").status.success());
    assert!(!run("recover-admin").status.success());
    sqlx::query("insert into profiles(id,name) values(gen_random_uuid(),'Ada')")
        .execute(&db.pool)
        .await
        .unwrap();
    let list = run("list");
    assert!(list.status.success());
    let roster: Value = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(roster[0]["workshop_role"], "member");
    let recovered = run("recover-admin");
    assert!(recovered.status.success());
    let code = String::from_utf8(recovered.stdout).unwrap();
    assert!(
        profiles::good_code(&host, code.trim())
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        !command(&db.url, "bundled", "recover-admin")
            .status
            .success()
    );

    // The command takes a PostgreSQL Host URL, so a PostgreSQL inventory must be refused.
    let workshop = test_support::postgres().await;
    Database::Postgres(workshop.pool.clone())
        .migrate()
        .await
        .unwrap();
    assert!(
        !command(&workshop.url, "standalone", "list")
            .status
            .success()
    );
}

pub(super) fn provider_routes() -> Router {
    Router::new()
        .route(
            "/token",
            post(|| async { Json(json!({"access_token":"fixture"})) }),
        )
        .route("/me", get(|| async { Json(json!({"sub":"local-ada"})) }))
}

pub(super) fn provider_file(address: SocketAddr) -> String {
    format!(
        r#"[providers.local]
           name = "Local"
           protocol = "oauth2"
           client_id = "filament"
           client_secret_env = "LOCAL_SECRET"
           authorize_url = "http://{address}/authorize"
           token_url = "http://{address}/token"
           user_url = "http://{address}/me""#
    )
}

async fn provider() -> prism3d_identity::Provider {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let file = provider_file(listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, provider_routes()).await.unwrap() });
    let secrets = Secrets {
        env: &|_| Some("fixture".into()),
        ..Secrets::deployment()
    };
    prism3d_identity::read_providers(&file, &secrets)
        .unwrap()
        .remove(0)
}

fn cookie(response: &Response) -> &str {
    response.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
}

pub(super) async fn join(client: &Client, base: &str, code: &str) -> String {
    let choices: Value = client
        .get(format!("{base}/api/sign-in"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(choices["setup"], true);
    assert_eq!(choices["providers"][0]["name"], "Local");
    let start = client
        .post(format!("{base}/login/join"))
        .form(&[
            ("code", code),
            ("name", "Ada"),
            ("provider", choices["providers"][0]["id"].as_str().unwrap()),
            ("next", "/filament/places"),
        ])
        .send()
        .await
        .unwrap();
    let destination = Url::parse(start.headers()[header::LOCATION].to_str().unwrap()).unwrap();
    let (_, state) = destination
        .query_pairs()
        .find(|(key, _)| key == "state")
        .unwrap();
    let callback = || {
        client
            .get(format!("{base}/login/callback"))
            .query(&[("code", "mock"), ("state", state.as_ref())])
            .header(header::COOKIE, cookie(&start))
            .send()
    };
    let done = callback().await.unwrap();
    assert_eq!(done.headers()[header::LOCATION], "/filament/places");
    assert!(
        !callback()
            .await
            .unwrap()
            .headers()
            .contains_key(header::SET_COOKIE)
    );
    cookie(&done).to_owned()
}

#[tokio::test]
async fn the_sign_in_choices_never_carry_the_provider_secret() {
    let db = test_support::postgres().await;
    let inventory = OwnerDatabase::fresh().await;
    let server = host(&db, &inventory, session_key(), vec![provider().await]).await;
    let choices: Value = Client::new()
        .get(format!("{}/api/sign-in", server.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(choices["providers"][0]["name"], "Local");
    assert!(!choices.to_string().contains("fixture")); // allow-text-assert: the secret "fixture" is absent
}

fn settings(db: &OwnerDatabase) -> Settings {
    let mut settings = support::settings(db, "/nonexistent".into());
    settings.public_url = "http://localhost:18080".into();
    settings
}

#[tokio::test]
async fn standalone_waits_for_host_settings_before_initializing_inventory() {
    let (host, inventory) = tokio::join!(test_support::host_database(), OwnerDatabase::fresh());
    sqlx::query("alter table home_assistant_connection rename to unavailable_source")
        .execute(&host.pool)
        .await
        .unwrap();
    let mut settings = settings(&inventory);
    settings.mode = Mode::Standalone;
    settings.catalog = test_support::catalog().into();
    assert!(matches!(
        start_with_identity(&settings, &host.url, session_key(), vec![]).await,
        Err(StartError::Refused(_))
    ));
    assert!(!relation_exists(&inventory.pool, "_sqlx_migrations").await);

    sqlx::query("alter table unavailable_source rename to home_assistant_connection")
        .execute(&host.pool)
        .await
        .unwrap();
    drop(
        start_with_identity(&settings, &host.url, session_key(), vec![])
            .await
            .unwrap(),
    );
}

struct RunningHost {
    base: String,
    server: tokio::task::JoinHandle<Result<(), StartError>>,
}

impl Drop for RunningHost {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn host(
    db: &test_support::Postgres,
    inventory: &OwnerDatabase,
    key: cookie::SessionKey,
    providers: Vec<prism3d_identity::Provider>,
) -> RunningHost {
    let mut settings = settings(inventory);
    assert!(
        start_with_identity(&settings, &db.url, key, vec![])
            .await
            .is_err()
    );
    settings.mode = Mode::Standalone;
    let (listener, router) = start_with_identity(&settings, &db.url, key, providers)
        .await
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(filament_service::serve(listener, router));
    RunningHost { base, server }
}

fn session_key() -> cookie::SessionKey {
    let mut key = [0; 32];
    getrandom::fill(&mut key).unwrap();
    key
}

#[tokio::test]
async fn standalone_settings_requires_a_profile_even_when_inventory_is_open() {
    let (db, inventory) = tokio::join!(test_support::postgres(), OwnerDatabase::fresh());
    let mut settings = settings(&inventory);
    settings.mode = Mode::Standalone;
    settings.web_root = super::web::build();
    let (listener, router) =
        start_with_identity(&settings, &db.url, session_key(), vec![provider().await])
            .await
            .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(filament_service::serve(listener, router));
    let client = Client::builder().redirect(Policy::none()).build().unwrap();
    let page = async |path: &str| {
        let response = client.get(format!("{base}{path}")).send().await.unwrap();
        assert_eq!(response.status(), 200, "{path}");
        response.text().await.unwrap()
    };
    for path in [
        "/filament",
        "/filament/places",
        "/filament/s/K7Q2M",
        "/help",
        "/help/filament/places",
    ] {
        assert_eq!(page(path).await, STANDALONE_INDEX, "{path}");
    }
    let login = login_shell(&page("/login?next=/library").await);
    assert_eq!(login.host.as_deref(), Some("standalone"));
    assert_eq!(login.title, "Filament by Prism3D");
    assert_eq!(login.links, ["/"]);
    let home = client
        .get(format!("{base}{}", login.links[0]))
        .send()
        .await
        .unwrap();
    assert_eq!(home.status(), 303);
    assert_eq!(home.headers()[header::LOCATION], "/filament");
    // A workshop destination must not change what the Filament fallback tells the person.
    let filament_login = login_shell(&page("/login?next=/filament").await);
    assert!(!login.paragraphs.is_empty(), "missing sign-in guidance");
    assert_eq!(login.paragraphs, filament_login.paragraphs);
    let url = format!("{base}/settings?category=filament");
    let denied = client
        .get(&url)
        .header("x-prism3d-role", "admin")
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), 303);
    assert_eq!(
        denied.headers()[header::LOCATION],
        "/login?next=%2Fsettings%3Fcategory%3Dfilament"
    );

    let code = profiles::setup_code(&db.pool.clone().into())
        .await
        .unwrap()
        .unwrap();
    let session = join(&client, &base, &code).await;
    let allowed = client
        .get(&url)
        .header(header::COOKIE, session)
        .send()
        .await
        .unwrap();
    assert_eq!(allowed.status(), 200);
    assert_eq!(
        allowed.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    assert_eq!(allowed.text().await.unwrap(), STANDALONE_INDEX);

    let index = settings.web_root.join("index.html");
    std::fs::write(&index, "<title>Old build</title>").unwrap();
    let error = start_with_identity(&settings, &db.url, session_key(), vec![]).await;
    assert!(matches!(error, Err(StartError::Unmarked)));
    std::fs::write(index, [0xff]).unwrap();
    let error = start_with_identity(&settings, &db.url, session_key(), vec![]).await;
    assert!(matches!(error, Err(StartError::Index(_))));
    std::fs::remove_dir_all(settings.web_root).unwrap();
}

#[tokio::test]
async fn standalone_expired_admin_session_is_never_a_grant() {
    let db = test_support::postgres().await;
    let inventory = OwnerDatabase::fresh().await;
    let key = session_key();
    let server = host(&db, &inventory, key, vec![provider().await]).await;
    let base = &server.base;
    let client = Client::builder().redirect(Policy::none()).build().unwrap();
    let code = profiles::setup_code(&db.pool.clone().into())
        .await
        .unwrap()
        .unwrap();
    let live = join(&client, base, &code).await;
    let (name, value) = live.split_once('=').unwrap();
    let mut expired = cookie::open_session(&key, value).unwrap();
    expired.exp = 0;
    let stale = format!("{name}={}", expired.sealed(&key));
    let places = format!("{base}/api/filament/places");
    for (required, read, write) in [(false, 200, 403), (true, 401, 401)] {
        let response = client
            .post(format!("{base}/api/sign-in-policy"))
            .header(header::COOKIE, &live)
            .json(&json!({"required":required}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 204);
        let get = client
            .get(&places)
            .header(header::COOKIE, &stale)
            .send()
            .await
            .unwrap();
        assert_eq!(get.status(), read);
        let post = client
            .post(&places)
            .header(header::COOKIE, &stale)
            .json(&json!({"kind":"shelf","name":"Store"}))
            .send()
            .await
            .unwrap();
        assert_eq!(post.status(), write);
    }
}

#[tokio::test]
async fn standalone_provider_enrollment_and_required_pages_share_one_session() {
    let db = test_support::postgres().await;
    let host_pool = db.pool.clone().into();
    let inventory = OwnerDatabase::fresh().await;
    let providers = vec![provider().await];
    let key = session_key();
    let mut server = host(&db, &inventory, key, providers.clone()).await;
    let base = &server.base;
    let client = Client::builder().redirect(Policy::none()).build().unwrap();
    let root = client.get(base).send().await.unwrap();
    assert_eq!(root.headers()[header::LOCATION], "/filament");
    let count: i64 = sqlx::query_scalar("select count(*) from join_codes where kind='setup'")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let code = profiles::setup_code(&host_pool).await.unwrap().unwrap();
    let session = join(&client, base, &code).await;
    let policy = client
        .post(format!("{base}/api/sign-in-policy"))
        .header(header::COOKIE, &session)
        .json(&json!({"required": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(policy.status(), 204);
    server.server.abort();
    assert!((&mut server.server).await.unwrap_err().is_cancelled());
    let server = host(&db, &inventory, key, providers.clone()).await;
    let base = &server.base;
    let page = || client.get(format!("{base}/filament/s/12?from=label&view=stock"));
    let help = client.get(format!("{base}/help/filament/places?from=labels"));
    for (request, location) in [
        (
            page(),
            "/login?next=%2Ffilament%2Fs%2F12%3Ffrom%3Dlabel%26view%3Dstock",
        ),
        (
            help,
            "/login?next=%2Fhelp%2Ffilament%2Fplaces%3Ffrom%3Dlabels",
        ),
    ] {
        let denied = request.send().await.unwrap();
        assert_eq!(denied.status(), 303);
        assert_eq!(denied.headers()[header::LOCATION], location);
    }
    // No web build was supplied: a permitted request reaches the file service.
    assert_eq!(
        page()
            .header(header::COOKIE, &session)
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    // A restored issuer keeps the existing account, not its revoked session.
    assert!(sign_in::prepare(&host_pool, &[]).await.unwrap().is_none());
    assert!(
        sign_in::prepare(&host_pool, &providers)
            .await
            .unwrap()
            .is_none()
    );
    let subject: String = sqlx::query_scalar("select subject from profile_sign_ins")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(subject, "local-ada");
    assert_eq!(
        page()
            .header(header::COOKIE, &session)
            .send()
            .await
            .unwrap()
            .status(),
        303
    );
    sqlx::query("alter table sign_in_policy rename to unavailable")
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(page().send().await.unwrap().status(), 500);
}
