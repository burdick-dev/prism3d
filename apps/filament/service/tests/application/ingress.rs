//! Exercise the real host and its downstream authorization, substituting only
//! a loopback Supervisor and the socket peer it would present to Axum.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::extract::ConnectInfo;
use axum::extract::ws::WebSocketUpgrade;
use axum::http::{HeaderValue, StatusCode, header};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use filament_service::{Settings, serve, start_home_assistant};
use prism3d_identity::ingress::{Ingress, SUPERVISOR};
use reqwest::{Client, RequestBuilder};
use serde_json::{Value, json};
use tokio::net::TcpListener;

mod assisted;
mod automatic;
mod climate;
mod revocation;
mod storage;

use super::migrations::relation_exists;
use crate::{sensors::Sensors, support::OwnerDatabase};

const MEMBER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const ADMIN: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const BASE: &str = "/api/hassio_ingress/Test-491";
const PERMISSIONS: &str = "/api/session/permissions";
const CLIENTS: &str = "/api/filament/clients";
const PROVIDERS: &str = "/api/ai/providers";
const MODELS: &str = "/api/ai/models/invoice";
const INDEX: &str =
    r#"<html data-filament-host="bundled"><script src="/filament/assets/main.js"></script></html>"#;

/// The build's page as a browser behind ingress gets it: marked for the App, with the ingress
/// path it and its assets are under.
const DOCUMENT: &str = r#"<html data-filament-host="home-assistant" data-ingress-path="/api/hassio_ingress/Test-491"><script src="/api/hassio_ingress/Test-491/filament/assets/main.js"></script></html>"#;

async fn listen(router: Router) -> String {
    listen_owned(router).await.0
}

type Server = tokio::task::JoinHandle<Result<(), filament_service::StartError>>;

async fn listen_owned(router: Router) -> (String, Server) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    (
        format!("http://{addr}"),
        tokio::spawn(serve(listener, router)),
    )
}

async fn stop(server: Server) {
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
}

async fn supervisor(active: Arc<AtomicBool>, sensors: Sensors) -> Ingress {
    let websocket = get(move |ws: WebSocketUpgrade| async move {
        ws.on_upgrade(move |socket| async move {
            let account = |id, group| {
                json!({
                    "id":id,"name":"Same name","is_active":active.load(Ordering::SeqCst),
                    "is_owner":false,"system_generated":false,"group_ids":[group]
                })
            };
            sensors
                .serve(socket, "fixture", || {
                    json!([
                        account(ADMIN, "system-admin"),
                        account(MEMBER, "system-users")
                    ])
                })
                .await;
        })
    });
    let app = Router::new()
        .route(
            "/info",
            get(|| async { Json(json!({"result":"ok","data":{"supervisor":"2026.12.4"}})) }),
        )
        .route("/core/websocket", websocket);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let verifier = Ingress::fixture(listener.local_addr().unwrap().port());
    tokio::spawn(serve(listener, app));
    verifier
}

fn from_supervisor(app: Router) -> Router {
    app.layer(Extension(ConnectInfo(SocketAddr::from((SUPERVISOR, 8080)))))
}

fn browser(id: &'static str) -> Client {
    let mut headers = axum::http::HeaderMap::new();
    let group = if id == ADMIN {
        "system-admin"
    } else {
        "system-users"
    };
    headers.insert("x-remote-user-id", HeaderValue::from_static(id));
    headers.insert("x-remote-user-groups", HeaderValue::from_static(group));
    headers.insert("x-ingress-path", HeaderValue::from_static(BASE));
    headers.insert("x-prism3d-role", HeaderValue::from_static("admin"));
    headers.insert("x-prism3d-profile", HeaderValue::from_static(ADMIN));
    headers.insert(
        header::COOKIE,
        HeaderValue::from_static("prism3d_session=ignored"),
    );
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .default_headers(headers)
        .build()
        .unwrap()
}

async fn expect(request: RequestBuilder, status: u16) -> reqwest::Response {
    let response = request.send().await.unwrap();
    assert_eq!(response.status(), status, "{}", response.url());
    assert!(!response.headers().contains_key(header::SET_COOKIE));
    response
}

async fn body(request: RequestBuilder, status: u16) -> Value {
    expect(request, status).await.json().await.unwrap()
}

struct App {
    db: OwnerDatabase,
    host: test_support::Postgres,
    sensors: Sensors,
    active: Arc<AtomicBool>,
    machines: Router,
    router: Router,
    url: String,
    server: Server,
}

async fn app() -> App {
    let (db, host) = tokio::join!(OwnerDatabase::fresh(), test_support::postgres());
    app_on(db, host).await
}

async fn app_on(db: OwnerDatabase, host: test_support::Postgres) -> App {
    let root = super::web::build();
    std::fs::write(root.join("index.html"), INDEX).unwrap();
    std::fs::write(root.join("key"), "ef".repeat(32)).unwrap();
    let settings = Settings::from_lookup(|name| match name {
        "FILAMENT_MODE" => Some("home-assistant".into()),
        "PRISM3D_PUBLIC_URL" => Some("https://labels.example".into()),
        "FILAMENT_BIND" => Some("127.0.0.1:0".into()),
        "FILAMENT_WEB_ROOT" => Some(root.display().to_string()),
        "FILAMENT_CATALOG" => Some(test_support::catalog().display().to_string()),
        _ => db.setting(name),
    })
    .unwrap();
    let active = Arc::new(AtomicBool::new(true));
    let sensors = Sensors::default();
    let verifier = supervisor(active.clone(), sensors.clone()).await;
    let app = start_home_assistant(&settings, verifier, |name| match name {
        "DATABASE_URL" => Some(host.url.clone()),
        "PRISM3D_SETTINGS_KEY_FILE" => Some(root.join("key").display().to_string()),
        "FILAMENT_INTEGRATION_BIND" => Some("127.0.0.1:0".into()),
        _ => None,
    })
    .await
    .unwrap();
    std::fs::remove_dir_all(root).unwrap();
    let (listener, router) = app.ingress;
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(serve(listener, from_supervisor(router.clone())));
    App {
        db,
        host,
        sensors,
        active,
        machines: app.integrations.unwrap().1,
        router,
        url,
        server,
    }
}

#[tokio::test]
async fn the_integration_socket_is_opt_in_and_a_core_outage_grants_nothing() {
    let (db, host) = tokio::join!(OwnerDatabase::fresh(), test_support::postgres());
    let settings = Settings::from_lookup(|name| match name {
        "FILAMENT_MODE" => Some("home-assistant".into()),
        "PRISM3D_PUBLIC_URL" => Some("https://labels.example".into()),
        "FILAMENT_BIND" => Some("127.0.0.1:0".into()),
        _ => db.setting(name),
    })
    .unwrap();
    let offline = Router::new().route("/info", get(|| async { StatusCode::SERVICE_UNAVAILABLE }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let verifier = Ingress::fixture(listener.local_addr().unwrap().port());
    tokio::spawn(serve(listener, offline));
    let app = start_home_assistant(&settings, verifier, |name| {
        (name == "DATABASE_URL").then(|| host.url.clone())
    })
    .await
    .unwrap();
    assert!(app.integrations.is_none());
    let (listener, router) = app.ingress;
    let address = listener.local_addr().unwrap();
    tokio::spawn(serve(listener, from_supervisor(router)));
    let response = expect(
        browser(ADMIN).get(format!("http://{address}{CLIENTS}")),
        503,
    )
    .await;
    assert_eq!(response.headers()["x-filament-access"], "denied");
}

#[tokio::test]
async fn a_supervisor_host_never_qualifies_for_local_sign_in_or_admin_recovery() {
    let app = app().await;
    let mut settings = Settings::from_lookup(|name| match name {
        "FILAMENT_MODE" => Some("standalone".into()),
        "PRISM3D_PUBLIC_URL" => Some("https://labels.example".into()),
        _ => app.db.setting(name),
    })
    .unwrap();
    settings.bind.set_port(0);
    let startup =
        filament_service::start_with_identity(&settings, &app.host.url, [0; 32], vec![]).await;
    assert!(matches!(
        startup,
        Err(filament_service::StartError::NotLocalHost)
    ));

    let result = filament_service::permissions_command(
        &["permissions".into(), "recover-admin".into()],
        |name| match name {
            "FILAMENT_MODE" => Some("standalone".into()),
            "DATABASE_URL" => Some(app.host.url.clone()),
            _ => None,
        },
    )
    .await;
    assert!(matches!(
        result,
        Err(filament_service::PermissionsError::NotStandaloneDatabase)
    ));
}

#[tokio::test]
async fn help_uses_the_prefixed_document_only_through_verified_ingress() {
    let app = app().await;
    let member = browser(MEMBER);
    let direct = listen(app.router.clone()).await;
    expect(member.get(format!("{direct}/help")), 403).await;
    let url = &app.url;
    for path in ["/help", "/help/filament/places"] {
        let page = expect(member.get(format!("{url}{path}")), 200).await;
        assert_eq!(page.text().await.unwrap(), DOCUMENT);
        let missing = Client::new()
            .get(format!("{url}{path}"))
            .header("x-ingress-path", BASE);
        assert_eq!(expect(missing, 401).await.text().await.unwrap(), DOCUMENT);
    }
    let asset = Client::new()
        .get(format!("{url}/help/assets/missing.js"))
        .header("x-ingress-path", BASE);
    expect(asset, 404).await;
}

#[tokio::test]
async fn only_the_ingress_peer_and_current_identity_can_open_inventory_or_settings() {
    let app = app().await;
    let member = browser(MEMBER);
    let direct = listen(app.router.clone()).await;
    expect(member.get(format!("{direct}/api/filament/health")), 200).await;
    expect(
        member
            .get(format!("{direct}{PERMISSIONS}"))
            .header("x-forwarded-for", SUPERVISOR.to_string()),
        403,
    )
    .await;
    let url = &app.url;
    let root = expect(member.get(url), 303).await;
    assert_eq!(root.headers()[header::LOCATION], format!("{BASE}/filament"));
    let page = expect(member.get(format!("{url}/settings?category=filament")), 200).await;
    assert_eq!(page.headers()[header::REFERRER_POLICY], "no-referrer");
    assert_eq!(page.text().await.unwrap(), DOCUMENT);
    let missing = Client::new()
        .get(format!("{url}/settings"))
        .header("x-ingress-path", BASE);
    assert_eq!(expect(missing, 401).await.text().await.unwrap(), DOCUMENT);
    let access = body(member.get(format!("{url}{PERMISSIONS}")), 200).await;
    assert_eq!(access["role"], "member");
    assert_eq!(access["profile"], "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa");
    let identities: Vec<uuid::Uuid> = sqlx::query_scalar("select id from profiles")
        .fetch_all(&app.host.pool)
        .await
        .unwrap();
    assert_eq!(identities, [uuid::Uuid::parse_str(MEMBER).unwrap()]);
    assert!(!relation_exists(&app.db.pool, "profiles").await);
    assert!(!relation_exists(&app.db.pool, "home_assistant_connection").await);
    let spools = format!("{url}/api/filament/spools");
    expect(member.get(&spools), 200).await;
    expect(member.get(format!("{url}/api/filament/events")), 200).await;
    expect(member.get(format!("{url}/api/filament/health")), 403).await;
    expect(member.get(format!("{url}{CLIENTS}")), 403).await;
    for path in [
        "/login",
        "/api/sign-in",
        "/api/people",
        "/api/filament/tailscale",
        "/api/filament/trusted-proxies",
        "/api/filament/v1/spools",
    ] {
        expect(member.get(format!("{url}{path}")), 404).await;
    }
    app.active.store(false, Ordering::SeqCst);
    let refused = expect(member.get(spools), 403).await;
    assert_eq!(refused.headers()["x-filament-access"], "denied");
}

#[tokio::test]
async fn integrations_never_use_supervisor_or_user_headers_as_client_authority() {
    let app = app().await;
    let admin = browser(ADMIN);
    let (proxy, proxy_server) = listen_owned(from_supervisor(app.machines.clone())).await;
    let (direct, direct_server) = listen_owned(app.machines.clone()).await;
    let spoolman = "/spoolman/api/v1/info";
    let spools = format!("{direct}/api/filament/v1/spools");
    expect(admin.get(format!("{direct}{PERMISSIONS}")), 404).await;
    expect(admin.get(format!("{direct}{CLIENTS}")), 404).await;
    expect(admin.get(&spools), 401).await;
    let address = format!("{}/api/filament/spoolman/addresses", app.url);
    expect(
        admin
            .post(address)
            .json(&json!({"network":"127.0.0.1","name":"Local"})),
        201,
    )
    .await;
    expect(
        admin
            .get(format!("{proxy}{spoolman}"))
            .header("x-prism3d-client-address", "127.0.0.1"),
        403,
    )
    .await;
    expect(
        admin
            .get(format!("{direct}{spoolman}"))
            .header("x-prism3d-client-address", "192.0.2.20"),
        200,
    )
    .await;
    let register = admin
        .post(format!("{}{CLIENTS}", app.url))
        // End the human connection before reopening the exclusive Storage catalog.
        .header(header::CONNECTION, "close")
        .json(&json!({"name":"Scale","scopes":["spools:read"]}));
    let client = body(register, 201).await;
    tokio::join!(stop(proxy_server), stop(direct_server), stop(app.server));
    drop(app.router);
    let app = app_on(app.db, app.host).await;
    let direct = listen(app.machines).await;
    let spools = format!("{direct}/api/filament/v1/spools");
    expect(admin.get(&spools), 401).await;
    // Both the network grant and the client credentials belong to the reopened inventory.
    expect(admin.get(format!("{direct}{spoolman}")), 200).await;
    let token = body(
        admin
            .post(format!("{direct}/api/filament/v1/token"))
            .form(&[
                ("grant_type", "client_credentials"),
                ("client_id", client["id"].as_str().unwrap()),
                ("client_secret", client["secret"].as_str().unwrap()),
            ]),
        200,
    )
    .await;
    let bearer = token["access_token"].as_str().unwrap();
    expect(admin.get(&spools).bearer_auth(bearer), 200).await;
    expect(
        admin.delete(format!(
            "{}{CLIENTS}/{}",
            app.url,
            client["id"].as_str().unwrap()
        )),
        204,
    )
    .await;
    expect(admin.get(&spools).bearer_auth(bearer), 401).await;
}

#[tokio::test]
async fn personal_provider_and_invoice_choices_follow_the_verified_id_not_the_name() {
    let app = app().await;
    let admin = browser(ADMIN);
    let member = browser(MEMBER);
    let providers = format!("{}{PROVIDERS}", app.url);
    let choices = format!("{}{MODELS}", app.url);
    let adapter = Router::new()
        .route(
            "/v1/models",
            get(|| async { Json(json!({"data":[{"id":"reader"}]})) }),
        )
        .route(
            "/v1/chat/completions",
            post(|| async { StatusCode::SERVICE_UNAVAILABLE }),
        );
    let address = listen(adapter).await;
    let mut form = json!({"kind":"openai_compatible","address":format!("{address}/v1"),
        "confirmed_host":address.trim_start_matches("http://")});
    expect(member.post(&providers).json(&form), 403).await;
    form["key"] = json!("fixture");
    let saved = body(member.post(&providers).json(&form), 201).await;
    let id = saved["id"].as_str().unwrap();
    let models = format!("{providers}/{id}/models");
    expect(member.get(&models), 200).await;
    expect(admin.get(&models), 404).await;
    assert_eq!(
        body(admin.get(&providers), 200).await["providers"],
        json!([])
    );
    let pick = json!({"preferred":{"provider":id,"model":"reader"}});
    expect(admin.put(&choices).json(&pick), 422).await;
    expect(member.put(&choices).json(&pick), 200).await;
    assert_eq!(
        body(admin.get(&choices), 200).await["preferred"],
        Value::Null
    );
    let upload = || {
        member
            .post(format!("{}/api/ai/invoices/read?model=preferred", app.url))
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(b"\x89PNG\r\n\x1a\n fixture".as_slice())
    };
    let previous = "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb";
    expect(upload().header("x-filament-if-profile", previous), 401).await;
    let backup = member
        .post(format!("{}/api/ai/invoices/read?model=backup", app.url))
        .header("x-filament-if-profile", previous);
    expect(backup, 401).await;
    assert_eq!(body(upload(), 502).await["code"], "provider_error");
    let start = format!("{}/api/ai/chatgpt/sign-in", app.url);
    expect(member.post(&start).json(&json!({})), 200).await;
    let (pending, state): (uuid::Uuid, String) =
        sqlx::query_as("select profile_id, state from ai_chatgpt_sign_ins")
            .fetch_one(&app.host.pool)
            .await
            .unwrap();
    assert_eq!(pending.simple().to_string(), MEMBER);
    let address = format!(
        "http://127.0.0.1:1455/auth/callback?code=fixture&scope=openid&state={state}&client_id=fixture"
    );
    let finish = admin
        .post(format!("{start}/finish"))
        .json(&json!({"address":address}));
    assert_eq!(body(finish, 502).await["code"], "sign_in_expired");
    app.active.store(false, Ordering::SeqCst);
    expect(upload(), 403).await;
    expect(member.get(providers), 403).await;
}

#[tokio::test]
async fn a_role_lost_during_a_shared_provider_probe_cannot_save_a_connection() {
    let app = app().await;
    let active = app.active.clone();
    let adapter = Router::new().route(
        "/v1/models",
        get(move || async move {
            active.store(false, Ordering::SeqCst);
            Json(json!({"data":[{"id":"reader"}]}))
        }),
    );
    let address = listen(adapter).await;
    let form = json!({"kind":"openai_compatible","address":format!("{address}/v1"),
        "confirmed_host":address.trim_start_matches("http://")});
    let request = browser(ADMIN)
        .post(format!("{}{PROVIDERS}", app.url))
        .json(&form);
    assert_eq!(
        expect(request, 403).await.headers()["x-filament-access"],
        "denied"
    );
    let count: i64 = sqlx::query_scalar("select count(*) from ai_providers")
        .fetch_one(&app.host.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn disabling_a_member_while_waiting_for_a_provider_lock_cancels_the_choice()
-> sqlx::Result<()> {
    let app = app().await;
    let adapter = Router::new().route(
        "/v1/models",
        get(|| async { Json(json!({"data":[{"id":"reader"}]})) }),
    );
    let address = listen(adapter).await;
    let form = json!({"kind":"openai_compatible","address":format!("{address}/v1"),
        "confirmed_host":address.trim_start_matches("http://")});
    let saved = body(
        browser(ADMIN)
            .post(format!("{}{PROVIDERS}", app.url))
            .json(&form),
        201,
    )
    .await;
    let mut refresh = app.host.pool.begin().await?;
    sqlx::query("select id from ai_providers for update")
        .execute(&mut *refresh)
        .await?;
    let pick = json!({"preferred":{"provider":saved["id"],"model":"reader"}});
    let request = browser(MEMBER)
        .put(format!("{}{MODELS}", app.url))
        .json(&pick);
    let response = revoke_while_blocked(&app, refresh, request).await;
    assert_eq!(response.status(), 403);
    assert_eq!(response.headers()["x-filament-access"], "denied");
    let count: i64 = sqlx::query_scalar("select count(*) from ai_model_choices")
        .fetch_one(&app.host.pool)
        .await?;
    assert_eq!(count, 0);
    Ok(())
}

async fn revoke_while_blocked(
    app: &App,
    mut lock: sqlx::PgTransaction<'_>,
    request: RequestBuilder,
) -> reqwest::Response {
    let saving = tokio::spawn(request.send());
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !sqlx::query_scalar::<_, bool>(
            "select exists (select from pg_locks where not granted and pg_backend_pid() = any(pg_blocking_pids(pid)))"
        ).fetch_one(&mut *lock).await.unwrap() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }).await.expect("request waiting for the held database lock");
    app.active.store(false, Ordering::SeqCst);
    lock.commit().await.unwrap();
    saving.await.unwrap().unwrap()
}
