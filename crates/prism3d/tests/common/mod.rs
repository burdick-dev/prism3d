//! Shared by the integration tests: a disposable Postgres, and the app served on a free port.
//! Each test file uses only part of this, so unused items are expected.
#![allow(dead_code)]

pub mod equipment;
pub mod sse;

use std::sync::Arc;
use std::time::Duration;

use printer_service::{Equipment, Runtime};
use prism3d::AppState;
use prism3d::Sessions;
use prism3d_host::{HostPool, LocalIdentity, WorkshopProfile};
use prism3d_identity::{Host, Product};
use serde_json::Value;
use sqlx::PgPool;

/// Test clients and servers in one test binary must agree on the session key.
pub fn session_key() -> &'static [u8; 32] {
    static KEY: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    KEY.get_or_init(|| {
        let mut key = [0; 32];
        getrandom::fill(&mut key).expect("generate a disposable session key");
        key
    })
}

/// Independent migrated owner databases on disposable Postgres.
pub struct Database {
    _machines: test_support::Postgres,
    _host: test_support::Postgres,
    pub pool: PgPool,
    pub host_pool: PgPool,
    pub host_url: String,
    pub machines_url: String,
}

impl Database {
    pub fn host_store(&self) -> HostPool {
        self.host_pool.clone().into()
    }
}

pub async fn database() -> Database {
    let (machines, host) = tokio::join!(
        test_support::machines_database(),
        test_support::host_database()
    );
    Database {
        pool: machines.pool.clone(),
        host_pool: host.pool.clone(),
        host_url: host.url.clone(),
        machines_url: machines.url.clone(),
        _machines: machines,
        _host: host,
    }
}

/// The app, served on a free local port.
#[derive(Clone)]
pub struct App {
    pub url: String,
    pub host: Host,
    pub state: AppState,
    web_root: std::path::PathBuf,
    ai_reach: prism3d::AiReach,
    home_assistant: prism3d::HomeAssistantMonitor,
    app_routes: AppRoutes,
}

impl App {
    pub fn host_postgres(&self) -> &PgPool {
        self.host
            .pool
            .postgres()
            .expect("the fixture uses PostgreSQL")
    }

    /// Composes a fresh router without the default cookie used by equipment fixtures.
    pub fn router(&self) -> axum::Router {
        let settings = prism3d_host::settings_routes(
            &self.host,
            self.state.settings_key.clone(),
            self.ai_reach.clone(),
            self.home_assistant.clone(),
        );
        prism3d::router(
            self.host.clone(),
            &self.web_root,
            settings,
            self.state.clone(),
            WorkshopProfile::WithoutWorkflow,
            (self.app_routes)(&self.state, &self.host),
        )
    }
}

type AppRoutes = Arc<dyn Fn(&AppState, &Host) -> axum::Router + Send + Sync>;

pub struct Options {
    pub sessions: Sessions,
    pub workshop_index: Option<String>,
    pub web_root: std::path::PathBuf,
    pub filaments: Arc<printer_service::Catalog>,
    pub cameras: prism3d::Cameras,
    /// Serves the workshop at its bare IP address, where browsers offer no passkeys.
    pub bare_address: bool,
    /// The identity providers the deployment lists.
    pub providers: Vec<prism3d::Provider>,
    /// The deployment's settings key, which AI provider keys need.
    pub settings_key: Option<prism3d::SettingsKey>,
    pub prusa: prism3d::prusa::Connector,
    /// Where the native AI providers are: fakes in tests, never the real APIs.
    pub ai_reach: prism3d::AiReach,
    pub app_routes: AppRoutes,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            sessions: Sessions::new(Duration::from_millis(50)),
            workshop_index: None,
            web_root: std::path::PathBuf::from("tests/fixtures/no-web-build"),
            filaments: Arc::default(),
            cameras: prism3d::Cameras::new(Duration::from_millis(50)),
            bare_address: false,
            providers: Vec::new(),
            settings_key: prism3d::SettingsKey::from_hex(&"ab".repeat(32)),
            prusa: prism3d::prusa::Connector::default(),
            app_routes: Arc::new(|_, _| axum::Router::new()),
            ai_reach: prism3d::AiReach {
                endpoints: prism3d::AiEndpoints {
                    anthropic: "http://127.0.0.1:9/v1".to_string(),
                    openai: "http://127.0.0.1:9/v1".to_string(),
                    gemini: "http://127.0.0.1:9/v1beta".to_string(),
                    xai: "http://127.0.0.1:9/v1".to_string(),
                    chatgpt_auth: "http://127.0.0.1:9".to_string(),
                },
                timeout: Duration::from_secs(5),
                most_bytes: 64 * 1024,
            },
        }
    }
}

pub async fn serve(db: &Database) -> App {
    serve_with(db, Options::default()).await
}

/// Starts the default app on a fresh disposable database, without saving any printers.
pub async fn serve_with_database() -> (Database, App) {
    let db = database().await;
    let app = serve(&db).await;
    (db, app)
}

/// Trust only the fixture CA when connecting to loopback Bambu peers.
pub fn bambu_trust() -> prism3d::BambuTrust {
    prism3d::BambuTrust::from_roots([test_support::bambu_ca().certificate_der().into()])
        .expect("the loopback Bambu CA is valid")
}

pub async fn serve_with(db: &Database, options: Options) -> App {
    serve_with_cookie(db, options, None).await
}

pub async fn serve_with_cookie(db: &Database, options: Options, cookie: Option<String>) -> App {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind app");
    let url = format!(
        "http://127.0.0.1:{}",
        listener.local_addr().expect("addr").port()
    );
    let host = Host {
        product: Product::Prism3D,
        pool: db.host_store(),
        session_key: Arc::new(*session_key()),
        // Browsers offer passkeys at localhost, never at a bare IP address.
        public_url: if options.bare_address {
            url.clone()
        } else {
            url.replace("127.0.0.1", "localhost")
        },
        providers: Arc::new(options.providers),
        http: reqwest::Client::new(),
        web_index: options.workshop_index.map(Into::into),
    };
    let identity = Arc::new(LocalIdentity::new(host.clone()));
    let ports = prism3d::printer_ports(
        db.pool.clone(),
        host.pool.clone(),
        reqwest::Client::new(),
        identity.clone(),
    );
    let bambu = bambu_trust();
    let cameras = options.cameras.trusting_bambu(bambu.clone());
    let equipment = Equipment {
        sessions: options
            .sessions
            .trusting_bambu(bambu)
            .seeing(cameras.clone()),
        cameras,
        filaments: options.filaments,
    };
    // Fixtures that need saved sessions running resume them explicitly.
    let printer = Runtime::initialize(ports, equipment)
        .await
        .expect("listen for printer changes");
    let state = AppState {
        pool: db.pool.clone(),
        printer,
        identity,
        public_url: host.public_url.clone(),
        settings_key: options.settings_key.map(Arc::new),
        prusa: options.prusa,
    };
    let (grant, access) = prism3d_contracts::host::source_bindings_v1::bind_source_bindings();
    let home_assistant = prism3d::HomeAssistantMonitor::start_without_filament(&host.pool)
        .await
        .expect("start Home Assistant monitor")
        .with_power_bindings(
            printer_service::power_source_bindings(db.pool.clone(), access),
            grant,
        );
    let app = App {
        url,
        host,
        state,
        web_root: options.web_root,
        home_assistant,
        ai_reach: options.ai_reach,
        app_routes: options.app_routes,
    };
    let router = with_default_cookie(app.router(), cookie);
    tokio::spawn(async move { axum::serve(listener, router).await.expect("serve") });
    app
}

fn with_default_cookie(router: axum::Router, cookie: Option<String>) -> axum::Router {
    let Some(cookie) = cookie else {
        return router;
    };
    let value = axum::http::HeaderValue::from_str(&cookie).unwrap();
    router.layer(axum::middleware::map_request(
        move |mut request: axum::extract::Request| {
            request
                .headers_mut()
                .entry(axum::http::header::COOKIE)
                .or_insert(value.clone());
            async move { request }
        },
    ))
}

/// Waits for the single test printer as the workshop sees it, from the list or a live update.
pub async fn listed_when(app: &App, wait: Duration, ready: impl Fn(&Value) -> bool) -> Value {
    tokio::time::timeout(wait, async {
        // Subscribe first so an update between the snapshot and the wait is buffered.
        let mut stream = sse::Stream::open(app).await;
        let printers: Vec<Value> = reqwest::get(format!("{}/api/printers", app.url))
            .await
            .expect("list printers")
            .error_for_status()
            .expect("printer list response")
            .json()
            .await
            .expect("printer list JSON");
        if let Some(printer) = printers.into_iter().next()
            && ready(&printer)
        {
            return printer;
        }
        stream.find("printer", ready).await
    })
    .await
    .unwrap_or_else(|_| panic!("the printer never reached the expected state within {wait:?}"))
}

/// The providers a providers file lists, with every secret it names read as `secret`.
pub fn providers(file: &str, secret: &str) -> Vec<prism3d::Provider> {
    let env = |_: &str| Some(secret.to_string());
    let disk = |_: &std::path::Path| Ok(secret.to_string());
    prism3d::read_providers(
        file,
        &prism3d::Secrets {
            env: &env,
            file: &disk,
        },
    )
    .expect("providers file")
}

/// One OIDC provider named Test, at an issuer no test reaches.
pub fn test_provider() -> prism3d::Provider {
    let file = "[providers.test]\nname = \"Test\"\nissuer = \"http://127.0.0.1\"\n\
                client_id = \"id\"\nclient_secret_env = \"TEST_SECRET\"\n";
    providers(file, "secret").remove(0)
}

pub async fn add_profile(pool: &PgPool, name: &str) -> uuid::Uuid {
    let profile = uuid::Uuid::new_v4();
    sqlx::query("insert into profiles (id, name) values ($1, $2)")
        .bind(profile)
        .bind(name)
        .execute(pool)
        .await
        .expect("profile");
    profile
}

/// A session cookie for a new profile signed in with `provider`, as the callback would set it.
pub async fn session_cookie(pool: &PgPool, provider: uuid::Uuid) -> String {
    profile_cookie(pool, provider, add_profile(pool, "Ada").await).await
}

pub async fn admin_cookie(pool: &PgPool, provider: uuid::Uuid) -> String {
    let id = add_profile(pool, "Workshop admin").await;
    sqlx::query("update profiles set workshop_role='admin' where id=$1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    profile_cookie(pool, provider, id).await
}

pub async fn profile_cookie(pool: &PgPool, provider: uuid::Uuid, profile: uuid::Uuid) -> String {
    linked_cookie(pool, provider, profile, test_provider().issuer()).await
}

pub async fn linked_cookie(
    pool: &PgPool,
    provider: uuid::Uuid,
    profile: uuid::Uuid,
    issuer: &str,
) -> String {
    let link: uuid::Uuid = sqlx::query_scalar(
        "insert into profile_sign_ins (profile_id, issuer, subject, provider_name)
         values ($1,$2,$1::uuid::text,'Test')
         on conflict (issuer, subject) do update set provider_name='Test' returning link_id",
    )
    .bind(profile)
    .bind(issuer)
    .fetch_one(pool)
    .await
    .unwrap();
    format!(
        "prism3d_session={}",
        prism3d::session_cookie(session_key(), provider, link, profile, 0)
    )
}

pub async fn read_profile_preference(url: &str, cookie: &str) -> serde_json::Value {
    let response = client()
        .get(url)
        .header(reqwest::header::COOKIE, cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK, "GET {url}");
    assert_eq!(
        response.headers()[reqwest::header::CACHE_CONTROL],
        "no-store"
    );
    response.json().await.unwrap()
}

/// A client that reports redirects instead of following them.
pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("client")
}

/// Serves `router` on a free local port and returns its base URL.
pub async fn serve_fake(router: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind fake");
    let url = format!("127.0.0.1:{}", listener.local_addr().expect("addr").port());
    tokio::spawn(async move { axum::serve(listener, router).await.expect("serve fake") });
    url
}
