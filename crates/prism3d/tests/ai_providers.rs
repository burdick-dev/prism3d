//! Settings → AI providers (ADR 0027): the server's connected providers, which every profile uses,
//! and keys that are sealed and never sent back.

#[path = "ai_providers/checks.rs"]
mod checks;
#[path = "ai_providers/choices.rs"]
mod choices;
mod common;
#[path = "ai_providers/fake.rs"]
mod fake;
#[path = "ai_providers/fake_reading.rs"]
mod fake_reading;
#[path = "ai_providers/newer_kinds.rs"]
mod newer_kinds;
#[path = "ai_providers/reading.rs"]
mod reading;
#[path = "ai_providers/revisions.rs"]
mod revisions;

use std::time::Duration;

use reqwest::Method;
use reqwest::StatusCode;
use reqwest::header;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

const KEY: &str = "sk-test-0123456789";

struct Workshop {
    url: String,
    host_pool: PgPool,
    provider: Uuid,
    /// The fake provider's `host:port`.
    fake: String,
}

impl Workshop {
    async fn new(db: &common::Database, settings_key: Option<prism3d::SettingsKey>) -> Self {
        let provider = common::test_provider();
        let id = provider.id;
        let fake = fake::provider().await;
        let ai_reach = prism3d::AiReach {
            endpoints: prism3d::AiEndpoints {
                anthropic: format!("http://{fake}/v1"),
                openai: format!("http://{fake}/v1"),
                gemini: format!("http://{fake}/v1beta"),
                xai: format!("http://{fake}/xai/v1"),
                chatgpt_auth: format!("http://{fake}"),
            },
            timeout: Duration::from_secs(1),
            most_bytes: 64 * 1024,
        };
        let app = common::serve_with(
            db,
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
            host_pool: db.host_pool.clone(),
            provider: id,
            fake,
        }
    }

    async fn person(&self, name: &str) -> String {
        let profile = Uuid::new_v4();
        sqlx::query("insert into profiles (id, name, workshop_role) values ($1, $2, 'admin')")
            .bind(profile)
            .bind(name)
            .execute(&self.host_pool)
            .await
            .expect("insert test profile");
        common::profile_cookie(&self.host_pool, self.provider, profile).await
    }

    /// The providers `cookie`'s profile sees.
    async fn listed(&self, cookie: &str) -> Vec<Value> {
        let (status, read) = self.send(cookie, Method::GET, "", None).await;
        assert_eq!(status, StatusCode::OK);
        read["providers"].as_array().expect("a list").clone()
    }

    async fn add(&self, cookie: &str, form: Value) -> (StatusCode, Value) {
        self.send(cookie, Method::POST, "", Some(form)).await
    }

    /// Edits a provider with `form`, less its kind, which an edit does not send.
    async fn change(&self, cookie: &str, id: &Value, mut form: Value) -> (StatusCode, Value) {
        form.as_object_mut().expect("a form").remove("kind");
        self.edit(cookie, id, form).await
    }

    /// Sends `form` as an edit, with the provider's current revision unless `form` names one.
    async fn edit(&self, cookie: &str, id: &Value, mut form: Value) -> (StatusCode, Value) {
        let fields = form.as_object_mut().expect("a form");
        if !fields.contains_key("revision") {
            fields.insert("revision".into(), self.revision(id).await);
        }
        let path = format!("/{}", id.as_str().expect("an id"));
        self.send(cookie, Method::PUT, &path, Some(form)).await
    }

    /// The provider's `updated_at`, read from the table, or a time no provider has.
    async fn revision(&self, id: &Value) -> Value {
        let id: Option<Uuid> = id.as_str().and_then(|id| id.parse().ok());
        let at: Option<DateTime<Utc>> =
            sqlx::query_scalar("select updated_at from ai_providers where id = $1")
                .bind(id)
                .fetch_optional(&self.host_pool)
                .await
                .expect("read a revision");
        json!(at.unwrap_or_default())
    }

    /// The models the connected provider `id` offers.
    async fn offered(&self, cookie: &str, id: &Value) -> (StatusCode, Value) {
        let path = format!("/{}/models", id.as_str().expect("an id"));
        self.send(cookie, Method::GET, &path, None).await
    }

    /// The fake provider at `path`, confirmed on the network, with no key or `key`.
    fn local(&self, path: &str, key: Option<&str>) -> Value {
        let address = format!("http://{}/{path}", self.fake);
        compatible(&address, Some(&self.fake), key)
    }

    async fn remove(&self, cookie: &str, id: &Value) -> StatusCode {
        let path = format!("/{}", id.as_str().expect("an id"));
        self.send(cookie, Method::DELETE, &path, None).await.0
    }

    /// Sends a request and reads its reply, which never carries the key and is never cached.
    async fn send(
        &self,
        cookie: &str,
        method: Method,
        path: &str,
        form: Option<Value>,
    ) -> (StatusCode, Value) {
        let url = format!("{}{path}", self.url);
        self.send_to(cookie, method, &url, form).await
    }

    /// The invoice models `cookie`'s profile chose, after choosing `picks` if there are any.
    async fn invoice_models(&self, cookie: &str, picks: Option<Value>) -> (StatusCode, Value) {
        let url = self.url.replace("/providers", "/models/invoice");
        let method = picks.as_ref().map_or(Method::GET, |_| Method::PUT);
        self.send_to(cookie, method, &url, picks).await
    }

    async fn send_to(
        &self,
        cookie: &str,
        method: Method,
        url: &str,
        form: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut request = common::client()
            .request(method, url)
            .header(header::COOKIE, cookie);
        if let Some(form) = form {
            request = request.json(&form);
        }
        let response = request.send().await.expect("reach the AI provider routes");
        let status = response.status();
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let text = response.text().await.expect("a reply");
        assert!(!text.contains(KEY), "a reply carried the key: {text}");
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    /// Changes `provider` with `form` while another transaction holds its row, runs `meanwhile`
    /// on it once the change waits, and commits.
    async fn change_while(
        &self,
        cookie: &str,
        provider: &Value,
        form: Value,
        meanwhile: &'static str,
    ) -> (StatusCode, Value) {
        let id: Uuid = provider["id"]
            .as_str()
            .and_then(|id| id.parse().ok())
            .expect("an id");
        let mut other = self.host_pool.begin().await.expect("begin");
        sqlx::query("select 1 from ai_providers where id = $1 for update")
            .bind(id)
            .execute(&mut *other)
            .await
            .expect("hold the provider's row");
        let waiting = self.change(cookie, &provider["id"], form);
        let held = async {
            waits_for_a_lock(&self.host_pool).await;
            sqlx::query(meanwhile)
                .bind(id)
                .execute(&mut *other)
                .await
                .expect("change the provider meanwhile");
            other.commit().await.expect("commit");
        };
        tokio::join!(waiting, held).0
    }

    async fn sealed_keys(&self) -> Vec<Vec<u8>> {
        sqlx::query_scalar("select sealed_key from ai_providers where sealed_key is not null")
            .fetch_all(&self.host_pool)
            .await
            .expect("read sealed keys")
    }
}

fn anthropic(key: Option<&str>) -> Value {
    json!({ "kind": "anthropic", "key": key })
}

fn compatible(address: &str, confirmed: Option<&str>, key: Option<&str>) -> Value {
    json!({
        "kind": "openai_compatible",
        "address": address,
        "confirmed_host": confirmed,
        "key": key,
    })
}

fn settings_key() -> Option<prism3d::SettingsKey> {
    prism3d::SettingsKey::from_hex(&"5a".repeat(32))
}

fn other_settings_key() -> Option<prism3d::SettingsKey> {
    prism3d::SettingsKey::from_hex(&"6b".repeat(32))
}

#[tokio::test]
async fn only_a_signed_in_profile_reads_or_changes_a_provider() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, settings_key()).await;
    let some = format!("/{}", Uuid::new_v4());
    for (method, path) in [
        (Method::GET, ""),
        (Method::POST, ""),
        (Method::PUT, some.as_str()),
        (Method::DELETE, some.as_str()),
    ] {
        let form = Some(anthropic(Some(KEY)));
        let (status, _) = workshop.send("", method, path, form).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
    }
}

#[tokio::test]
async fn a_saved_key_is_sealed_and_never_sent_back() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let (_, before) = workshop.send(&ada, Method::GET, "", None).await;
    assert_eq!(before["keeps_keys"], true);
    let (status, added) = workshop.add(&ada, anthropic(Some(KEY))).await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(added["id"].is_string());
    assert_eq!(added["kind"], "anthropic");
    assert_eq!(added["has_key"], true);
    assert_eq!(added["address"], Value::Null);
    assert!(added.get("model").is_none());
    let sealed = workshop.sealed_keys().await;
    assert_eq!(sealed.len(), 1);
    assert!(
        !sealed[0]
            .windows(KEY.len())
            .any(|part| part == KEY.as_bytes())
    );
    let (_, read) = workshop.send(&ada, Method::GET, "", None).await;
    assert_eq!(read["keeps_keys"], true);
    assert_eq!(read["providers"][0], added);
}

#[tokio::test]
async fn members_use_shared_models_but_cannot_manage_shared_connections() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, settings_key()).await;
    let admin = workshop.person("Ada").await;
    let member = common::session_cookie(&db.host_pool, workshop.provider).await;
    let local = workshop.local("v1", None);
    assert_eq!(
        workshop.add(&member, local.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    let (_, shared) = workshop.add(&admin, local).await;
    assert_eq!(
        workshop.offered(&member, &shared["id"]).await.0,
        StatusCode::OK
    );
    assert_eq!(
        workshop
            .change(&member, &shared["id"], workshop.local("other", None))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        workshop.remove(&member, &shared["id"]).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(workshop.listed(&member).await, vec![shared]);
    assert_eq!(
        workshop.add(&member, anthropic(Some(KEY))).await.0,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn a_hosted_provider_is_its_owners_and_a_local_service_is_the_workshops() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let grace = workshop.person("Grace").await;
    assert!(workshop.listed(&ada).await.is_empty());
    let (_, hosted) = workshop.add(&ada, anthropic(Some(KEY))).await;
    assert_eq!(hosted["shared"], false);
    let (_, ollama) = workshop.add(&grace, workshop.local("v1/", None)).await;
    assert_eq!(ollama["address"], format!("http://{}/v1", workshop.fake));
    assert_eq!(ollama["confirmed_host"], workshop.fake);
    assert_eq!(ollama["shared"], true);
    assert_eq!(
        workshop.listed(&ada).await,
        vec![hosted.clone(), ollama.clone()]
    );
    assert_eq!(workshop.listed(&grace).await, vec![ollama.clone()]);

    assert_eq!(
        workshop.offered(&grace, &hosted["id"]).await.0,
        StatusCode::NOT_FOUND
    );
    let (status, _) = workshop
        .change(&grace, &hosted["id"], anthropic(None))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        workshop.remove(&grace, &hosted["id"]).await,
        StatusCode::NOT_FOUND
    );
    let (status, own) = workshop.add(&grace, anthropic(Some(KEY))).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(workshop.listed(&grace).await, vec![ollama.clone(), own]);

    assert_eq!(
        workshop.remove(&ada, &ollama["id"]).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(workshop.listed(&ada).await, vec![hosted]);
}

#[tokio::test]
async fn who_can_use_a_connection_is_fixed_when_it_is_connected() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let grace = workshop.person("Grace").await;
    let scope = "This would change who can use the connection. Connect a new one instead: a local \
                 service with no key is shared with the workshop, and any other connection is yours \
                 alone.";
    let (_, shared) = workshop.add(&ada, workshop.local("v1", None)).await;
    let (status, refused) = workshop
        .change(&grace, &shared["id"], workshop.local("v1", Some(KEY)))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused["error"], scope);
    let (status, moved) = workshop
        .change(&grace, &shared["id"], workshop.local("moved/v1", None))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(moved["shared"], true);

    let (_, keyed) = workshop.add(&ada, workshop.local("v1", Some(KEY))).await;
    assert_eq!(keyed["shared"], false);
    let (status, refused) = workshop
        .change(&ada, &keyed["id"], workshop.local("other/v1", None))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused["error"], scope);
    assert_eq!(workshop.listed(&grace).await, vec![moved]);
}

#[tokio::test]
async fn a_provider_is_connected_once_at_each_address() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, settings_key()).await;
    let ada = workshop.person("Ada").await;
    workshop.add(&ada, anthropic(Some(KEY))).await;
    let (status, refused) = workshop.add(&ada, anthropic(Some(KEY))).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        refused["error"],
        "This provider is already connected at this address."
    );
    let first = workshop.local("one/v1", None);
    workshop.add(&ada, first.clone()).await;
    let second = workshop.local("two/v1", None);
    let (status, second) = workshop.add(&ada, second).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        workshop.change(&ada, &second["id"], first).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(workshop.listed(&ada).await.len(), 3);
}

#[tokio::test]
async fn a_host_on_your_network_is_saved_only_once_confirmed() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let unconfirmed = compatible("http://studio.local:1234", None, None);
    let (status, refused) = workshop.add(&ada, unconfirmed).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "confirm_host");
    let wrong = compatible("http://studio.local:1234", Some("other.local:1234"), None);
    assert_eq!(workshop.add(&ada, wrong).await.0, StatusCode::CONFLICT);
    let public = compatible("http://openrouter.ai/api/v1", Some("openrouter.ai"), None);
    let (status, refused) = workshop.add(&ada, public).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        refused["error"],
        "Plain HTTP is only for a host on your network. Use HTTPS."
    );
    assert!(workshop.listed(&ada).await.is_empty());
    let (status, saved) = workshop.add(&ada, workshop.local("v1", Some(KEY))).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(saved["has_key"], true);
}

#[tokio::test]
async fn a_key_is_kept_while_the_address_stays() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let (_, router) = workshop.add(&ada, workshop.local("keyed", Some(KEY))).await;
    let id = &router["id"];
    let (status, same) = workshop
        .change(&ada, id, workshop.local("keyed", None))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(same["has_key"], true);
    let moved = workshop.local("moved/v1", Some(KEY));
    let (_, elsewhere) = workshop.change(&ada, id, moved).await;
    assert_eq!(elsewhere["has_key"], true);

    let (_, hosted) = workshop.add(&ada, anthropic(Some(KEY))).await;
    let id = &hosted["id"];
    let (_, kept) = workshop.change(&ada, id, anthropic(None)).await;
    assert_eq!(kept["has_key"], true);
    let (status, blank) = workshop.change(&ada, id, anthropic(Some("  "))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(blank["has_key"], true);
    // The kind is fixed when a provider is connected, so an edit does not send it.
    let kind = json!({ "kind": "anthropic", "key": KEY });
    assert_eq!(
        workshop.edit(&ada, id, kind).await.0,
        StatusCode::BAD_REQUEST
    );
    let address = compatible("https://x.io/v1", None, None);
    assert_eq!(
        workshop.change(&ada, id, address).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (status, refused) = workshop.add(&ada, json!({ "kind": "openai" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused["error"], "Enter the API key.");
}

#[tokio::test]
async fn a_form_the_rules_refuse_saves_nothing() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let stray = json!({ "kind": "anthropic", "key": KEY, "extra": 1 });
    assert_eq!(workshop.add(&ada, stray).await.0, StatusCode::BAD_REQUEST);
    let address = json!({ "kind": "gemini", "key": KEY, "address": "https://x.io" });
    assert_eq!(
        workshop.add(&ada, address).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert!(workshop.listed(&ada).await.is_empty());
    let some = json!(Uuid::new_v4().to_string());
    let (status, _) = workshop.change(&ada, &some, anthropic(Some(KEY))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn without_a_settings_key_no_key_is_saved() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, None).await;
    let ada = workshop.person("Ada").await;
    let (_, read) = workshop.send(&ada, Method::GET, "", None).await;
    assert_eq!(read["keeps_keys"], false);
    let (status, refused) = workshop.add(&ada, anthropic(Some(KEY))).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "no_settings_key");
    let local = workshop.local("v1", None);
    assert_eq!(workshop.add(&ada, local).await.0, StatusCode::CREATED);
}

#[tokio::test]
async fn a_settings_key_other_than_the_one_keys_were_sealed_with_seals_nothing() {
    let db = common::database().await;
    let first = settings_key();
    let host = db.host_store();
    let checked =
        |key: Option<prism3d::SettingsKey>| prism3d_host::checked_settings_key(&host, key, false);
    assert!(checked(None).await.expect("checked").is_none());
    assert!(checked(first.clone()).await.expect("checked").is_some());
    // With no key saved, a new settings key replaces the old one.
    assert!(
        checked(other_settings_key())
            .await
            .expect("checked")
            .is_some()
    );
    assert!(checked(first.clone()).await.expect("checked").is_some());

    let workshop = Workshop::new(&db, first.clone()).await;
    let ada = workshop.person("Ada").await;
    assert_eq!(
        workshop.add(&ada, anthropic(Some(KEY))).await.0,
        StatusCode::CREATED
    );
    assert!(
        checked(other_settings_key())
            .await
            .expect("checked")
            .is_none()
    );
    assert!(checked(first).await.expect("checked").is_some());
}

#[tokio::test]
async fn a_second_server_with_another_settings_key_seals_nothing() {
    let db = common::database().await;
    let first = Workshop::new(&db, settings_key()).await;
    let second = Workshop::new(&db, other_settings_key()).await;
    let ada = first.person("Ada").await;
    let (_, shared) = first.add(&ada, anthropic(Some(KEY))).await;
    let kept = first.sealed_keys().await;
    let (_, read) = second.send(&ada, Method::GET, "", None).await;
    assert_eq!(read["keeps_keys"], false);
    let (status, refused) = second.add(&ada, anthropic(Some(KEY))).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "no_settings_key");
    let (status, refused) = second
        .change(&ada, &shared["id"], anthropic(Some(KEY)))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "no_settings_key");
    assert_eq!(first.sealed_keys().await, kept);
    // A save that seals nothing needs no settings key.
    let local = second.local("v1", None);
    assert_eq!(second.add(&ada, local).await.0, StatusCode::CREATED);
}

#[tokio::test]
async fn replacing_a_lost_settings_key_forgets_the_keys_it_sealed() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, settings_key()).await;
    let ada = workshop.person("Ada").await;
    workshop.add(&ada, anthropic(Some(KEY))).await;
    workshop.add(&ada, workshop.local("keyed", Some(KEY))).await;
    let (_, keyless) = workshop.add(&ada, workshop.local("v1", None)).await;

    let host = db.host_store();
    let checked =
        |replace| prism3d_host::checked_settings_key(&host, other_settings_key(), replace);
    assert!(checked(false).await.expect("checked").is_none());
    assert_eq!(workshop.sealed_keys().await.len(), 2);
    assert!(checked(true).await.expect("checked").is_some());
    assert!(workshop.sealed_keys().await.is_empty());
    // A provider whose key is lost is removed; one that never had a key stays.
    assert_eq!(workshop.listed(&ada).await, vec![keyless]);

    let replaced = Workshop::new(&db, other_settings_key()).await;
    assert_eq!(
        replaced.add(&ada, anthropic(Some(KEY))).await.0,
        StatusCode::CREATED
    );
    assert!(checked(false).await.expect("checked").is_some());
}

#[tokio::test]
async fn a_change_without_a_key_keeps_one_another_change_puts_in_meanwhile() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let (_, hosted) = workshop.add(&ada, anthropic(Some(KEY))).await;
    let meanwhile = "update ai_providers set sealed_key = '\\x01' where id = $1";
    let (status, _) = workshop
        .change_while(&ada, &hosted, anthropic(None), meanwhile)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(workshop.sealed_keys().await, vec![vec![1]]);
}

#[tokio::test]
async fn a_change_checked_with_the_saved_key_is_refused_once_another_moves_the_provider() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let (_, keyed) = workshop.add(&ada, workshop.local("keyed", Some(KEY))).await;
    let meanwhile = "update ai_providers set address = 'http://elsewhere:1234' where id = $1";
    let (status, refused) = workshop
        .change_while(&ada, &keyed, workshop.local("keyed", None), meanwhile)
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        refused["error"],
        "This provider was changed while you were editing it. Check it and save again."
    );
    assert_eq!(
        workshop.listed(&ada).await[0]["address"],
        "http://elsewhere:1234"
    );
}

#[tokio::test]
async fn a_server_starting_with_another_settings_key_waits_for_a_save_and_keeps_it() {
    let db = common::database().await;
    let host = db.host_store();
    let checked = |key| prism3d_host::checked_settings_key(&host, key, false);
    assert!(checked(settings_key()).await.expect("checked").is_some());
    // A save sealing a key with the current settings key, still under way, as `still_current`
    // leaves it: holding the check value's row with a share lock.
    let mut saving = db.host_pool.begin().await.expect("begin");
    sqlx::query("select sealed from ai_settings_key_check for share")
        .execute(&mut *saving)
        .await
        .expect("hold the check value");
    let owner = common::add_profile(&db.host_pool, "Ada").await;
    let starting = checked(other_settings_key());
    let saved = async {
        waits_for_a_lock(&db.host_pool).await;
        sqlx::query(
            "insert into ai_providers (id, kind, sealed_key, owner_id) \
             values ($1, 'anthropic', '\\x01', $2)",
        )
        .bind(Uuid::new_v4())
        .bind(owner)
        .execute(&mut *saving)
        .await
        .expect("save a key meanwhile");
        saving.commit().await.expect("commit");
    };
    let (started, ()) = tokio::join!(starting, saved);
    assert!(started.expect("checked").is_none());
    let kept: i64 = sqlx::query_scalar("select count(*) from ai_providers")
        .fetch_one(&db.host_pool)
        .await
        .expect("count providers");
    assert_eq!(kept, 1);
    assert!(checked(settings_key()).await.expect("checked").is_some());
}

#[tokio::test]
async fn an_edit_with_a_key_waits_for_the_settings_key_before_holding_its_provider() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let (_, hosted) = workshop.add(&ada, anthropic(Some(KEY))).await;
    // The start-up check holds the check value's row before any provider's, as `checked` does.
    let mut starting = db.host_pool.begin().await.expect("begin");
    sqlx::query("select sealed from ai_settings_key_check for update")
        .execute(&mut *starting)
        .await
        .expect("hold the check value");
    let editing = workshop.change(&ada, &hosted["id"], anthropic(Some(KEY)));
    let checking = async {
        waits_for_a_lock(&db.host_pool).await;
        let mut other = db.host_pool.begin().await.expect("begin");
        let free = sqlx::query("select 1 from ai_providers for update nowait")
            .execute(&mut *other)
            .await
            .is_ok();
        other.rollback().await.expect("rollback");
        starting.commit().await.expect("commit");
        free
    };
    let ((status, _), free) = tokio::join!(editing, checking);
    assert!(free, "the edit held its provider before the settings key");
    assert_eq!(status, StatusCode::OK);
}

/// Returns once a session on this test's database waits on a lock; fails if none does within five
/// seconds.
async fn waits_for_a_lock(pool: &PgPool) {
    for _ in 0..500 {
        let waiting: bool = sqlx::query_scalar(
            "select exists (select 1 from pg_stat_activity \
             where datname = current_database() and wait_event_type = 'Lock')",
        )
        .fetch_one(pool)
        .await
        .expect("read waiting sessions");
        if waiting {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("no change waited for the provider's row");
}
