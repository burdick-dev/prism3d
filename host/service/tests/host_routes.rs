mod support;

use std::path::Path;
use std::time::Duration;

use axum::Router;
use axum::http::{StatusCode, header};
use axum::routing::get;
use prism3d_host::{
    HomeAssistantMonitor, LocalConfig, Reach, SettingsKey, StartupError, bundle_routes,
    host_routes, read_settings_key, settings_routes, supervisor_settings_routes,
};
use prism3d_identity::cookie::Way;
use prism3d_identity::ingress::Ingress;
use reqwest::{Client, Response, redirect};
use support::{PASSKEY, VERSION, database, host, member, session_headers};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use uuid::Uuid;

struct Server {
    client: Client,
    origin: String,
    task: JoinHandle<std::io::Result<()>>,
}

impl Server {
    async fn start(router: Router) -> Self {
        let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", socket.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(socket, router).await });
        let client = Client::builder()
            .no_proxy()
            .redirect(redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        Self {
            client,
            origin,
            task,
        }
    }

    async fn get(&self, path: &str) -> Response {
        self.client
            .get(format!("{}{path}", self.origin))
            .send()
            .await
            .unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[tokio::test]
async fn host_starts_and_serves_sign_in_without_app_tables_or_routes() {
    let database = database().await;
    let mut config = support::config();
    config.settings_key = Some(SettingsKey::from_hex(&"ab".repeat(32)).unwrap());
    let prepared = prism3d_host::prepare_local(
        config,
        database.pool.clone(),
        prism3d_identity::Product::Prism3D,
        "http://localhost".into(),
        Some("<!DOCTYPE html><title>Host fixture</title>".into()),
    )
    .await
    .unwrap();
    let code = prepared
        .setup_code
        .expect("a new installation needs a setup code");
    let enrollment: Uuid = sqlx::query_scalar("select id from join_codes where kind='setup'")
        .fetch_one(&database.pool)
        .await
        .unwrap();
    let setup = prism3d_identity::profiles::good_code(&database.pool, &code)
        .await
        .unwrap();
    assert_eq!(setup, Some(enrollment));
    let monitor = HomeAssistantMonitor::start(&database.pool).await.unwrap();
    let settings = settings_routes(
        &prepared.identity,
        prepared.settings_key,
        Reach::default(),
        monitor,
    );
    let router = host_routes(prepared.identity, Path::new("no-web-build")).merge(settings);
    let server = Server::start(router).await;

    assert_eq!(server.get("/health").await.status(), StatusCode::OK);
    assert_eq!(server.get("/login").await.status(), StatusCode::OK);
    let check = server.get("/api/session/check").await;
    assert_eq!(check.status(), StatusCode::NO_CONTENT);
    assert_eq!(check.headers()["x-prism3d-role"], "guest");
    assert_eq!(
        server.get("/api/ai/providers").await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server.get("/api/settings/home-assistant").await.status(),
        StatusCode::UNAUTHORIZED
    );
    let root = server.get("/").await;
    assert_eq!(root.status(), StatusCode::OK);
    assert_eq!(
        root.headers()[header::CONTENT_TYPE],
        "text/html; charset=utf-8"
    );
}

#[test]
fn local_credentials_are_injected_without_reading_process_environment() {
    let session_key = "ERERERERERERERERERERERERERERERERERERERERERE=";
    let config =
        LocalConfig::read(|name| (name == "PRISM3D_SESSION_KEY").then(|| session_key.to_owned()))
            .expect("session key is the only required credential");
    assert_eq!(config.session_key, [17; 32]);
    assert!(config.providers.is_empty());
    assert!(config.settings_key.is_none());
    assert!(!config.replace_settings_key);
    assert!(matches!(
        LocalConfig::read(|_| None),
        Err(StartupError::SessionKey)
    ));
}

#[test]
fn key_replacement_requires_a_configured_file_even_without_local_sign_in() {
    assert!(matches!(
        read_settings_key(|name| {
            (name == "PRISM3D_SETTINGS_KEY_REPLACE").then(|| "true".to_owned())
        }),
        Err(StartupError::SettingsKeyFile(_))
    ));
}

#[tokio::test]
async fn absent_apps_do_not_serve_their_documents() {
    let database = database().await;
    let server = Server::start(host_routes(
        host(&database.pool).await,
        Path::new("no-web-build"),
    ))
    .await;
    for path in [
        "/filament",
        "/projects",
        "/timelapses",
        "/plate-check/00000000-0000-0000-0000-000000000003",
        "/overlay",
        "/api/printers",
    ] {
        assert_eq!(
            server.get(path).await.status(),
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
    let settings = server.get("/settings?view=profile").await;
    assert_eq!(settings.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        settings.headers()[header::LOCATION],
        "/login?next=%2Fsettings%3Fview%3Dprofile"
    );
}

#[tokio::test]
async fn installed_printer_fallback_does_not_bypass_host_admission() {
    let database = database().await;
    member(&database.pool, &[]).await;
    let mut host = host(&database.pool).await;
    host.web_index = None;
    let root = Path::new("no-web-build");
    let server = Server::start(bundle_routes(
        host,
        root,
        Some(get(|| async { "Printer fixture" })),
        Router::new(),
    ))
    .await;

    let guest = server.get("/").await;
    assert_eq!(guest.status(), StatusCode::OK);
    assert_eq!(
        guest.headers()[header::CONTENT_TYPE],
        "text/plain; charset=utf-8"
    );
    assert_eq!(guest.headers()[header::CACHE_CONTROL], "private, no-store");
    sqlx::query("update sign_in_policy set required=true")
        .execute(&database.pool)
        .await
        .unwrap();
    let signed_out = server.get("/").await;
    assert_eq!(signed_out.status(), StatusCode::SEE_OTHER);
    assert_eq!(signed_out.headers()[header::LOCATION], "/login?next=/");
    let signed_in = server
        .client
        .get(&server.origin)
        .headers(session_headers(Way::Passkey(PASSKEY), VERSION))
        .send()
        .await
        .unwrap();
    assert_eq!(signed_in.status(), StatusCode::OK);
}

#[tokio::test]
async fn installed_printer_documents_keep_their_distinct_http_admission() {
    let database = database().await;
    member(&database.pool, &[]).await;
    let server = Server::start(bundle_routes(
        host(&database.pool).await,
        Path::new("no-web-build"),
        Some(get(|| async { "Printer fixture" })),
        Router::new(),
    ))
    .await;
    let timelapses = server.get("/timelapses").await;
    assert_eq!(timelapses.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        timelapses.headers()[header::LOCATION],
        "/login?next=/timelapses"
    );
    let plate_check = server
        .client
        .get(format!(
            "{}/plate-check/00000000-0000-0000-0000-000000000003",
            server.origin
        ))
        .headers(session_headers(Way::Passkey(PASSKEY), VERSION))
        .send()
        .await
        .unwrap();
    assert_eq!(plate_check.status(), StatusCode::FORBIDDEN);
    let overlay = server.get("/overlay").await;
    assert_eq!(overlay.status(), StatusCode::OK);
    assert_eq!(overlay.headers()["referrer-policy"], "no-referrer");
    assert_eq!(overlay.headers()["x-robots-tag"], "noindex, nofollow");
}

#[tokio::test]
async fn supervisor_settings_need_the_seeded_source_and_do_not_mount_manual_configuration() {
    let database = test_support::postgres().await;
    // The managed monitor can only open sockets to this disposable loopback peer.
    let endpoint = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ingress = Ingress::fixture(endpoint.local_addr().unwrap().port());
    sqlx::raw_sql(include_str!(
        "../../../crates/filament-service/migrations/home-assistant/0037_app_source.sql"
    ))
    .execute(&database.pool)
    .await
    .unwrap();
    sqlx::query("delete from home_assistant_connection")
        .execute(&database.pool)
        .await
        .unwrap();
    let pool = &database.pool;
    let routes =
        || supervisor_settings_routes(pool.clone(), ingress.clone(), None, Reach::default());
    assert!(matches!(routes().await, Err(sqlx::Error::RowNotFound)));
    sqlx::query("insert into home_assistant_connection (url) values ('supervisor')")
        .execute(pool)
        .await
        .unwrap();
    let server = Server::start(routes().await.unwrap()).await;
    for path in ["/api/settings/home-assistant/status", "/api/ai/providers"] {
        assert_eq!(server.get(path).await.status(), StatusCode::UNAUTHORIZED);
    }
    assert_eq!(
        server.get("/api/settings/home-assistant").await.status(),
        StatusCode::NOT_FOUND
    );
}
