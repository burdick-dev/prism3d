//! Real Host and Filament adapters with independent owner databases.

use std::{sync::Arc, sync::atomic::Ordering, time::Duration};

use axum::Router;
use filament_service::place_climate::{Sensors, Sources};
use filament_service::{BundlePorts, Database};
use prism3d_contracts::host::{
    configuration_v1::bind_source_configuration, source_bindings_v1::bind_source_bindings,
};
use prism3d_home_assistant::{HomeAssistantMonitor, manual_routes};
use prism3d_host::{HostPool, HostSourceConfiguration, LocalConfig, LocalIdentity, Product};
use prism3d_identity::cookie::{Way, way_cookie};
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use test_support::HostDatabase;
use tokio::{net::TcpListener, task::JoinHandle};
use uuid::Uuid;

use super::{DEVICES, READINGS, SETTINGS, readings, remote, wait_for};
use crate::sensors;
use crate::support::{OwnerDatabase, settings};

const DRYER: &str = "DRY";
const DRYING: &str = "/api/filament/automatic-drying/DRY";

struct Server {
    origin: String,
    task: JoinHandle<std::io::Result<()>>,
}

impl Server {
    async fn start(router: Router) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async { axum::serve(listener, router).await });
        Self { origin, task }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Split {
    server: Server,
    admin: Client,
    filament: OwnerDatabase,
    _host_db: HostDatabase,
    dryer: Uuid,
}

impl Split {
    async fn start() -> Self {
        let (host_db, filament) =
            tokio::join!(HostDatabase::start_postgres(), OwnerDatabase::fresh());
        Self::serve(host_db, filament).await
    }

    async fn serve(host_db: HostDatabase, filament: OwnerDatabase) -> Self {
        filament.pool.migrate().await.unwrap();
        let (source_grant, source_access) = bind_source_configuration();
        let (bindings_grant, bindings_access) = bind_source_bindings();
        let sources = Sources::from_release(
            Arc::new(HostSourceConfiguration::new(
                host_db.pool.clone(),
                source_access,
            )),
            source_grant,
        );
        let monitor = HomeAssistantMonitor::start_with_filament(
            &host_db.pool,
            Arc::new(Sensors::new(filament.pool.clone(), bindings_access)),
            bindings_grant,
        )
        .await
        .unwrap();
        let (host, admin) = host_admin(&host_db.pool).await;
        let settings = settings(&filament, test_support::catalog().to_path_buf());
        let dryer = Uuid::new_v4();
        let added = crate::owner_sql!(
            &filament.pool,
            sqlx::query(
                "insert into places (id, code, kind, name) values ($1, $2, 'dryer', 'Test dryer')"
            )
            .bind(dryer)
            .bind(DRYER),
            execute
        )
        .unwrap();
        assert_eq!(added, 1);
        let (_wakes, material_wakes) = tokio::sync::watch::channel(());
        let (routes, _changes) = filament_service::mount(
            &settings,
            filament.pool.clone(),
            BundlePorts {
                identity: Arc::new(LocalIdentity::new(host.clone())),
                host: host.clone(),
                sources,
                machines: None,
                material_wakes,
                document: "index.html",
            },
        )
        .await
        .unwrap();
        let routes = routes.merge(manual_routes(host, monitor));
        Self {
            _host_db: host_db,
            filament,
            server: Server::start(routes).await,
            admin,
            dryer,
        }
    }

    async fn send(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut request = self.admin.request(method, self.url(path));
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.unwrap();
        (
            response.status(),
            response.json().await.unwrap_or(Value::Null),
        )
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.server.origin)
    }

    async fn connect(&self, address: &str) -> (Value, Value) {
        let (status, connection) = self
            .send(
                Method::PUT,
                SETTINGS,
                Some(json!({"url":address,"token":"local-fixture"})),
            )
            .await;
        assert_eq!(status, 200, "{connection}");
        let (status, devices) = self.send(Method::GET, DEVICES, None).await;
        assert_eq!(status, 200, "{devices}");
        (connection, devices)
    }

    async fn bind(&self, devices: &Value) -> (String, Value) {
        let path = format!("/api/filament/place-climate/{DRYER}");
        let (status, binding) = self
            .send(Method::PUT, &path, Some(sensors::binding(devices)))
            .await;
        assert_eq!(status, 200, "{binding}");
        (path, binding)
    }

    async fn enable_drying(&self) {
        let (status, body) = self
            .send(
                Method::PUT,
                DRYING,
                Some(json!({
                    "start_watts": 20.0, "standby_watts": 2.0, "start_seconds": 1, "stop_seconds": 1
                })),
            )
            .await;
        assert_eq!(status, 204, "{body}");
    }

    async fn expect_reading(&self, power: Option<f64>, energy: Option<f64>) {
        wait_for(&self.filament.pool, self.dryer, power, energy).await;
    }

    async fn wait_for_session(&self, expected: &str, watts: Option<f64>) -> Value {
        tokio::time::timeout(Duration::from_secs(12), self.session_after(expected, watts))
            .await
            .unwrap_or_else(|_| {
                panic!("automatic drying did not show a {expected} session with {watts:?} W")
            })
    }

    async fn session_after(&self, expected: &str, watts: Option<f64>) -> Value {
        loop {
            let (status, body) = self.send(Method::GET, DRYING, None).await;
            assert_eq!(status, 200, "{body}");
            if let Some(session) = matching_session(&body, expected, watts) {
                return session;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

fn matching_session(body: &Value, expected: &str, watts: Option<f64>) -> Option<Value> {
    let sessions = body["sessions"].as_array().unwrap();
    let session = sessions
        .iter()
        .find(|s| s["status"] == expected && s["watts"].as_f64() == watts)?;
    assert_eq!(sessions.len(), 1, "{body}");
    Some(session.clone())
}

async fn host_admin(pool: &HostPool) -> (prism3d_host::Host, Client) {
    let key = [7; 32];
    let prepared = prism3d_host::prepare_local(
        LocalConfig {
            session_key: key,
            providers: vec![],
            settings_key: None,
            replace_settings_key: false,
        },
        pool.clone(),
        Product::Prism3D,
        "https://prism3d.example".into(),
        None,
    )
    .await
    .unwrap();
    let profile = Uuid::from_u128(1);
    let passkey = Uuid::from_u128(2);
    macro_rules! install_admin {
        ($pool:expr) => {{
            sqlx::query(
                "insert into profiles (id, name, workshop_role) values ($1, 'Test admin', 'admin')",
            )
            .bind(profile)
            .execute($pool)
            .await
            .unwrap();
            sqlx::query(
                "insert into passkeys(id, profile_id, credential_id, credential, label)
                 values ($1, $2, $3, '{}', 'Test key')",
            )
            .bind(passkey)
            .bind(profile)
            .bind(passkey.as_bytes().as_slice())
            .execute($pool)
            .await
            .unwrap();
        }};
    }
    match pool {
        HostPool::Postgres(pool) => install_admin!(pool),
        HostPool::Sqlite(pool) => install_admin!(pool),
    }
    let cookie = way_cookie(&key, Way::Passkey(passkey), profile, 0);
    let mut defaults = reqwest::header::HeaderMap::new();
    let name = prism3d_identity::cookie_headers::SESSION_COOKIE;
    defaults.insert("cookie", format!("{name}={cookie}").parse().unwrap());
    (
        prepared.identity,
        Client::builder().default_headers(defaults).build().unwrap(),
    )
}

async fn assert_separate_stores(pool: &Database) {
    let separate: bool = match pool {
        Database::Postgres(pool) => {
            sqlx::query_scalar(
                "select to_regclass('printers') is null and to_regclass('home_assistant_connection') is null",
            )
            .fetch_one(pool)
            .await
        }
        Database::Sqlite(pool) => {
            sqlx::query_scalar(
                "select not exists (select 1 from sqlite_schema
                 where type = 'table' and name in ('printers', 'home_assistant_connection'))",
            )
            .fetch_one(pool)
            .await
        }
    }
    .unwrap();
    assert!(separate, "Filament does not store Machines or Host tables");
}

#[tokio::test]
async fn split_place_meter_publishes_bound_watts_and_outages_to_automatic_drying() {
    let split = Split::start().await;
    assert_separate_stores(&split.filament.pool).await;
    let sensors = sensors::Sensors::default();
    let address = remote(sensors.clone()).await;
    let (_, devices) = split.connect(&address).await;
    split.bind(&devices).await;
    split.expect_reading(Some(0.0), Some(1.2)).await;
    split.enable_drying().await;

    sensors.watts.send_replace("43");
    split.expect_reading(Some(43.0), Some(1.2)).await;
    sensors.watts.send_replace("47");
    let running = split.wait_for_session("active", Some(47.0)).await;
    assert_eq!(running["energy_kwh"], 0.0);

    sensors.online.store(false, Ordering::SeqCst);
    sensors.watts.send_replace("59");
    let stopped = split.wait_for_session("review", None).await;
    assert_eq!(stopped["reason"], "interrupted");
    assert_eq!(stopped["id"], running["id"]);
    assert_eq!(stopped["last_reading"], running["last_reading"]);

    sensors.online.store(true, Ordering::SeqCst);
    split.expect_reading(Some(59.0), Some(1.2)).await;
}

#[tokio::test]
async fn sqlite_host_keeps_the_admin_grant_and_dryer_source_through_filament_writes() {
    let (host, filament) = tokio::join!(HostDatabase::start_sqlite(), OwnerDatabase::fresh());
    let split = Split::serve(host, filament).await;
    let address = remote(sensors::Sensors::default()).await;
    let (_, devices) = split.connect(&address).await;
    let path = format!("/api/filament/place-climate/{DRYER}");
    let mut stale = sensors::binding(&devices);
    stale["source_id"] = json!(Uuid::nil());
    let (status, refused) = split.send(Method::PUT, &path, Some(stale)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "home_assistant_source_changed");

    let (_, binding) = split.bind(&devices).await;
    assert_eq!(binding["source_id"], devices["source_id"]);
    assert_eq!(binding["entities"]["power"], "sensor.watts");
    split.enable_drying().await;
    let (status, drying) = split.send(Method::GET, DRYING, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        drying["config"],
        json!({
            "start_watts": 20.0, "standby_watts": 2.0, "start_seconds": 1, "stop_seconds": 1
        })
    );
}

#[tokio::test]
async fn host_refuses_to_disconnect_when_filament_cannot_verify_that_bindings_are_clear() {
    let split = Split::start().await;
    let address = remote(sensors::Sensors::default()).await;
    let (connection, _) = split.connect(&address).await;
    let revision = connection["revision"].as_str().unwrap();
    let settings = format!("{SETTINGS}?revision={revision}");

    crate::owner_sql!(
        &split.filament.pool,
        sqlx::query("alter table place_climate_bindings rename to unavailable_bindings"),
        execute
    )
    .unwrap();
    assert_eq!(split.send(Method::DELETE, &settings, None).await.0, 503);
    let (status, saved) = split.send(Method::GET, SETTINGS, None).await;
    assert_eq!(status, 200);
    assert_eq!(saved["revision"], revision);

    crate::owner_sql!(
        &split.filament.pool,
        sqlx::query("alter table unavailable_bindings rename to place_climate_bindings"),
        execute
    )
    .unwrap();
    assert_eq!(split.send(Method::DELETE, &settings, None).await.0, 204);
}

#[tokio::test]
async fn split_source_cannot_disconnect_while_its_binding_exists() {
    let split = Split::start().await;
    let address = remote(sensors::Sensors::default()).await;
    let (connection, devices) = split.connect(&address).await;
    let (path, binding) = split.bind(&devices).await;
    let revision = connection["revision"].as_str().unwrap();
    let settings = format!("{SETTINGS}?revision={revision}");
    let (status, _) = split.send(Method::DELETE, &settings, None).await;
    assert_eq!(status, 409);
    assert_eq!(split.send(Method::GET, SETTINGS, None).await.1, connection);
    let reading = Client::new()
        .post(split.url(READINGS))
        .json(&sensors::request())
        .send()
        .await
        .unwrap();
    assert_eq!(reading.status(), 200);
    sensors::check(&reading.json().await.unwrap());
    let revision = binding["revision"].as_str().unwrap();
    assert_eq!(
        split
            .send(Method::DELETE, &format!("{path}?revision={revision}"), None)
            .await
            .0,
        204
    );
    assert_eq!(split.send(Method::DELETE, &settings, None).await.0, 204);
}

#[tokio::test]
async fn monitoring_only_reads_bound_climate_and_hides_the_connection() {
    let split = Split::start().await;
    let address = remote(sensors::Sensors::default()).await;
    let (_, devices) = split.connect(&address).await;
    split.bind(&devices).await;
    let guest = Client::new();
    let read = |entities: Value| {
        guest
            .post(split.url(READINGS))
            .json(&json!({"entities":entities}))
            .send()
    };
    assert_eq!(
        read(json!(["sensor.watts", "sensor.other"]))
            .await
            .unwrap()
            .status(),
        403
    );
    let response = read(sensors::request()["entities"].clone()).await.unwrap();
    assert_eq!(response.status(), 200);
    let snapshot = response.json::<Value>().await.unwrap();
    assert_eq!(snapshot["source"], "");
    sensors::check(&snapshot);
}

#[tokio::test]
async fn split_source_replacement_revokes_readings_while_a_provider_read_is_in_flight() {
    let split = Split::start().await;
    let sensors = sensors::Sensors::default();
    let address = remote(sensors.clone()).await;
    let (_, devices) = split.connect(&address).await;
    split.bind(&devices).await;
    split.expect_reading(Some(0.0), Some(1.2)).await;

    sensors.paused.store(true, Ordering::SeqCst);
    let reading = Client::new()
        .post(split.url(READINGS))
        .json(&sensors::request())
        .send();
    tokio::pin!(reading);
    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::select! {
            _ = sensors.waiting.notified() => (),
            response = &mut reading => panic!("provider read was not suspended: {response:?}"),
        }
    })
    .await
    .expect("the browser reading reaches the fixture");
    let replacement = remote(sensors::Sensors::default()).await;
    split.connect(&replacement).await;
    sensors.resume.notify_one();
    assert_eq!(reading.await.unwrap().status(), 409);
    assert!(readings(&split.filament.pool, split.dryer).await.is_empty());
}
