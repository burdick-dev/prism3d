//! Settings → AI provider (ADR 0027): the server default, each profile's own in its place, and keys
//! that are sealed and never sent back.

#[path = "ai_providers/checks.rs"]
mod checks;
mod common;
#[path = "ai_providers/fake.rs"]
mod fake;

use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

const KEY: &str = "sk-test-0123456789";

struct Workshop {
    url: String,
    pool: PgPool,
    provider: Uuid,
    /// The fake provider's `host:port`.
    fake: String,
}

impl Workshop {
    async fn new(pool: &PgPool, settings_key: Option<prism3d::SettingsKey>) -> Self {
        let provider = common::test_provider();
        let id = provider.id;
        let fake = fake::provider().await;
        let ai_reach = prism3d::AiReach {
            endpoints: prism3d::AiEndpoints {
                anthropic: format!("http://{fake}/v1"),
                openai: format!("http://{fake}/v1"),
                gemini: format!("http://{fake}/v1beta"),
            },
            timeout: Duration::from_secs(1),
            most_bytes: 64 * 1024,
        };
        let app = common::serve_with(
            pool,
            common::Options {
                providers: vec![provider],
                settings_key,
                ai_reach,
                ..common::Options::default()
            },
        )
        .await;
        Self {
            url: format!("{}/api/ai/providers", app.url),
            pool: pool.clone(),
            provider: id,
            fake,
        }
    }

    async fn person(&self, name: &str) -> String {
        let profile = Uuid::new_v4();
        sqlx::query("insert into profiles (id, name) values ($1, $2)")
            .bind(profile)
            .bind(name)
            .execute(&self.pool)
            .await
            .expect("insert test profile");
        let cookie = prism3d::session_cookie(common::session_key(), self.provider, profile);
        format!("prism3d_session={cookie}")
    }

    async fn read(&self, cookie: &str) -> Value {
        let response = common::client()
            .get(&self.url)
            .header(header::COOKIE, cookie)
            .send()
            .await
            .expect("read AI providers");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        response.json().await.expect("AI providers JSON")
    }

    async fn put(&self, cookie: &str, which: &str, form: Value) -> (StatusCode, Value) {
        let response = common::client()
            .put(format!("{}/{which}", self.url))
            .header(header::COOKIE, cookie)
            .json(&form)
            .send()
            .await
            .expect("save an AI provider");
        let status = response.status();
        let text = response.text().await.expect("save reply");
        assert!(!text.contains(KEY), "a reply carried the key: {text}");
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    /// The fake provider at `path`, confirmed on the network, with no key or `key`.
    fn local(&self, path: &str, key: Option<&str>) -> Value {
        let address = format!("http://{}/{path}", self.fake);
        compatible(&address, Some(&self.fake), key)
    }

    /// The fake provider under its other name, `localhost`: another address, at `path`.
    fn elsewhere(&self, path: &str) -> Value {
        let host = self.fake.replace("127.0.0.1", "localhost");
        compatible(&format!("http://{host}/{path}"), Some(&host), None)
    }

    async fn delete(&self, cookie: &str, which: &str) -> Value {
        let response = common::client()
            .delete(format!("{}/{which}", self.url))
            .header(header::COOKIE, cookie)
            .send()
            .await
            .expect("remove an AI provider");
        assert_eq!(response.status(), StatusCode::OK);
        response.json().await.expect("remove reply")
    }

    /// The models `which` would offer for `form`, sent without its model as Settings does.
    async fn models(&self, cookie: &str, which: &str, mut form: Value) -> (StatusCode, Value) {
        form.as_object_mut().map(|form| form.remove("model"));
        let response = common::client()
            .post(format!("{}/{which}/models", self.url))
            .header(header::COOKIE, cookie)
            .json(&form)
            .send()
            .await
            .expect("list models");
        let status = response.status();
        let text = response.text().await.expect("models reply");
        assert!(!text.contains(KEY), "a reply carried the key: {text}");
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn sealed_keys(&self) -> Vec<Vec<u8>> {
        sqlx::query_scalar("select sealed_key from ai_providers where sealed_key is not null")
            .fetch_all(&self.pool)
            .await
            .expect("read sealed keys")
    }
}

fn anthropic(key: Option<&str>) -> Value {
    json!({ "kind": "anthropic", "model": "claude-sonnet-5-5", "key": key })
}

fn compatible(address: &str, confirmed: Option<&str>, key: Option<&str>) -> Value {
    json!({
        "kind": "openai_compatible",
        "model": "qwen3-vl",
        "address": address,
        "confirmed_host": confirmed,
        "key": key,
    })
}

fn settings_key() -> Option<prism3d::SettingsKey> {
    prism3d::SettingsKey::from_hex(&"5a".repeat(32))
}

#[tokio::test]
async fn only_a_signed_in_profile_reads_or_sets_a_provider() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let client = common::client();
    let read = client.get(&workshop.url).send().await.expect("read");
    assert_eq!(read.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(read.headers()[header::CACHE_CONTROL], "no-store");
    let save = client
        .put(format!("{}/server", workshop.url))
        .json(&anthropic(Some(KEY)))
        .send()
        .await
        .expect("save");
    assert_eq!(save.status(), StatusCode::UNAUTHORIZED);
    let remove = client
        .delete(format!("{}/mine", workshop.url))
        .send()
        .await
        .expect("remove");
    assert_eq!(remove.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_saved_key_is_sealed_and_never_sent_back() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let (status, saved) = workshop.put(&ada, "server", anthropic(Some(KEY))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["used"], "server");
    assert_eq!(saved["keeps_keys"], true);
    assert_eq!(saved["mine"], Value::Null);
    let server = &saved["server"];
    assert_eq!(server["kind"], "anthropic");
    assert_eq!(server["model"], "claude-sonnet-5-5");
    assert_eq!(server["has_key"], true);
    assert_eq!(server["address"], Value::Null);
    let sealed = workshop.sealed_keys().await;
    assert_eq!(sealed.len(), 1);
    assert!(
        !sealed[0]
            .windows(KEY.len())
            .any(|part| part == KEY.as_bytes())
    );
    assert!(!workshop.read(&ada).await.to_string().contains(KEY));
}

#[tokio::test]
async fn your_own_provider_replaces_the_server_default_only_for_you() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let grace = workshop.person("Grace").await;
    assert_eq!(workshop.read(&ada).await["used"], Value::Null);
    workshop.put(&ada, "server", anthropic(Some(KEY))).await;
    let mine = workshop.local("v1/", None);
    let (status, saved) = workshop.put(&grace, "mine", mine).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["used"], "mine");
    let address = format!("http://{}/v1", workshop.fake);
    assert_eq!(saved["mine"]["address"], address);
    assert_eq!(saved["mine"]["confirmed_host"], workshop.fake);
    assert_eq!(saved["mine"]["has_key"], false);
    assert_eq!(saved["server"]["kind"], "anthropic");

    let for_ada = workshop.read(&ada).await;
    assert_eq!(for_ada["used"], "server");
    assert_eq!(for_ada["mine"], Value::Null);

    let removed = workshop.delete(&grace, "mine").await;
    assert_eq!(removed["used"], "server");
    assert_eq!(removed["mine"], Value::Null);
    let off = workshop.delete(&ada, "server").await;
    assert_eq!(off["used"], Value::Null);
    assert_eq!(off["server"], Value::Null);
}

#[tokio::test]
async fn a_host_on_your_network_is_saved_only_once_confirmed() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let (status, refused) = workshop
        .put(
            &ada,
            "mine",
            compatible("http://studio.local:1234", None, None),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "confirm_host");
    let wrong = compatible("http://studio.local:1234", Some("other.local:1234"), None);
    assert_eq!(
        workshop.put(&ada, "mine", wrong).await.0,
        StatusCode::CONFLICT
    );
    let public = compatible("http://openrouter.ai/api/v1", Some("openrouter.ai"), None);
    let (status, refused) = workshop.put(&ada, "mine", public).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        refused["error"],
        "Plain HTTP is only for a host on your network. Use HTTPS."
    );
    assert!(workshop.read(&ada).await["mine"].is_null());
    let (status, saved) = workshop
        .put(&ada, "mine", workshop.local("v1", Some(KEY)))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["mine"]["has_key"], true);
}

#[tokio::test]
async fn a_key_is_kept_for_the_same_provider_and_dropped_for_another() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    workshop
        .put(&ada, "mine", workshop.local("v1", Some(KEY)))
        .await;
    let (_, same) = workshop.put(&ada, "mine", workshop.local("v1", None)).await;
    assert_eq!(same["mine"]["has_key"], true);
    let moved = workshop.elsewhere("v1");
    let (_, elsewhere) = workshop.put(&ada, "mine", moved).await;
    assert_eq!(elsewhere["mine"]["has_key"], false);
    assert!(workshop.sealed_keys().await.is_empty());

    workshop.put(&ada, "server", anthropic(Some(KEY))).await;
    let (_, kept) = workshop.put(&ada, "server", anthropic(None)).await;
    assert_eq!(kept["server"]["has_key"], true);
    let (status, blank) = workshop.put(&ada, "server", anthropic(Some("  "))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(blank["server"]["has_key"], true);
    let openai = json!({ "kind": "openai", "model": "gpt-5" });
    let (status, refused) = workshop.put(&ada, "server", openai).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused["error"], "Enter the API key.");
}

#[tokio::test]
async fn a_form_the_rules_refuse_saves_nothing() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let blank = json!({ "kind": "anthropic", "model": "  ", "key": KEY });
    let (status, refused) = workshop.put(&ada, "server", blank).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused["error"], "Choose a model.");
    let stray = json!({ "kind": "anthropic", "model": "m", "key": KEY, "extra": 1 });
    assert_eq!(
        workshop.put(&ada, "server", stray).await.0,
        StatusCode::BAD_REQUEST
    );
    let address = json!({ "kind": "gemini", "model": "m", "key": KEY, "address": "https://x.io" });
    assert_eq!(
        workshop.put(&ada, "server", address).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert!(workshop.read(&ada).await["server"].is_null());
}

#[tokio::test]
async fn without_a_settings_key_no_key_is_saved() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, None).await;
    let ada = workshop.person("Ada").await;
    assert_eq!(workshop.read(&ada).await["keeps_keys"], false);
    let (status, refused) = workshop.put(&ada, "server", anthropic(Some(KEY))).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(refused["error"].as_str().unwrap().contains("settings key"));
    let local = workshop.local("v1", None);
    assert_eq!(workshop.put(&ada, "mine", local).await.0, StatusCode::OK);
}

#[tokio::test]
async fn a_settings_key_other_than_the_one_keys_were_sealed_with_seals_nothing() {
    let db = common::database().await;
    let first = settings_key();
    let second = prism3d::SettingsKey::from_hex(&"6b".repeat(32));
    let checked = |key: Option<prism3d::SettingsKey>| prism3d::checked_settings_key(&db.pool, key);
    assert!(checked(None).await.expect("checked").is_none());
    assert!(checked(first.clone()).await.expect("checked").is_some());
    // With no key saved, a new settings key replaces the old one.
    assert!(checked(second.clone()).await.expect("checked").is_some());
    assert!(checked(first.clone()).await.expect("checked").is_some());

    let workshop = Workshop::new(&db.pool, first.clone()).await;
    let ada = workshop.person("Ada").await;
    assert_eq!(
        workshop.put(&ada, "server", anthropic(Some(KEY))).await.0,
        StatusCode::OK
    );
    assert!(checked(second).await.expect("checked").is_none());
    assert!(checked(first).await.expect("checked").is_some());
}
