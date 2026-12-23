//! Actual Host and Filament adapters over isolated Postgres databases.

use std::{sync::Arc, sync::atomic::Ordering, time::Duration};

use axum::Router;
use filament_service::place_climate::{Sensors, Sources};
use filament_service::{BundlePorts, Mode, Settings};
use prism3d_contracts::host::{
    configuration_v1::bind_source_configuration,
    source_bindings_v1::bind_source_bindings,
    source_bindings_v1::{BindingPresence, BindingReadError, SourceBindings},
};
use prism3d_home_assistant::{HomeAssistantMonitor, manual_routes};
use prism3d_host::{LocalConfig, LocalIdentity, PostgresSourceConfiguration, Product};
use prism3d_identity::cookie::{Way, way_cookie};
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use sqlx::postgres::PgListener;
use test_support::Postgres;
use tokio::{net::TcpListener, task::JoinHandle};
use uuid::Uuid;

use super::{DEVICES, READINGS, SETTINGS, remote};
use crate::sensors;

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
    _host_db: Postgres,
    filament: Postgres,
    server: Server,
    admin: Client,
    dryer: String,
}

impl Split {
    async fn start() -> Self {
        let (host_db, filament) = tokio::join!(
            test_support::migrated_by_prism3d(),
            test_support::postgres()
        );
        filament_service::migrate(&filament.pool).await.unwrap();
        let (source_grant, source_access) = bind_source_configuration();
        let (bindings_grant, bindings_access) = bind_source_bindings();
        let sources = Sources::from_release(
            Arc::new(PostgresSourceConfiguration::new(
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
        let (host, admin) = host_admin(&host_db).await;
        let settings = Settings {
            mode: Mode::Bundled,
            database_url: filament.url.clone(),
            bind: "127.0.0.1:0".parse().unwrap(),
            catalog: test_support::catalog().into(),
            public_url: "https://prism3d.example".into(),
            web_root: "/nonexistent/web".into(),
            tailscale_api: filament_service::DEFAULT_TAILSCALE_API.into(),
        };
        let dryer: String = sqlx::query_scalar(
            "insert into places (id, kind, name) values (gen_random_uuid(), 'dryer', 'Test dryer')
             returning code",
        )
        .fetch_one(&filament.pool)
        .await
        .unwrap();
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
        let path = format!("/api/filament/place-climate/{}", self.dryer);
        let (status, binding) = self
            .send(Method::PUT, &path, Some(sensors::binding(devices)))
            .await;
        assert_eq!(status, 200, "{binding}");
        (path, binding)
    }

    async fn enable_drying(&self) {
        let drying = format!("/api/filament/automatic-drying/{}", self.dryer);
        let (status, body) = self
            .send(
                Method::PUT,
                &drying,
                Some(json!({
                    "start_watts": 20.0, "standby_watts": 2.0, "start_seconds": 1, "stop_seconds": 1
                })),
            )
            .await;
        assert_eq!(status, 204, "{body}");
    }
}

async fn host_admin(db: &Postgres) -> (prism3d_host::Host, Client) {
    let key = [7; 32];
    let prepared = prism3d_host::prepare_local(
        LocalConfig {
            session_key: key,
            providers: vec![],
            settings_key: None,
            replace_settings_key: false,
        },
        db.pool.clone(),
        Product::Prism3D,
        "https://prism3d.example".into(),
        None,
    )
    .await
    .unwrap();
    let (profile, passkey): (Uuid, Uuid) = sqlx::query_as(
        "with profile as (
            insert into profiles (id, name, workshop_role)
            values (gen_random_uuid(), 'Test admin', 'admin') returning id
         ), passkey as (
            insert into passkeys(id, profile_id, credential_id, credential, label)
            select gen_random_uuid(), id, uuid_send(gen_random_uuid()), '{}', 'Test key' from profile
            returning id, profile_id
         ) select profile_id, id from passkey",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let cookie = way_cookie(&key, Way::Passkey(passkey), profile, 0);
    let mut defaults = reqwest::header::HeaderMap::new();
    let name = prism3d_identity::cookie_headers::SESSION_COOKIE;
    defaults.insert("cookie", format!("{name}={cookie}").parse().unwrap());
    (
        prepared.identity,
        Client::builder().default_headers(defaults).build().unwrap(),
    )
}

async fn samples(split: &Split) -> PgListener {
    let mut listener = PgListener::connect_with(&split.filament.pool)
        .await
        .unwrap();
    listener.listen("test_dryer_sample").await.unwrap();
    sqlx::raw_sql(
        "create function notify_test_dryer_sample() returns trigger language plpgsql as $$
         begin
             perform pg_notify('test_dryer_sample', json_build_array(new.watts, new.kwh)::text);
             return null;
         end $$;
         create trigger notify_test_dryer_sample after insert on dryer_samples
             for each row execute function notify_test_dryer_sample();",
    )
    .execute(&split.filament.pool)
    .await
    .unwrap();
    listener
}

async fn expect_sample(listener: &mut PgListener, value: Option<f64>) {
    let energy = tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            let notice = listener.recv().await.unwrap();
            let (watts, energy): (Option<f64>, Option<f64>) =
                serde_json::from_str(notice.payload()).unwrap();
            if watts == value {
                return energy;
            }
        }
    })
    .await
    .expect("Home Assistant's bound snapshot reaches the dryer inbox");
    if value.is_some() {
        assert_eq!(energy, Some(1.2));
    }
}

#[tokio::test]
async fn split_place_meter_publishes_bound_watts_and_outages_to_automatic_drying() {
    let split = Split::start().await;
    let stores: (bool, bool) = sqlx::query_as(
        "select to_regclass('printers') is null, to_regclass('home_assistant_connection') is null",
    )
    .fetch_one(&split.filament.pool)
    .await
    .unwrap();
    assert_eq!(stores, (true, true));
    let sensors = sensors::Sensors::default();
    let address = remote(sensors.clone()).await;
    let (_, devices) = split.connect(&address).await;
    split.bind(&devices).await;
    let mut listener = samples(&split).await;
    split.enable_drying().await;
    sensors.watts.send_replace("43");
    expect_sample(&mut listener, Some(43.0)).await;
    sensors.online.store(false, Ordering::SeqCst);
    sensors.watts.send_replace("59");
    expect_sample(&mut listener, None).await;
    sensors.online.store(true, Ordering::SeqCst);
    expect_sample(&mut listener, Some(59.0)).await;
}

#[tokio::test]
async fn an_unreadable_filament_store_cannot_confirm_that_a_source_is_clear() {
    let filament = test_support::postgres().await;
    filament_service::migrate(&filament.pool).await.unwrap();
    let (grant, access) = bind_source_bindings();
    let sensors = Sensors::new(filament.pool.clone(), access);
    let source = Uuid::new_v4().into();
    assert_eq!(
        sensors.binding_presence(&grant, source).await,
        Ok(BindingPresence::Clear)
    );
    sqlx::query("alter table place_climate_bindings rename to unavailable_bindings")
        .execute(&filament.pool)
        .await
        .unwrap();
    assert_eq!(
        sensors.binding_presence(&grant, source).await,
        Err(BindingReadError::Unavailable)
    );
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
    let mut listener = samples(&split).await;
    split.enable_drying().await;
    sensors.watts.send_replace("43");
    expect_sample(&mut listener, Some(43.0)).await;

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
    let remaining: i64 = sqlx::query_scalar("select count(*) from place_sensor_observations")
        .fetch_one(&split.filament.pool)
        .await
        .unwrap();
    assert_eq!(remaining, 0);
}
