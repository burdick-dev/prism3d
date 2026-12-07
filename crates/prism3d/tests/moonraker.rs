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
    auth: Arc<AtomicBool>,
    trusted: Arc<AtomicBool>,
}

fn key_accepted(state: &Moonraker, headers: &HeaderMap) -> bool {
    !state.auth.load(Ordering::Relaxed)
        || state.trusted.load(Ordering::Relaxed)
        || headers
            .get("x-api-key")
            .and_then(|value| value.to_str().ok())
            == Some("printer-secret")
}

fn moonraker_router(state: Moonraker) -> axum::Router {
    axum::Router::new()
        .route(
            "/server/info",
            get(|State(state): State<Moonraker>| async move {
                if !state.ok {
                    return axum::http::StatusCode::UNAUTHORIZED.into_response();
                }
                let components: &[&str] = if state.auth.load(Ordering::Relaxed) {
                    &["database", "authorization"]
                } else {
                    &["database"]
                };
                axum::Json(serde_json::json!({
                    "result": {"klippy_state": "ready", "components": components}
                }))
                .into_response()
            }),
        )
        .route(
            "/printer/objects/list",
            get(
                |State(state): State<Moonraker>, headers: HeaderMap| async move {
                    if !key_accepted(&state, &headers) {
                        return axum::http::StatusCode::UNAUTHORIZED.into_response();
                    }
                    axum::Json(serde_json::json!({
                        "result": {"objects": [
                            "print_stats", "virtual_sdcard", "heater_bed", "toolhead",
                            "extruder", "extruder1", "extruder2", "extruder3",
                            "extruder_offset_calibration", "temperature_sensor cavity",
                            "print_task_config"
                        ]}
                    }))
                    .into_response()
                },
            ),
        )
        .route(
            "/printer/objects/query",
            get(
                |State(state): State<Moonraker>, headers: HeaderMap, uri: Uri| async move {
                    if !key_accepted(&state, &headers) {
                        return axum::http::StatusCode::UNAUTHORIZED.into_response();
                    }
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
                            "print_stats": {"state": job, "filename": filename, "print_duration": 1200.0},
                            "virtual_sdcard": {"progress": if state.printing { 0.4 } else { 0.0 }},
                            "extruder": {"temperature": 22.0, "target": 0.0},
                            "extruder1": {"temperature": if state.printing { 210.0 } else { 23.0 }, "target": 210.0},
                            "extruder2": {"temperature": 21.0, "target": 0.0},
                            "extruder3": {"temperature": 21.0, "target": 0.0},
                            "toolhead": {"extruder": "extruder1"},
                            "heater_bed": {"temperature": 60.0},
                            "temperature_sensor cavity": {"temperature": 35.0},
                            "print_task_config": {
                                "filament_exist": [true, true, false, false],
                                "filament_type": ["PLA", "PETG", "NONE", "NONE"],
                                "filament_color_rgba": ["FF8800FF", "202020FF", "FFFFFFFF", "FFFFFFFF"]
                            }
                        }
                    }
                }))
                .into_response()
                },
            ),
        )
        .with_state(state)
}

#[tokio::test]
async fn a_signed_in_caller_saves_a_printer_only_when_moonraker_accepts_it() {
    let db = database().await;
    let moonraker_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let moonraker_port = moonraker_listener.local_addr().unwrap().port();
    let heaters = Arc::new(AtomicBool::new(true));
    let auth = Arc::new(AtomicBool::new(true));
    let trusted = Arc::new(AtomicBool::new(false));
    let reported = heaters.clone();
    let auth_flag = auth.clone();
    let trusted_flag = trusted.clone();
    tokio::spawn(async move {
        axum::serve(
            moonraker_listener,
            moonraker_router(Moonraker {
                ok: true,
                printing: true,
                heaters: reported,
                auth: auth_flag,
                trusted: trusted_flag,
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
    let unsigned_remove = client
        .delete(format!("{public_url}/api/printers/{}", Uuid::new_v4()))
        .send()
        .await
        .unwrap();
    assert_eq!(unsigned_remove.status(), 401);
    let unsigned_edit = client
        .post(format!("{public_url}/api/printers/{}", Uuid::new_v4()))
        .form(&[
            ("name", "x"),
            ("model", "snapmaker-u1"),
            ("address", "printer.local"),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(unsigned_edit.status(), 401);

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

    let needs_key = client
        .post(format!("{public_url}/api/printers"))
        .header("cookie", &cookie)
        .header("accept", "application/json")
        .form(&[
            ("name", "Snapmaker"),
            ("address", &format!("127.0.0.1:{moonraker_port}")),
            ("token", ""),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(needs_key.status(), 422);
    assert_eq!(needs_key.text().await.unwrap(), "{\"error\":\"token\"}");
    let still_empty: i64 =
        sqlx::query_scalar("select count(*) from printers where address is not null")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(still_empty, 0);

    let unknown_model = client
        .post(format!("{public_url}/api/printers"))
        .header("cookie", &cookie)
        .header("accept", "application/json")
        .form(&[
            ("name", "Snapmaker"),
            ("address", &format!("127.0.0.1:{moonraker_port}")),
            ("token", "printer-secret"),
            ("model", "not-a-model"),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(unknown_model.status(), 422);

    let models: serde_json::Value = client
        .get(format!("{public_url}/api/printer-models"))
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(models[0]["id"], "snapmaker-u1");
    assert_eq!(models[0]["drawing"], "toolchanger");

    let saved = client
        .post(format!("{public_url}/api/printers"))
        .header("cookie", &cookie)
        .header("accept", "application/json")
        .form(&[
            ("name", "Snapmaker"),
            ("address", &format!("127.0.0.1:{moonraker_port}")),
            ("token", "printer-secret"),
            ("model", "snapmaker-u1"),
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

    let listed: serde_json::Value = client
        .get(format!("{public_url}/api/printers"))
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let u1 = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|printer| printer["name"] == "Snapmaker")
        .unwrap();
    assert_eq!(u1["model"]["name"], "Snapmaker U1");
    assert_eq!(u1["toolheads"].as_array().unwrap().len(), 4);
    assert_eq!(u1["toolheads"][1]["active"], true);
    assert_eq!(u1["toolheads"][1]["temperature"], 210.0);
    assert_eq!(u1["chamber_temp"], 35.0);
    assert_eq!(u1["print_duration"], 1200.0);
    assert_eq!(u1["slots"][0]["material"], "PLA");
    assert_eq!(u1["slots"][2]["loaded"], false);

    auth.store(false, Ordering::Relaxed);
    let open = client
        .post(format!("{public_url}/api/printers"))
        .header("cookie", &cookie)
        .header("accept", "application/json")
        .form(&[
            ("name", "Open"),
            ("address", &format!("127.0.0.1:{moonraker_port}")),
            ("token", ""),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(open.status(), 201);
    let stored: Option<String> =
        sqlx::query_scalar("select access_token from printers where name = 'Open'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(stored, None);
    let generic: Option<String> =
        sqlx::query_scalar("select model from printers where name = 'Open'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(generic.as_deref(), Some("other-moonraker"));

    auth.store(true, Ordering::Relaxed);
    trusted.store(true, Ordering::Relaxed);
    let trusted_printer = client
        .post(format!("{public_url}/api/printers"))
        .header("cookie", &cookie)
        .header("accept", "application/json")
        .form(&[
            ("name", "Trusted"),
            ("address", &format!("127.0.0.1:{moonraker_port}")),
            ("token", ""),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(trusted_printer.status(), 201);
    let stored: Option<String> =
        sqlx::query_scalar("select access_token from printers where name = 'Trusted'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(stored, None);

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
    assert!(kept.contains("\"chamber_temp\":35.0"));
    assert!(kept.contains("PETG"));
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

async fn token_of(pool: &PgPool, id: Uuid) -> Option<String> {
    sqlx::query_scalar("select access_token from printers where id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_printer_is_edited_with_the_same_checks_as_adding_and_can_be_removed() {
    let db = database().await;
    let moonraker_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let moonraker = format!(
        "127.0.0.1:{}",
        moonraker_listener.local_addr().unwrap().port()
    );
    tokio::spawn(async move {
        axum::serve(
            moonraker_listener,
            moonraker_router(Moonraker {
                ok: true,
                printing: false,
                heaters: Arc::new(AtomicBool::new(true)),
                auth: Arc::new(AtomicBool::new(true)),
                trusted: Arc::new(AtomicBool::new(false)),
            }),
        )
        .await
        .unwrap();
    });
    let app_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let app = format!(
        "http://127.0.0.1:{}",
        app_listener.local_addr().unwrap().port()
    );
    let sessions = Sessions::new(Duration::from_millis(50));
    let state = AppState {
        pool: db.pool.clone(),
        session_key: Arc::new(disposable_session_key()),
        public_url: app.clone(),
        http: reqwest::Client::new(),
        sessions: sessions.clone(),
        workshop_index: None,
        web_root: std::path::PathBuf::from("web/dist"),
    };
    tokio::spawn(async move {
        axum::serve(app_listener, prism3d::router(state))
            .await
            .unwrap();
    });
    let client = reqwest::Client::new();
    let created: serde_json::Value = client
        .post(format!("{app}/api/printers"))
        .header("accept", "application/json")
        .form(&[
            ("name", "U1"),
            ("address", moonraker.as_str()),
            ("token", "printer-secret"),
            ("model", "snapmaker-u1"),
        ])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    let edit = |fields: Vec<(&'static str, String)>| {
        let client = client.clone();
        let url = format!("{app}/api/printers/{id}");
        async move { client.post(url).form(&fields).send().await.unwrap() }
    };
    let base = |name: &str, address: &str| {
        vec![
            ("name", name.to_string()),
            ("model", "snapmaker-u1".to_string()),
            ("address", address.to_string()),
        ]
    };

    let listed = client
        .get(format!("{app}/api/printers"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(listed.contains("\"has_token\":true"));
    assert!(!listed.contains("printer-secret"));

    // A rename and a new model keep the saved key.
    let mut renamed = base("Bench", &moonraker);
    renamed[1].1 = "other-moonraker".to_string();
    assert_eq!(edit(renamed).await.status(), 204);
    let (name, model): (String, String) =
        sqlx::query_as("select name, model from printers where id = $1")
            .bind(id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(
        (name.as_str(), model.as_str()),
        ("Bench", "other-moonraker")
    );
    assert_eq!(
        token_of(&db.pool, id).await.as_deref(),
        Some("printer-secret")
    );

    // A new address is tested, and a refusal changes nothing.
    let moved = edit(base("Bench", "127.0.0.1:9")).await;
    assert_eq!(moved.status(), 422);
    assert_eq!(moved.text().await.unwrap(), "{\"error\":\"unreachable\"}");
    let address: String = sqlx::query_scalar("select address from printers where id = $1")
        .bind(id)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(address, format!("http://{moonraker}"));

    // Forgetting the key is tested too: this Moonraker still requires one.
    let mut forget = base("Bench", &moonraker);
    forget.push(("forget_token", "1".to_string()));
    let forgot = edit(forget).await;
    assert_eq!(forgot.status(), 422);
    assert_eq!(forgot.text().await.unwrap(), "{\"error\":\"token\"}");
    assert_eq!(
        token_of(&db.pool, id).await.as_deref(),
        Some("printer-secret")
    );

    // A wrong new key is refused; a right one is kept.
    let mut wrong = base("Bench", &moonraker);
    wrong.push(("token", "nope".to_string()));
    assert_eq!(edit(wrong).await.status(), 422);
    let mut right = base("Bench", &moonraker);
    right.push(("token", "printer-secret".to_string()));
    assert_eq!(edit(right).await.status(), 204);

    let mut unknown = base("Bench", &moonraker);
    unknown[1].1 = "not-a-model".to_string();
    assert_eq!(edit(unknown).await.status(), 422);
    let missing = client
        .post(format!("{app}/api/printers/{}", Uuid::new_v4()))
        .form(&base("Bench", &moonraker))
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);

    // A printer with job history is kept, still watched, and reported as a conflict.
    sqlx::query("insert into jobs (id, printer_id) values ($1, $2)")
        .bind(Uuid::new_v4())
        .bind(id)
        .execute(&db.pool)
        .await
        .unwrap();
    let kept = client
        .delete(format!("{app}/api/printers/{id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(kept.status(), 409);
    assert_eq!(kept.text().await.unwrap(), "{\"error\":\"history\"}");
    assert!(sessions.is_watching(id));
    sqlx::query("delete from jobs")
        .execute(&db.pool)
        .await
        .unwrap();

    // A delete that fails for another reason also keeps the session.
    sqlx::query("alter table printers rename to printers_moved")
        .execute(&db.pool)
        .await
        .unwrap();
    let failed = client
        .delete(format!("{app}/api/printers/{id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(failed.status(), 500);
    assert!(sessions.is_watching(id));
    sqlx::query("alter table printers_moved rename to printers")
        .execute(&db.pool)
        .await
        .unwrap();

    // Removal stops the session before it answers.
    assert!(sessions.is_watching(id));
    let removed = client
        .delete(format!("{app}/api/printers/{id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(removed.status(), 204);
    assert!(!sessions.is_watching(id));
    let count: i64 = sqlx::query_scalar("select count(*) from printers")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    let again = client
        .delete(format!("{app}/api/printers/{id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(again.status(), 404);

    // An edit of a printer that is gone is not saved and starts no session.
    let gone = client
        .post(format!("{app}/api/printers/{id}"))
        .form(&base("Bench", "127.0.0.1:9"))
        .send()
        .await
        .unwrap();
    assert_eq!(gone.status(), 404);
    assert!(!sessions.is_watching(id));
}

#[tokio::test]
async fn a_session_ends_when_its_printer_row_is_gone() {
    let db = database().await;
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into printers (id, name, protocol, address, status)
         values ($1, 'Ghost', 'moonraker', 'http://127.0.0.1:9', 'connected')",
    )
    .bind(id)
    .execute(&db.pool)
    .await
    .unwrap();
    let sessions = Sessions::new(Duration::from_millis(20));
    sessions.watch(
        reqwest::Client::new(),
        db.pool.clone(),
        id,
        "http://127.0.0.1:9".into(),
        None,
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        sessions.is_watching(id),
        "a printer that still exists stays watched"
    );
    // A removal that raced an edit leaves a session with no row behind it.
    sqlx::query("delete from printers where id = $1")
        .bind(id)
        .execute(&db.pool)
        .await
        .unwrap();
    let mut ended = false;
    for _ in 0..50 {
        if !sessions.is_watching(id) {
            ended = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(ended);
}

fn disposable_session_key() -> Vec<u8> {
    let mut key = vec![0; 32];
    getrandom::fill(&mut key).expect("generate a disposable session key");
    key
}
