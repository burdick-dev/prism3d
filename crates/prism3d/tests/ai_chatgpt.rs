//! Settings → AI providers → ChatGPT (ADR 0027): connected once for the workshop by signing in with
//! ChatGPT, saved only once the plan lists its models, and refreshed as its sign-in expires.

mod common;
#[path = "ai_chatgpt/fake.rs"]
mod fake;

use std::time::Duration;

use reqwest::Method;
use reqwest::StatusCode;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;
use url::Url;
use uuid::Uuid;

use fake::Accounts;
use fake::CLIENT_ID;

struct Workshop {
    url: String,
    pool: PgPool,
    provider: Uuid,
    accounts: Accounts,
}

impl Workshop {
    async fn new(pool: &PgPool, settings_key: Option<prism3d::SettingsKey>) -> Self {
        let provider = common::test_provider();
        let id = provider.id;
        let accounts = fake::accounts().await;
        let ai_reach = prism3d::AiReach {
            endpoints: prism3d::AiEndpoints {
                anthropic: "http://127.0.0.1:9/v1".to_string(),
                openai: format!("{}/v1", accounts.base),
                gemini: "http://127.0.0.1:9/v1beta".to_string(),
                xai: "http://127.0.0.1:9/v1".to_string(),
                chatgpt_auth: accounts.base.clone(),
            },
            timeout: Duration::from_secs(2),
            most_bytes: 64 * 1024,
        };
        let options = common::Options {
            providers: vec![provider],
            settings_key,
            ai_reach,
            ..common::Options::default()
        };
        let app = common::serve_with(pool, options).await;
        Self {
            url: format!("{}/api/ai", app.url),
            pool: pool.clone(),
            provider: id,
            accounts,
        }
    }

    async fn person(&self) -> String {
        let profile = common::add_profile(&self.pool, "Ada").await;
        let cookie = prism3d::session_cookie(common::session_key(), self.provider, profile);
        format!("prism3d_session={cookie}")
    }

    async fn send(
        &self,
        cookie: &str,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut request = common::client()
            .request(method, format!("{}{path}", self.url))
            .header("cookie", cookie);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.expect("send");
        let status = response.status();
        assert_eq!(response.headers()["cache-control"], "no-store");
        (status, response.json().await.unwrap_or(Value::Null))
    }

    /// Starts a sign-in; answers the address that opens it.
    async fn start(&self, cookie: &str) -> Url {
        self.start_replacing(cookie, None).await
    }

    /// Starts a sign-in that replaces `connection`, as the person saw it, if one is given.
    async fn start_replacing(&self, cookie: &str, connection: Option<&Value>) -> Url {
        let body = match connection {
            Some(seen) => {
                json!({ "replacing": { "id": seen["id"], "revision": seen["updated_at"] } })
            }
            None => json!({}),
        };
        let (status, started) = self
            .send(cookie, Method::POST, "/chatgpt/sign-in", Some(body))
            .await;
        assert_eq!(status, StatusCode::OK, "{started}");
        Url::parse(started["address"].as_str().expect("an address")).expect("a url")
    }

    /// Starts a sign-in, approves it at ChatGPT with `code`, and answers the address the browser
    /// is then sent to.
    async fn approved(&self, cookie: &str, code: &str) -> String {
        self.approved_replacing(cookie, code, None).await
    }

    /// As [`Self::approved`], for a sign-in that replaces `connection`.
    async fn approved_replacing(
        &self,
        cookie: &str,
        code: &str,
        connection: Option<&Value>,
    ) -> String {
        let address = self.start_replacing(cookie, connection).await;
        let pair = |name: &str| {
            address
                .query_pairs()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.into_owned())
                .expect(name)
        };
        self.accounts
            .approve(code, &pair("nonce"), &pair("code_challenge"));
        format!(
            "http://127.0.0.1:1455/auth/callback?code={code}&scope=openid&state={}&client_id={CLIENT_ID}",
            pair("state")
        )
    }

    /// Connects ChatGPT with a sign-in approved with `code`; answers the connection.
    async fn connected(&self, cookie: &str, code: &str) -> Value {
        let pasted = self.approved(cookie, code).await;
        let (status, connected) = self.finish(cookie, &pasted).await;
        assert_eq!(status, StatusCode::CREATED, "{connected}");
        connected
    }

    /// Signs in again in place of `connection`, approved with `code`.
    async fn replaced(&self, cookie: &str, code: &str, connection: &Value) -> (StatusCode, Value) {
        let pasted = self
            .approved_replacing(cookie, code, Some(connection))
            .await;
        self.finish(cookie, &pasted).await
    }

    async fn finish(&self, cookie: &str, pasted: &str) -> (StatusCode, Value) {
        let body = json!({ "address": pasted });
        self.send(cookie, Method::POST, "/chatgpt/sign-in/finish", Some(body))
            .await
    }

    async fn listed(&self, cookie: &str) -> Vec<Value> {
        let (status, read) = self.send(cookie, Method::GET, "/providers", None).await;
        assert_eq!(status, StatusCode::OK);
        read["providers"].as_array().expect("a list").clone()
    }

    async fn models(&self, cookie: &str, id: &Value) -> (StatusCode, Value) {
        let path = format!("/providers/{}/models", id.as_str().expect("an id"));
        self.send(cookie, Method::GET, &path, None).await
    }

    async fn sealed(&self) -> Vec<u8> {
        sqlx::query_scalar("select sealed_key from ai_providers where kind = 'chatgpt'")
            .fetch_one(&self.pool)
            .await
            .expect("a sealed sign-in")
    }
}

/// A workshop with a settings key, and Ada signed in to it. The database lives as long as the first value.
async fn signed_in() -> (common::Database, Workshop, String) {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person().await;
    (db, workshop, ada)
}

fn settings_key() -> Option<prism3d::SettingsKey> {
    prism3d::SettingsKey::from_hex(&"ab".repeat(32))
}

#[path = "ai_chatgpt/connect.rs"]
mod connect;
#[path = "ai_chatgpt/read.rs"]
mod read;
#[path = "ai_chatgpt/refresh.rs"]
mod refresh;
#[path = "ai_chatgpt/remove.rs"]
mod remove;
