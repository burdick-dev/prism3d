//! The filament service against a disposable Postgres and the fixture catalog, for the tests
//! that change spools.

use filament_service::Settings;
use serde_json::Value;
use sqlx::PgPool;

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
    _postgres: test_support::Postgres,
    pub pool: PgPool,
    /// Only the print usage tests start a second service on the same database.
    #[allow(dead_code)]
    url: String,
    address: String,
    client: reqwest::Client,
}

pub async fn service() -> Service {
    service_on(test_support::migrated_by_prism3d().await).await
}

/// An open standalone installation. Service requests carry a local Admin session.
pub async fn standalone() -> Service {
    local::with_member().await.0
}

pub mod local;

/// The service on a database a test prepared, such as one holding rows an older migration left.
pub async fn service_on(postgres: test_support::Postgres) -> Service {
    service_with(postgres, test_support::catalog().to_path_buf()).await
}

/// The service reading a catalog of the test's own, from `catalog`.
pub async fn service_with(
    postgres: test_support::Postgres,
    catalog: std::path::PathBuf,
) -> Service {
    let url = postgres.url.clone();
    started(postgres, settings(&url, catalog)).await
}

/// The service asking the Tailscale API at `api`, such as a test's fake, instead of Tailscale's.
#[allow(dead_code)]
pub async fn service_asking_tailscale_at(api: &str) -> Service {
    let postgres = test_support::migrated_by_prism3d().await;
    let mut settings = settings(&postgres.url, test_support::catalog().to_path_buf());
    settings.tailscale_api = api.to_string();
    started(postgres, settings).await
}

async fn started(postgres: test_support::Postgres, settings: Settings) -> Service {
    let server = filament_service::start(&settings).await.expect("start");
    serving(postgres, server, workshop_client("admin"))
}

fn serving(
    postgres: test_support::Postgres,
    (listener, router): (tokio::net::TcpListener, axum::Router),
    client: reqwest::Client,
) -> Service {
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(filament_service::serve(listener, router));
    Service {
        pool: postgres.pool.clone(),
        url: postgres.url.clone(),
        _postgres: postgres,
        address,
        client,
    }
}

fn settings(url: &str, catalog: std::path::PathBuf) -> Settings {
    Settings {
        mode: filament_service::Mode::Bundled,
        database_url: url.to_string(),
        public_url: "https://prism3d.example".into(),
        bind: "127.0.0.1:0".parse().expect("address"),
        catalog,
        web_root: "/nonexistent/web".into(),
        tailscale_api: filament_service::DEFAULT_TAILSCALE_API.into(),
    }
}

/// Starts a second service on `first`'s database, as a restarted one would, and answers its
/// address. It stops with the test. Only the print usage tests use it.
#[allow(dead_code)]
pub async fn service_on_shared(first: &Service) -> String {
    let settings = settings(&first.url, test_support::catalog().to_path_buf());
    let (listener, router) = filament_service::start(&settings).await.expect("start");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(filament_service::serve(listener, router));
    address
}

/// Starts the service again on `first`'s database, reading the catalog in `catalog`, as a
/// restart with a newer or older image does, and waits until it has started. Only the spool
/// details tests use it.
#[allow(dead_code)]
pub async fn start_again(first: &Service, catalog: std::path::PathBuf) {
    let settings = settings(&first.url, catalog);
    let _started = filament_service::start(&settings).await.expect("start");
}

impl Service {
    pub async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let mut request = self
            .client
            .request(method, format!("http://{}{path}", self.address));
        if let Some(body) = body {
            request = request.json(&body);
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
        sqlx::query(
            "insert into spool_tags (id, spool_id, kind, value) \
             select gen_random_uuid(), id, 'bambu_rfid', $2 from spools where code = $1",
        )
        .bind(code)
        .bind(tag)
        .execute(&self.pool)
        .await
        .expect("tag");
    }

    /// The printer `printer` ("H2D") reading `tag` now in `position` of `holder` (`ams:0`, its
    /// AMS unit 0, or an external holder such as `external:255`), loaded with Bambu Lab PLA Basic
    /// in Basic Red's color, as the printer service writes it. `None` is loaded without a tag.
    #[allow(dead_code)]
    pub async fn reads(&self, printer: uuid::Uuid, holder: &str, position: i32, tag: Option<&str>) {
        sqlx::query(
            "insert into printers (id, name, model) values ($1, 'H2D', 'H2D') \
             on conflict (id) do nothing",
        )
        .bind(printer)
        .execute(&self.pool)
        .await
        .expect("printer");
        let unit = holder
            .strip_prefix("ams:")
            .map(|id| id.parse::<i32>().expect("unit"));
        sqlx::query(
            "insert into printer_positions (printer_id, holder, unit_id, unit_model, label, \
             position, loaded, material, color, brand, product, tag_kind, tag) \
             values ($1, $2, $3, case when $3 is null then null else 'AMS 2 Pro' end, \
             case when $3 is null then 'External right' end, $4, true, 'PLA', '#C42F22', \
             'Bambu Lab', 'PLA Basic', case when $5::text is null then null else 'bambu_rfid' end, \
             $5) on conflict (printer_id, holder, position) do update set attached = true, \
             loaded = true, tag_kind = excluded.tag_kind, tag = excluded.tag, seen_at = now()",
        )
        .bind(printer)
        .bind(holder)
        .bind(unit)
        .bind(position)
        .bind(tag)
        .execute(&self.pool)
        .await
        .expect("position");
    }

    /// The code of the spool added `nth`, from 1, for tests that add several in turn.
    #[allow(dead_code)]
    pub async fn code(&self, nth: i64) -> String {
        sqlx::query_scalar("select code from spools where number = $1")
            .bind(nth)
            .fetch_one(&self.pool)
            .await
            .expect("code")
    }

    /// Adds one spool and answers its code.
    pub async fn add(&self, form: Value) -> String {
        let (status, body) = self.post("/api/filament/spools", form).await;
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
