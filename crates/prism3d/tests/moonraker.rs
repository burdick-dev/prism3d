use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::Uri;
use axum::response::IntoResponse;
use axum::routing::get;
use prism3d::AppState;
use prism3d::Sessions;
use sqlx::PgPool;
use testcontainers::ContainerAsync;
use testcontainers::GenericImage;
use testcontainers::ImageExt;
use testcontainers::core::IntoContainerPort;
use testcontainers::core::WaitFor;
use testcontainers::runners::AsyncRunner;
use uuid::Uuid;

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
    let mut last_error = None;
    let pool = {
        let mut connected = None;
        for _ in 0..20 {
            match PgPool::connect(&url).await {
                Ok(pool) => {
                    connected = Some(pool);
                    break;
                }
                Err(error) => {
                    last_error = Some(error);
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            }
        }
        connected.unwrap_or_else(|| panic!("postgres did not accept connections: {last_error:?}"))
    };
    prism3d::migrate(&pool).await.expect("migrate");
    Database {
        _container: container,
        pool,
    }
}

#[derive(Clone)]
struct Moonraker {
    ok: bool,
    printing: bool,
    heaters: Arc<AtomicBool>,
}

fn moonraker_router(state: Moonraker) -> axum::Router {
    axum::Router::new()
        .route(
            "/server/info",
            get(
                |State(state): State<Moonraker>, headers: HeaderMap| async move {
                    if headers
                        .get("x-api-key")
                        .and_then(|value| value.to_str().ok())
                        != Some("printer-secret")
                        || !state.ok
                    {
                        return axum::http::StatusCode::UNAUTHORIZED.into_response();
                    }
                    axum::Json(serde_json::json!({"result": {"klippy_state": "ready"}}))
                        .into_response()
                },
            ),
        )
        .route(
            "/printer/objects/query",
            get(|State(state): State<Moonraker>, uri: Uri| async move {
                if uri.query().unwrap_or("").contains("extruder")
                    && !state.heaters.load(Ordering::Relaxed)
                {
                    return axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response();
                }
                let filename = if state.printing { "bracket.gcode" } else { "" };
                let job = if state.printing {
                    "printing"
                } else {
                    "standby"
                };
                axum::Json(serde_json::json!({
                    "result": {
                        "status": {
                            "print_stats": {"state": job, "filename": filename},
                            "virtual_sdcard": {"progress": if state.printing { 0.4 } else { 0.0 }},
                            "extruder": {"temperature": if state.printing { 210.0 } else { 23.0 }},
                            "heater_bed": {"temperature": 60.0}
                        }
                    }
                }))
                .into_response()
            }),
        )
        .with_state(state)
}

#[tokio::test]
async fn a_signed_in_caller_saves_a_printer_only_when_moonraker_accepts_it() {
    let db = database().await;
    let moonraker_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let moonraker_port = moonraker_listener.local_addr().unwrap().port();
    let heaters = Arc::new(AtomicBool::new(true));
    let reported = heaters.clone();
    tokio::spawn(async move {
        axum::serve(
            moonraker_listener,
            moonraker_router(Moonraker {
                ok: true,
                printing: true,
                heaters: reported,
            }),
        )
        .await
        .unwrap();
    });

    let app_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let app_port = app_listener.local_addr().unwrap().port();
    let public_url = format!("http://127.0.0.1:{app_port}");
    let provider = Uuid::new_v4();
    sqlx::query(
        "insert into identity_providers
         (id, name, protocol, enabled, issuer_url, response_mode, client_id, client_secret)
         values ($1, 'Test', 'oidc', true, 'http://127.0.0.1', 'query', 'id', 'secret')",
    )
    .bind(provider)
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::query("update sign_in_policy set required = true")
        .execute(&db.pool)
        .await
        .unwrap();

    let state = AppState {
        pool: db.pool.clone(),
        session_key: Arc::new(disposable_session_key()),
        public_url: public_url.clone(),
        http: reqwest::Client::new(),
        sessions: Sessions::new(Duration::from_millis(50)),
        workshop_index: None,
        web_root: std::path::PathBuf::from("web/dist"),
    };
    let key = state.session_key.clone();
    tokio::spawn(async move {
        axum::serve(app_listener, prism3d::router(state))
            .await
            .unwrap();
    });
    let cookie = format!(
        "prism3d_session={}",
        prism3d::session_cookie(&key, provider, "user", "Ada")
    );

    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let unsigned = client
        .post(format!("{public_url}/api/printers"))
        .form(&[
            ("name", "Snapmaker"),
            ("address", "printer.local"),
            ("token", "printer-secret"),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(unsigned.status(), 401);

    let rejected = client
        .post(format!("{public_url}/api/printers"))
        .header("cookie", &cookie)
        .form(&[
            ("name", "Snapmaker"),
            ("address", "127.0.0.1:9"),
            ("token", "nope"),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), 303);
    assert_eq!(
        rejected
            .headers()
            .get("location")
            .unwrap()
            .to_str()
            .unwrap(),
        "/?failed=1"
    );
    let count: i64 = sqlx::query_scalar("select count(*) from printers where address is not null")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);

    let json_rejected = client
        .post(format!("{public_url}/api/printers"))
        .header("cookie", &cookie)
        .header("accept", "application/json")
        .form(&[
            ("name", "Snapmaker"),
            ("address", "127.0.0.1:9"),
            ("token", "nope"),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(json_rejected.status(), 422);
    let still_empty: i64 =
        sqlx::query_scalar("select count(*) from printers where address is not null")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(still_empty, 0);

    let saved = client
        .post(format!("{public_url}/api/printers"))
        .header("cookie", &cookie)
        .header("accept", "application/json")
        .form(&[
            ("name", "Snapmaker"),
            ("address", &format!("127.0.0.1:{moonraker_port}")),
            ("token", "printer-secret"),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(saved.status(), 201);

    let mut saw_job = false;
    for _ in 0..20 {
        let printers = client
            .get(format!("{public_url}/api/printers"))
            .header("cookie", &cookie)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(!printers.contains("printer-secret"));
        if printers.contains("bracket.gcode")
            && printers.contains("Snapmaker")
            && printers.contains("210")
        {
            saw_job = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(saw_job);

    heaters.store(false, Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let kept = client
        .get(format!("{public_url}/api/printers"))
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(kept.contains("210"));
    assert!(kept.contains("60"));
}

#[tokio::test]
async fn a_failed_printer_query_is_not_an_empty_workshop() {
    let db = database().await;
    let app_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let app_port = app_listener.local_addr().unwrap().port();
    let public_url = format!("http://127.0.0.1:{app_port}");
    let provider = Uuid::new_v4();
    sqlx::query(
        "insert into identity_providers
         (id, name, protocol, enabled, issuer_url, response_mode, client_id, client_secret)
         values ($1, 'Test', 'oidc', true, 'http://127.0.0.1', 'query', 'id', 'secret')",
    )
    .bind(provider)
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::query("alter table printers drop column address")
        .execute(&db.pool)
        .await
        .unwrap();

    let state = AppState {
        pool: db.pool.clone(),
        session_key: Arc::new(disposable_session_key()),
        public_url: public_url.clone(),
        http: reqwest::Client::new(),
        sessions: Sessions::default(),
        workshop_index: None,
        web_root: std::path::PathBuf::from("web/dist"),
    };
    let key = state.session_key.clone();
    tokio::spawn(async move {
        axum::serve(app_listener, prism3d::router(state))
            .await
            .unwrap();
    });
    let cookie = format!(
        "prism3d_session={}",
        prism3d::session_cookie(&key, provider, "user", "Ada")
    );
    let page = reqwest::Client::new()
        .get(format!("{public_url}/api/printers"))
        .header("cookie", cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(page.status(), 500);
    let body = page.text().await.unwrap();
    assert!(!body.contains("No printers connected"));
}

fn disposable_session_key() -> Vec<u8> {
    let mut key = vec![0; 32];
    getrandom::fill(&mut key).expect("generate a disposable session key");
    key
}
