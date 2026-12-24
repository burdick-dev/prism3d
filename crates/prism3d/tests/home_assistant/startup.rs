//! Exercise the production binary, not the in-process app fixture.

use std::net::SocketAddr;
use std::process::Stdio;

use base64::{Engine, engine::general_purpose::STANDARD};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, ChildStdout, Command};
use tokio::time::{Instant, sleep, timeout, timeout_at};

use super::*;

#[tokio::test]
async fn the_binary_checks_saved_home_assistant_without_tracing_the_token() {
    let db = common::database().await;
    let url = home_assistant().await;
    sqlx::query("insert into home_assistant_connection (url, access_token) values ($1, $2)")
        .bind(&url)
        .bind(TOKEN)
        .execute(&db.host_pool)
        .await
        .expect("seed saved Home Assistant connection");

    let setup = anonymous::serve(&db).await;
    let mut browser = passkey_support::Browser::new(&setup);
    let mut key = passkey_support::Authenticator::new(&browser.origin);
    let code = prism3d::setup_code(&db.host_store())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        browser.join(&mut key, &code, "Admin").await,
        StatusCode::NO_CONTENT
    );
    let mut server = command(&db.host_url, &db.machines)
        .env(
            "PRISM3D_SESSION_KEY",
            STANDARD.encode(common::session_key()),
        )
        .spawn()
        .expect("start prism3d");
    let mut output = BufReader::new(server.stdout.take().expect("startup stdout"));
    let mut logs = String::new();
    let address = ready_address(&mut output, &mut logs).await;
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("cookie", browser.session().unwrap().parse().unwrap());
    let http = Client::builder().default_headers(headers).build().unwrap();
    let settings = format!("http://{address}{SETTINGS}");
    let saved = timeout(Duration::from_secs(5), connected_settings(&http, &settings))
        .await
        .expect("the saved connection should be checked on startup");
    assert_eq!(saved["url"], url);
    assert!(saved.get("token").is_none());

    stop(&mut server).await;
    output
        .read_to_string(&mut logs)
        .await
        .expect("read startup logs");
    assert!(!logs.contains(TOKEN), "protocol trace exposed the token");
}

#[tokio::test]
async fn the_binary_binds_and_switches_an_outlet_with_a_sqlite_host() {
    let (host, machines) = tokio::join!(
        test_support::HostDatabase::start_sqlite(),
        common::MachinesDatabase::new(),
    );
    let printer = printer(&machines.pool).await;
    let ha = start_home_assistant().await;
    let mut server = command("", &machines)
        .env_remove("DATABASE_URL")
        .env("PRISM3D_HOST_SQLITE_PATH", host.sqlite_path().unwrap())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(server.stdout.take().unwrap());
    let address = ready_address(&mut output, &mut String::new()).await;
    let base = format!("http://{address}");
    let cookie = join_binary_as_admin(&base, &host.pool).await;
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("cookie", cookie.parse().unwrap());
    let http = Client::builder()
        .no_proxy()
        .default_headers(headers)
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();
    save_connection(&http, &format!("{base}{SETTINGS}"), &ha.url, TOKEN).await;

    let bound = http
        .put(format!("{base}{POWER}/{printer}"))
        .json(&json!({
            "source": ha.url, "device_id": "meter",
            "entities": {"plug_state": "switch.printer_plug"}
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bound.status(), StatusCode::OK);
    let binding: Value = bound.json().await.unwrap();
    let switched = http
        .post(format!("{base}/api/home-assistant/power/{printer}/switch"))
        .json(&json!({"state": "on", "revision": binding["revision"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(switched.status(), StatusCode::NO_CONTENT);
    power_control::assert_mock_switch(&ha, "turn_on");
    stop(&mut server).await;
}

async fn join_binary_as_admin(base: &str, host: &prism3d_host::HostPool) -> String {
    let mut browser = passkey_support::Browser {
        app_url: base.to_owned(),
        origin: "http://localhost".into(),
        cookies: Vec::new(),
    };
    let mut key = passkey_support::Authenticator::new(&browser.origin);
    let code = prism3d::setup_code(host).await.unwrap().unwrap();
    assert_eq!(
        browser.join(&mut key, &code, "Admin").await,
        StatusCode::NO_CONTENT
    );
    // A separate ceremony reads the saved credential and records its use.
    browser.cookies.clear();
    assert_eq!(browser.sign_in(&mut key).await, StatusCode::NO_CONTENT);
    browser.session().unwrap()
}

#[tokio::test]
async fn the_binary_exits_with_a_printer_event_stream_open() {
    let (host, machines) =
        tokio::join!(test_support::postgres(), common::MachinesDatabase::empty());
    let mut server = command(&host.url, &machines)
        .spawn()
        .expect("start prism3d");
    let mut output = BufReader::new(server.stdout.take().expect("startup stdout"));
    let address = ready_address(&mut output, &mut String::new()).await;
    let http = common::client();
    let events = open_printer_events(&http, address).await;
    stop(&mut server).await;
    // Keep the response alive until after the process exits; the client doesn't close it.
    drop(events);
}

async fn stop(server: &mut Child) {
    let pid = server.id().expect("prism3d process id").to_string();
    let sent = Command::new("kill")
        .args(["-TERM", &pid])
        .status()
        .await
        .expect("send SIGTERM");
    assert!(sent.success());
    let status = timeout(Duration::from_secs(5), server.wait())
        .await
        .expect("prism3d should exit after SIGTERM")
        .expect("wait for prism3d");
    assert!(status.success(), "prism3d exited with {status}");
}

#[tokio::test]
async fn the_binary_reports_unloadable_home_assistant_settings_without_the_database_error() {
    let db = common::database().await;
    sqlx::query("alter table home_assistant_connection rename to unavailable_connection")
        .execute(&db.host_pool)
        .await
        .expect("simulate missing Home Assistant settings");
    let result = timeout(
        Duration::from_secs(10),
        command(&db.host_url, &db.machines)
            .env_remove("RUST_LOG")
            .output(),
    )
    .await
    .expect("prism3d should stop on a startup error")
    .expect("run prism3d");
    assert_eq!(result.status.code(), Some(1));
    let logs = String::from_utf8_lossy(&result.stdout);
    let codes: Vec<_> = logs
        .lines()
        .filter_map(|line| line.rsplit_once(" code=").map(|(_, code)| code))
        .collect();
    assert_eq!(codes, ["home_assistant_settings_unavailable"], "{logs}");
    assert!(!logs.contains("home_assistant_connection")); // allow-text-assert: the database table name is absent
}

#[tokio::test]
async fn the_binary_requires_the_settings_key_check_in_each_owner_store() {
    let db = common::database().await;
    let key = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(key.path(), "42".repeat(32)).unwrap();
    let hide_check = "alter table ai_settings_key_check rename to unavailable_key_check";
    let restore_check = "alter table unavailable_key_check rename to ai_settings_key_check";
    sqlx::query(hide_check)
        .execute(&db.host_pool)
        .await
        .unwrap();
    assert_key_check_failure(&db, key.path(), "Host").await;
    sqlx::query(restore_check)
        .execute(&db.host_pool)
        .await
        .unwrap();
    assert_key_registration(&db, false, false).await;

    reject_machines_check(&db.pool, true).await;
    assert_key_check_failure(&db, key.path(), "Machines").await;
    reject_machines_check(&db.pool, false).await;
    assert_key_registration(&db, true, false).await;

    let mut server = command(&db.host_url, &db.machines)
        .env("PRISM3D_SETTINGS_KEY_FILE", key.path())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(server.stdout.take().unwrap());
    ready_address(&mut output, &mut String::new()).await;
    assert_key_registration(&db, true, true).await;
    stop(&mut server).await;
}

async fn reject_machines_check(pool: &printer_service::database::Pool, reject: bool) {
    // Keep the owner schema recognizable so startup reaches the key check.
    crate::machines_sql!(
        pool,
        |pg| sqlx::raw_sql(if reject {
            "create function refuse_key_check() returns trigger language plpgsql as $$
                begin raise exception 'fixture rejects key check'; end $$;
             create trigger refuse_key_check before insert on ai_settings_key_check
                for each row execute function refuse_key_check()"
        } else {
            "drop trigger refuse_key_check on ai_settings_key_check; drop function refuse_key_check()"
        }).execute(pg).await.map(drop),
        |local| sqlx::raw_sql(if reject {
            "create trigger refuse_key_check before insert on ai_settings_key_check
                begin select raise(abort, 'fixture rejects key check'); end"
        } else {
            "drop trigger refuse_key_check"
        }).execute(local).await.map(drop)
    ).unwrap();
}

async fn assert_key_check_failure(db: &common::Database, key: &std::path::Path, owner: &str) {
    let failed = timeout(
        Duration::from_secs(10),
        command(&db.host_url, &db.machines)
            .env("PRISM3D_SETTINGS_KEY_FILE", key)
            .output(),
    )
    .await
    .expect("startup must exit if the configured key can't be checked")
    .unwrap();
    assert_eq!(
        failed.status.code(),
        Some(1),
        "{owner} check did not fail startup: {}",
        String::from_utf8_lossy(&failed.stdout)
    );
}

async fn assert_key_registration(db: &common::Database, host: bool, machines: bool) {
    let query = "select exists (select 1 from ai_settings_key_check)";
    let host_registered: bool = sqlx::query_scalar(query)
        .fetch_one(&db.host_pool)
        .await
        .unwrap();
    let machines_registered: bool =
        crate::machines_sql!(&db.pool, sqlx::query_scalar(query), fetch_one).unwrap();
    assert_eq!((host_registered, machines_registered), (host, machines));
}

#[tokio::test]
async fn the_proxy_check_only_serves_after_the_identity_store_can_be_prepared() {
    let db = common::database().await;
    sqlx::query("alter table profile_sign_ins rename to unavailable_sign_ins")
        .execute(&db.host_pool)
        .await
        .unwrap();
    let failed = timeout(
        Duration::from_secs(10),
        command(&db.host_url, &db.machines).output(),
    )
    .await
    .expect("startup must exit instead of serving with an unavailable identity store")
    .unwrap();
    assert_eq!(failed.status.code(), Some(1));

    sqlx::query("alter table unavailable_sign_ins rename to profile_sign_ins")
        .execute(&db.host_pool)
        .await
        .unwrap();
    let mut server = command(&db.host_url, &db.machines).spawn().unwrap();
    let mut output = BufReader::new(server.stdout.take().unwrap());
    let address = ready_address(&mut output, &mut String::new()).await;
    let admitted = common::client()
        .get(format!("http://{address}/api/session/check"))
        .send()
        .await
        .unwrap();
    assert_eq!(admitted.status(), StatusCode::NO_CONTENT);
    assert_eq!(admitted.headers()["x-prism3d-role"], "guest");
    stop(&mut server).await;
}

async fn open_printer_events(http: &Client, address: SocketAddr) -> Response {
    let mut stream = timeout(
        Duration::from_secs(5),
        http.get(format!("http://{address}/api/printers/events"))
            .send(),
    )
    .await
    .expect("the printer events stream should open")
    .expect("request printer events");
    assert_eq!(stream.status(), StatusCode::OK);
    assert_eq!(stream.headers()["content-type"], "text/event-stream");
    let first = timeout(Duration::from_secs(5), stream.chunk())
        .await
        .expect("the opening event should arrive")
        .expect("read the opening event")
        .expect("event stream should stay open");
    assert_eq!(&first[..], b": open\n\n");
    stream
}

async fn connected_settings(http: &Client, settings: &str) -> Value {
    loop {
        let saved = read_json(http, settings).await;
        if saved["status"]["state"] == "connected" {
            return saved;
        }
        sleep(Duration::from_millis(20)).await;
    }
}

fn command(host_database: &str, machines: &common::MachinesDatabase) -> Command {
    let mut key = [0; 32];
    getrandom::fill(&mut key).expect("generate a disposable session key");
    let mut command = Command::new(env!("CARGO_BIN_EXE_prism3d"));
    command.env_clear();
    machines.configure(&mut command);
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    command
        .env("DATABASE_URL", host_database)
        .env("FILAMENT_PROFILE", "without_filament")
        .env("PRISM3D_BIND", "127.0.0.1:0")
        .env("PRISM3D_PUBLIC_URL", "http://localhost")
        .env("PRISM3D_SESSION_KEY", STANDARD.encode(key))
        .env("RUST_LOG", "prism3d=info,tungstenite::protocol=trace")
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    command
}

async fn ready_address(output: &mut BufReader<ChildStdout>, logs: &mut String) -> SocketAddr {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let start = logs.len();
        let bytes = timeout_at(deadline, output.read_line(logs))
            .await
            .expect("prism3d should start listening")
            .expect("read prism3d logs");
        assert!(bytes > 0, "prism3d exited before listening");
        if let Some((_, address)) = logs[start..].split_once("address=Ok(") {
            return address
                .trim()
                .trim_end_matches(')')
                .parse()
                .expect("bound address");
        }
    }
}
