#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "host_routes/storage.rs"]
mod storage;
mod support;

use std::path::Path;
use std::time::Duration;

use axum::Router;
use axum::http::{StatusCode, header};
use axum::routing::get;
use prism3d_contracts::host::configuration_v1::SourceId;
use prism3d_contracts::host::source_bindings_v1::{
    BindingPresence, BindingReadError, SourceBindings, SourceBindingsGrant, bind_source_bindings,
};
use prism3d_home_assistant::place_sensors::{PlaceBindings, PlaceReading, PlaceSensors};
use prism3d_host::{
    HomeAssistantMonitor, LocalConfig, Reach, SettingsKey, StartupError, WorkshopProfile,
    admission, bundle_routes, help_documents, host_routes, read_settings_key, settings_routes,
    supervisor_settings_routes,
};
use prism3d_identity::cookie::Way;
use prism3d_identity::ingress::Ingress;
use prism3d_identity::sign_in::Target;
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
async fn local_host_validation_requires_the_exact_sqlx_history() {
    let database = database().await;
    let pool = &database.pool;
    prism3d_host::migrate(pool).await.unwrap();
    assert!(prism3d_host::validate_local_database(pool).await.unwrap());
    let history: Vec<String> = support::fixture_query!(
        pool,
        query_scalar,
        fetch_all,
        "select description from _sqlx_migrations where success order by version",
    )
    .unwrap();
    assert_eq!(
        history,
        ["host", "release updates", "installation snapshots"]
    );
    support::fixture_query!(
        execute,
        pool,
        "update _sqlx_migrations set checksum = $1",
        &[0_u8][..]
    )
    .unwrap();
    assert!(!prism3d_host::validate_local_database(pool).await.unwrap());
    assert!(prism3d_host::migrate(pool).await.is_err());
    support::fixture_query!(execute, pool, "drop table _sqlx_migrations").unwrap();
    assert!(!prism3d_host::validate_local_database(pool).await.unwrap());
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
    let enrollment: Uuid = support::fixture_query!(
        &database.pool,
        query_scalar,
        fetch_one,
        "select id from join_codes where kind='setup'",
    )
    .unwrap();
    let setup = prism3d_identity::profiles::good_code(&database.pool, &code)
        .await
        .unwrap();
    assert_eq!(setup, Some(enrollment));
    let monitor = HomeAssistantMonitor::start_without_filament(&database.pool)
        .await
        .unwrap();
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
    assert_eq!(
        server.get("/api/settings/release-updates").await.status(),
        StatusCode::FORBIDDEN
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
        "/production",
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
async fn help_serves_the_release_to_guests_and_returns_members_to_their_bookmark() {
    let database = database().await;
    member(&database.pool, &[]).await;
    let host = host(&database.pool).await;
    let index = host.web_index.clone().unwrap();
    let server = Server::start(bundle_routes(
        host,
        Path::new("no-web-build"),
        Some((
            WorkshopProfile::WithoutProjects,
            get(|| async { "Printer fixture" }),
        )),
        Router::new(),
    ))
    .await;
    let bookmark = "/help/filament/places?from=labels&view=all";
    for path in ["/help", bookmark, "/help/other-app/first-3d-print"] {
        let response = server.get(path).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert_eq!(response.text().await.unwrap(), index.as_ref());
    }
    for path in [
        "/help/filament",
        "/help/filament/places/details",
        "/help/assets/missing.js",
        "/help/filament/places%2Ecss",
        "/help/not.an.app/places",
        "/help/filament/not--a-page",
    ] {
        assert_eq!(
            server.get(path).await.status(),
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
    support::fixture_query!(
        execute,
        &database.pool,
        "update sign_in_policy set required=true"
    )
    .unwrap();
    let denied = server.get(bookmark).await;
    assert_eq!(denied.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        denied.headers()[header::LOCATION],
        "/login?next=%2Fhelp%2Ffilament%2Fplaces%3Ffrom%3Dlabels%26view%3Dall"
    );
    let member = |path: &str| {
        server
            .client
            .get(format!("{}{path}", server.origin))
            .headers(session_headers(Way::Passkey(PASSKEY), VERSION))
            .send()
    };
    let login = member(denied.headers()[header::LOCATION].to_str().unwrap())
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::SEE_OTHER);
    assert_eq!(login.headers()[header::LOCATION], bookmark);
    let page = member(bookmark).await.unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(page.text().await.unwrap(), index.as_ref());
}

#[tokio::test]
async fn a_profile_only_release_keeps_help_private_even_when_sign_in_is_optional() {
    let database = database().await;
    member(&database.pool, &[]).await;
    let host = host(&database.pool).await;
    let index = host.web_index.clone().unwrap();
    let server = Server::start(help_documents(admission::admitted_document(
        host,
        Target::Profile,
    )))
    .await;
    let path = "/help/projects/library";
    let guest = server.get(path).await;
    assert_eq!(guest.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        guest.headers()[header::LOCATION],
        "/login?next=%2Fhelp%2Fprojects%2Flibrary"
    );
    assert_eq!(
        server.get("/help/assets/app.js").await.status(),
        StatusCode::NOT_FOUND
    );
    let response = server
        .client
        .get(format!("{}{path}", server.origin))
        .headers(session_headers(Way::Passkey(PASSKEY), VERSION))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    assert_eq!(response.text().await.unwrap(), index.as_ref());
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
        Some((
            WorkshopProfile::WithoutWorkflow,
            get(|| async { "Printer fixture" }),
        )),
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
    assert_eq!(server.get("/help").await.status(), StatusCode::NOT_FOUND);
    support::fixture_query!(
        execute,
        &database.pool,
        "update sign_in_policy set required=true"
    )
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
        Some((
            WorkshopProfile::WithoutWorkflow,
            get(|| async { "Printer fixture" }),
        )),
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
async fn the_workshop_document_routes_follow_the_selected_profile() {
    let database = database().await;
    let root = tempfile::tempdir().unwrap();
    let projects = root.path().join("projects");
    tokio::fs::create_dir(&projects).await.unwrap();
    for name in ["index.html", "with-workflow.html", "without-projects.html"] {
        tokio::fs::write(projects.join(name), name).await.unwrap();
    }
    for (profile, projects_entry) in [
        (WorkshopProfile::WithoutWorkflow, Some("index.html")),
        (WorkshopProfile::WithWorkflow, Some("with-workflow.html")),
        (WorkshopProfile::WithoutProjects, None),
    ] {
        let mut host = host(&database.pool).await;
        if matches!(profile, WorkshopProfile::WithWorkflow) {
            // With no packaged Host entry, even an installed route has no shell to serve.
            host.web_index = None;
        }
        let server = Server::start(bundle_routes(
            host,
            root.path(),
            Some((profile, get(|| async { "Printer fixture" }))),
            Router::new(),
        ))
        .await;
        let response = server.get("/_prism3d/release/projects").await;
        if let Some(entry) = projects_entry {
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.headers()["x-prism3d-document"], "host");
            assert_eq!(response.headers()[header::CONTENT_TYPE], "text/html");
            assert_eq!(response.text().await.unwrap(), entry);
        } else {
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
        }
        assert_eq!(
            server.get("/production").await.status(),
            StatusCode::NOT_FOUND,
        );
    }
}

#[tokio::test]
async fn production_requires_a_current_signed_in_profile_even_in_an_open_workshop() {
    let database = database().await;
    member(&database.pool, &[]).await;
    let host = host(&database.pool).await;
    let index = host.web_index.as_deref().unwrap().to_owned();
    let server = Server::start(bundle_routes(
        host,
        Path::new("no-web-build"),
        Some((
            WorkshopProfile::WithWorkflow,
            get(|| async { "Printer fixture" }),
        )),
        Router::new(),
    ))
    .await;

    let signed_out = server.get("/production?from=bookmark").await;
    assert_eq!(signed_out.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        signed_out.headers()[header::LOCATION],
        "/login?next=%2Fproduction%3Ffrom%3Dbookmark"
    );
    let request = |version| {
        server
            .client
            .get(format!("{}/production", server.origin))
            .headers(session_headers(Way::Passkey(PASSKEY), version))
            .send()
    };
    let signed_in = request(VERSION).await.unwrap();
    assert_eq!(signed_in.status(), StatusCode::OK);
    assert_eq!(
        signed_in.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    assert_eq!(signed_in.text().await.unwrap(), index);

    let revoked = request(VERSION + 1).await.unwrap();
    assert_eq!(revoked.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        revoked.headers()[header::LOCATION],
        "/login?next=%2Fproduction"
    );

    support::close(&database.pool).await;
    assert_eq!(
        request(VERSION).await.unwrap().status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
async fn supervisor_settings_start_with_the_host_baseline_but_do_not_mount_manual_configuration() {
    let database = database().await;
    // The managed monitor can only open sockets to this disposable loopback peer.
    let endpoint = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ingress = Ingress::fixture(endpoint.local_addr().unwrap().port());
    let (grant, _) = bind_source_bindings();
    let routes = supervisor_settings_routes(
        database.pool.clone(),
        ingress,
        None,
        Reach::default(),
        std::sync::Arc::new(NoPlaceBindings),
        grant,
    )
    .await
    .unwrap();
    let server = Server::start(routes).await;
    for path in ["/api/settings/home-assistant/status", "/api/ai/providers"] {
        assert_eq!(server.get(path).await.status(), StatusCode::UNAUTHORIZED);
    }
    assert_eq!(
        server.get("/api/settings/home-assistant").await.status(),
        StatusCode::NOT_FOUND
    );
}

type Answer<'a, T> = std::pin::Pin<Box<dyn Future<Output = T> + Send + 'a>>;

struct NoPlaceBindings;

impl SourceBindings for NoPlaceBindings {
    fn binding_presence<'a>(
        &'a self,
        _: &'a SourceBindingsGrant,
        _: SourceId,
    ) -> Answer<'a, Result<BindingPresence, BindingReadError>> {
        Box::pin(async { Ok(BindingPresence::Clear) })
    }
}

impl PlaceSensors for NoPlaceBindings {
    fn bindings<'a>(&'a self, _: SourceId, _: &'a str) -> Answer<'a, sqlx::Result<PlaceBindings>> {
        Box::pin(async { Ok(PlaceBindings::new()) })
    }

    fn publish<'a>(
        &'a self,
        _: SourceId,
        _: &'a str,
        _: Vec<PlaceReading>,
    ) -> Answer<'a, sqlx::Result<PlaceBindings>> {
        Box::pin(async { Ok(PlaceBindings::new()) })
    }

    fn reset<'a>(&'a self, _: SourceId, _: &'a str) -> Answer<'a, sqlx::Result<PlaceBindings>> {
        Box::pin(async { Ok(PlaceBindings::new()) })
    }

    fn forget(&self, _: SourceId) -> Answer<'_, sqlx::Result<()>> {
        Box::pin(async { Ok(()) })
    }
}
