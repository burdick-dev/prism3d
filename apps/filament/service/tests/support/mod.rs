//! The Filament service against a disposable owner database and the fixture catalog.

use std::sync::Mutex;

use chrono::SubsecRound;
use filament_service::{Database, Settings};
use serde_json::Value;
use sqlx::PgPool;

pub mod database;
mod material_report;
mod workshop;

pub use database::OwnerDatabase;

pub const BASIC_RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";

/// The attribution a copy of Bambu Lab PLA Basic carries: the notice its two catalogs' licenses
/// ask for, as the test catalog's `sources` rows word it.
pub const BAMBU_BASIC_CREDIT: &str = "Catalog data from the Open Filament Database (SimplyPrint, \
    MIT, https://openfilamentdatabase.org) and OpenPrintTag (Prusa Research, MIT, \
    https://openprinttag.org). Each value names the catalog it came from. Wrong color or setting? \
    Correct it at that catalog.";

/// The headers a private listener receives from the workshop proxy.
pub fn workshop_client(role: &'static str) -> reqwest::Client {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        "x-prism3d-role",
        reqwest::header::HeaderValue::from_static(role),
    );
    if role != "guest" {
        headers.insert(
            "x-prism3d-profile",
            uuid::Uuid::new_v4().to_string().parse().unwrap(),
        );
    }
    reqwest::Client::builder()
        .default_headers(headers)
        .build()
        .unwrap()
}

/// Skip a service timer on this test's runtime. Resume before waiting for real I/O:
/// a paused clock otherwise jumps to the timeout while the database or socket is busy.
#[allow(dead_code)]
pub async fn advance(duration: std::time::Duration) {
    tokio::time::pause();
    tokio::time::advance(duration).await;
    tokio::time::resume();
}

pub struct Service {
    servers: Mutex<Vec<Server>>,
    database: OwnerDatabase,
    _host: test_support::Postgres,
    pub pool: Database,
    /// Sign-in and shared configuration are never stored with inventory.
    pub host_pool: PgPool,
    /// Only the bundled fixture registers Machines.
    pub machines_pool: PgPool,
    workshop: Option<workshop::Workshop>,
    address: String,
    client: reqwest::Client,
}

struct Server(tokio::task::JoinHandle<Result<(), filament_service::StartError>>);

impl Drop for Server {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub async fn service() -> Service {
    service_on(OwnerDatabase::fresh().await).await
}

/// An open standalone installation. Service requests carry a local Admin session.
pub async fn standalone() -> Service {
    local::with_member().await.0
}

pub mod local;

/// The service with an isolated workshop and a Filament database prepared by the test.
pub async fn service_on(database: OwnerDatabase) -> Service {
    service_with(database, test_support::catalog().to_path_buf()).await
}

/// The service reading a catalog of the test's own, from `catalog`.
pub async fn service_with(database: OwnerDatabase, catalog: std::path::PathBuf) -> Service {
    let settings = settings(&database, catalog);
    started(database, settings).await
}

/// The service asking the Tailscale API at `api`, such as a test's fake, instead of Tailscale's.
#[allow(dead_code)]
pub async fn service_asking_tailscale_at(api: &str) -> Service {
    let database = OwnerDatabase::fresh().await;
    let mut settings = settings(&database, test_support::catalog().to_path_buf());
    settings.tailscale_api = api.to_string();
    started(database, settings).await
}

async fn started(database: OwnerDatabase, settings: Settings) -> Service {
    let (host, machines) = tokio::join!(
        test_support::host_database(),
        test_support::machines_database()
    );
    let workshop = workshop::Workshop::new(&host.pool, machines);
    let server = workshop.start(&settings).await;
    if std::env::var_os("P790_LANE").is_some()
        && let Database::Postgres(pool) = &database.pool
    {
        // A clone inherits this field; it is not a new DDL execution.
        let nanos: i64 = sqlx::query_scalar(
            "select execution_time from _sqlx_migrations where version=1 and success",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        use std::io::Write;
        writeln!(
            std::io::stderr().lock(),
            "p790 inventory_sqlx {}",
            nanos / 1000
        )
        .unwrap();
    }
    serving(
        database,
        host,
        Some(workshop),
        server,
        workshop_client("admin"),
    )
}

fn serving(
    database: OwnerDatabase,
    host: test_support::Postgres,
    workshop: Option<workshop::Workshop>,
    (listener, router): (tokio::net::TcpListener, axum::Router),
    client: reqwest::Client,
) -> Service {
    let address = listener.local_addr().expect("address").to_string();
    let server = Server(tokio::spawn(filament_service::serve(listener, router)));
    // Standalone does not register Machines; its schema has no machine tables.
    let machines_pool = workshop
        .as_ref()
        .map_or(&host.pool, |peer| peer.pool())
        .clone();
    Service {
        servers: Mutex::new(vec![server]),
        pool: database.pool.clone(),
        host_pool: host.pool.clone(),
        machines_pool,
        database,
        _host: host,
        workshop,
        address,
        client,
    }
}

pub fn settings(database: &OwnerDatabase, catalog: std::path::PathBuf) -> Settings {
    let mut settings = Settings::from_lookup(|name| match name {
        "FILAMENT_MODE" => Some("bundled".into()),
        "PRISM3D_PUBLIC_URL" => Some("https://prism3d.example".into()),
        "FILAMENT_BIND" => Some("127.0.0.1:0".into()),
        _ => database.setting(name),
    })
    .expect("test Filament settings");
    settings.catalog = catalog;
    settings.web_root = "/nonexistent/web".into();
    settings
}

/// Starts a second worker on the same owner databases, as a restarted one would.
#[allow(dead_code)]
pub async fn service_on_shared(first: &Service) -> String {
    let settings = settings(&first.database, test_support::catalog().to_path_buf());
    let (listener, router) = first
        .workshop
        .as_ref()
        .expect("bundled fixture")
        .start(&settings)
        .await;
    let address = listener.local_addr().expect("address").to_string();
    first
        .servers
        .lock()
        .expect("fixture servers")
        .push(Server(tokio::spawn(filament_service::serve(
            listener, router,
        ))));
    address
}

/// Attempts a restart on `first`'s database with the given catalog.
#[allow(dead_code)]
pub async fn start_again(
    first: &Service,
    catalog: std::path::PathBuf,
) -> Result<(), filament_service::StartError> {
    filament_service::start(&settings(&first.database, catalog))
        .await
        .map(drop)
}

impl Service {
    /// Use a different admitted browser for this fixture's default requests.
    pub fn with_client(mut self, client: reqwest::Client) -> Self {
        self.client = client;
        self
    }

    /// Simulates the native wake from Machines after a fixture report commits.
    pub fn wake_materials(&self) {
        self.workshop.as_ref().expect("bundled fixture").wake();
    }

    /// Runs the same catch-up as the worker and waits for its Filament writes.
    pub async fn catch_up_materials(&self) {
        self.workshop
            .as_ref()
            .expect("bundled fixture")
            .catch_up(&self.pool)
            .await;
    }

    pub async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        self.send_reviewed(method, path, body, None).await
    }

    /// Sends an optional review explicitly obtained before the placement request.
    pub async fn send_reviewed(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
        review: Option<&str>,
    ) -> (u16, Value) {
        let mut request = self.client.request(method, self.url(path));
        if let Some(body) = body {
            request = request.json(&body);
        }
        if let Some(review) = review {
            request = request.header("X-Filament-Placement-Review", review);
        }
        let response = request.send().await.expect("request");
        let status = response.status().as_u16();
        (status, response.json().await.unwrap_or(Value::Null))
    }

    /// The whole answer, for files such as labels. Only the label tests use it.
    #[allow(dead_code)]
    pub async fn fetch(&self, path: &str) -> reqwest::Response {
        self.client
            .get(format!("http://{}{path}", self.address))
            .send()
            .await
            .expect("request")
    }

    /// The answer to `path` for an admitted Guest, without following a redirect: its status,
    /// and where it sends the browser. Only the spool code tests use it.
    #[allow(dead_code)]
    pub async fn visit(&self, path: &str) -> (u16, Option<String>) {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("client");
        let response = client
            .get(format!("http://{}{path}", self.address))
            .header("x-prism3d-role", "guest")
            .send()
            .await
            .expect("request");
        let location = response
            .headers()
            .get("location")
            .map(|value| value.to_str().expect("location").to_string());
        (response.status().as_u16(), location)
    }

    /// The full address of `path` on this service, for a request the helpers here do not make.
    /// Only the API client tests use it.
    #[allow(dead_code)]
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    /// Every test but the change stream's reads answers with it.
    #[allow(dead_code)]
    pub async fn get(&self, path: &str) -> Value {
        self.send(reqwest::Method::GET, path, None).await.1
    }

    pub async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        self.send(reqwest::Method::POST, path, Some(body)).await
    }

    /// Links the RFID tag `tag` to spool `code` as a fixture, for the tests of what a printer
    /// reports about a spool already tagged. Linking through the API needs the printer to read
    /// the tag in a slot at that moment (`rfid_tags` tests).
    #[allow(dead_code)]
    pub async fn tag(&self, code: &str, tag: &str) {
        crate::owner_sql!(
            &self.pool,
            sqlx::query(
                "insert into spool_tags (id, spool_id, kind, value) \
             select $3, id, 'bambu_rfid', $2 from spools where code = $1",
            )
            .bind(code)
            .bind(tag)
            .bind(uuid::Uuid::new_v4()),
            execute
        )
        .expect("tag");
    }

    /// Timestamp a simulated observation relative to preceding inventory writes.
    /// The fixture runs native SQLite on the test host and PostgreSQL in Docker;
    /// those clocks need not agree to the precision of a spool visit.
    pub async fn observation_time(&self) -> chrono::DateTime<chrono::Utc> {
        match &self.pool {
            Database::Postgres(pool) => sqlx::query_scalar("select clock_timestamp()")
                .fetch_one(pool)
                .await
                .expect("inventory clock"),
            Database::Sqlite(_) => chrono::Utc::now().trunc_subsecs(6),
        }
    }

    /// The printer `printer` ("H2D") reading `tag` now in `position` of `holder` (`ams:0`, its
    /// AMS unit 0, or an external holder such as `external:255`), loaded with Bambu Lab PLA Basic
    /// in Basic Red's color. This seeds the current snapshot, not historical evidence.
    #[allow(dead_code)]
    pub async fn reads(&self, printer: uuid::Uuid, holder: &str, position: i32, tag: Option<&str>) {
        let mut tx = self
            .machines_pool
            .begin()
            .await
            .expect("workshop transaction");
        material_report::write(&mut tx, printer, holder, position, tag, None).await;
        tx.commit().await.expect("commit slot report");
    }

    /// Commits a changed current tag and its retained occupancy fact together.
    pub async fn report_tag(&self, printer: uuid::Uuid, holder: &str, position: i32, tag: &str) {
        let observed = self.observation_time().await;
        let mut tx = self
            .machines_pool
            .begin()
            .await
            .expect("workshop transaction");
        let observed_at = material_report::write(
            &mut tx,
            printer,
            holder,
            position,
            Some(tag),
            Some(observed),
        )
        .await;
        material_report::record_tag(&mut tx, printer, holder, position, tag, observed_at).await;
        tx.commit().await.expect("commit occupancy fact");
    }

    /// Reads the requested position the same way a browser prepares a placement.
    pub async fn slot_review(
        &self,
        printer: uuid::Uuid,
        holder: &str,
        position: i32,
    ) -> Option<String> {
        let location = holder.strip_prefix("ams:").map_or_else(
            || format!("holder={}", urlencoding::encode(holder)),
            |unit| format!("unit_id={unit}&slot={position}"),
        );
        let path = format!("/api/filament/printer-slot?printer={printer}&{location}");
        let slot = self.get(&path).await;
        slot["placement_review"].as_str().map(str::to_owned)
    }

    /// The code of the spool added `nth`, from 1, for tests that add several in turn.
    #[allow(dead_code)]
    pub async fn code(&self, nth: i64) -> String {
        crate::owner_sql!(
            &self.pool,
            sqlx::query_scalar("select code from spools where number = $1").bind(nth),
            fetch_one
        )
        .expect("code")
    }

    /// Adds one spool and answers its code.
    pub async fn add(&self, form: Value) -> String {
        self.add_reviewed(form, None).await
    }

    /// Adds one spool after a Machines placement review and answers its code.
    pub async fn add_reviewed(&self, form: Value, review: Option<&str>) -> String {
        let (status, body) = self
            .send_reviewed(
                reqwest::Method::POST,
                "/api/filament/spools",
                Some(form),
                review,
            )
            .await;
        assert_eq!(status, 201, "{body}");
        body["spools"][0]["code"]
            .as_str()
            .expect("code")
            .to_string()
    }
}

#[allow(dead_code)]
pub fn kinds(spool: &Value) -> Vec<String> {
    spool["history"]
        .as_array()
        .expect("history")
        .iter()
        .map(|event| event["kind"].as_str().expect("kind").to_string())
        .collect()
}

/// Checks public API answers against `api/v1.yaml`. Only the public API tests use it.
#[allow(dead_code)]
pub mod contract;

/// A client of the public API. Only the public API tests use it.
#[allow(dead_code)]
pub mod public;

/// A client of the Spoolman-compatible API. Only the Spoolman tests use it.
#[allow(dead_code)]
pub mod spoolman;
