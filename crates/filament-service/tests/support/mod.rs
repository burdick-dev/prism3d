//! The filament service against a disposable Postgres and the fixture catalog, for the tests
//! that change spools.

use filament_service::Settings;
use serde_json::Value;
use sqlx::PgPool;

pub const BASIC_RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";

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
    let settings = settings(&url, catalog);
    let (listener, router) = filament_service::start(&settings).await.expect("start");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(filament_service::serve(listener, router));
    Service {
        pool: postgres.pool.clone(),
        _postgres: postgres,
        url,
        address,
        client: reqwest::Client::new(),
    }
}

fn settings(url: &str, catalog: std::path::PathBuf) -> Settings {
    Settings {
        database_url: url.to_string(),
        public_url: "https://prism3d.example".into(),
        bind: "127.0.0.1:0".parse().expect("address"),
        catalog,
        web_root: "/nonexistent/web".into(),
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

    pub async fn get(&self, path: &str) -> Value {
        self.send(reqwest::Method::GET, path, None).await.1
    }

    pub async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        self.send(reqwest::Method::POST, path, Some(body)).await
    }

    /// Adds one spool and answers its number.
    pub async fn add(&self, form: Value) -> i64 {
        let (status, body) = self.post("/api/filament/spools", form).await;
        assert_eq!(status, 201, "{body}");
        body["spools"][0]["number"].as_i64().expect("number")
    }
}

pub fn kinds(spool: &Value) -> Vec<String> {
    spool["history"]
        .as_array()
        .expect("history")
        .iter()
        .map(|event| event["kind"].as_str().expect("kind").to_string())
        .collect()
}
