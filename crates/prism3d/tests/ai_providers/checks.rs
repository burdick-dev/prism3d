//! A provider is checked before it is saved, by listing its models, under ADR 0027's network rules.
//! A failure saves nothing.

use reqwest::StatusCode;
use serde_json::Value;
use serde_json::json;

use crate::KEY;
use crate::Workshop;
use crate::anthropic;
use crate::common;
use crate::compatible;
use crate::settings_key;

fn ids(answer: &Value) -> Vec<&str> {
    answer["models"]
        .as_array()
        .expect("a list of models")
        .iter()
        .map(|model| model["id"].as_str().expect("an id"))
        .collect()
}

#[tokio::test]
async fn each_provider_lists_its_models_in_its_own_shape() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let probe = json!({ "kind": "anthropic", "key": KEY });
    let (status, listed) = workshop.models(&ada, "server", probe).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        listed["models"][0],
        json!({ "id": "claude-sonnet-5-5", "name": "Claude Sonnet 5.5", "reads_images": true })
    );
    assert_eq!(listed["models"][1]["reads_images"], false);
    let gemini = json!({ "kind": "gemini", "key": KEY });
    let (_, listed) = workshop.models(&ada, "mine", gemini).await;
    assert_eq!(ids(&listed), ["gemini-3-pro"]);
    assert_eq!(listed["models"][0]["reads_images"], Value::Null);
    let (_, listed) = workshop
        .models(&ada, "mine", workshop.local("v1", None))
        .await;
    assert_eq!(ids(&listed), ["gpt-5", "qwen3-vl"]);
    let openai = json!({ "kind": "openai", "key": KEY });
    let (_, listed) = workshop.models(&ada, "mine", openai).await;
    assert_eq!(ids(&listed), ["gpt-5", "qwen3-vl"]);
}

#[tokio::test]
async fn a_saved_key_lists_models_for_its_owner_only() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let grace = workshop.person("Grace").await;
    assert_eq!(
        workshop.put(&ada, "mine", anthropic(Some(KEY))).await.0,
        StatusCode::OK
    );
    let keyless = json!({ "kind": "anthropic" });
    let (status, listed) = workshop.models(&ada, "mine", keyless.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&listed), ["claude-sonnet-5-5", "claude-text"]);
    let blank = json!({ "kind": "anthropic", "key": " " });
    assert_eq!(workshop.models(&ada, "mine", blank).await.0, StatusCode::OK);

    let (status, refused) = workshop.models(&grace, "mine", keyless.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused["error"], "Enter the API key.");
    let (status, _) = workshop.models(&grace, "server", keyless).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let other_kind = json!({ "kind": "openai" });
    assert_eq!(
        workshop.models(&ada, "mine", other_kind).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn a_provider_that_fails_its_check_saves_nothing() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    workshop.put(&ada, "server", anthropic(Some(KEY))).await;
    let (status, refused) = workshop
        .put(&ada, "server", anthropic(Some("sk-someone-else")))
        .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused["code"], "key_refused");
    let unknown = json!({ "kind": "anthropic", "model": "claude-gone" });
    let (status, refused) = workshop.put(&ada, "server", unknown).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        refused["error"],
        "The provider does not offer this model. Choose another."
    );
    let server = &workshop.read(&ada).await["server"];
    assert_eq!(server["model"], "claude-sonnet-5-5");
    let (_, listed) = workshop
        .models(&ada, "server", json!({ "kind": "anthropic" }))
        .await;
    assert_eq!(listed["models"].as_array().map(Vec::len), Some(2));
}

async fn failure(workshop: &Workshop, cookie: &str, path: &str) -> (StatusCode, Value) {
    workshop
        .models(cookie, "mine", workshop.local(path, None))
        .await
}

#[tokio::test]
async fn a_provider_is_reached_only_within_the_network_rules() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    for (path, code) in [
        ("slow", "timeout"),
        ("big", "answer"),
        ("text", "answer"),
        ("away", "redirect"),
        ("loop", "redirect"),
        ("broken", "provider_error"),
    ] {
        let (status, refused) = failure(&workshop, &ada, path).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{path}");
        assert_eq!(refused["code"], code, "{path}");
        assert!(
            refused["error"]
                .as_str()
                .is_some_and(|why| why.ends_with('.'))
        );
    }
    let (status, listed) = failure(&workshop, &ada, "same").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&listed), ["gpt-5", "qwen3-vl"]);
    let closed = json!({
        "kind": "openai_compatible",
        "address": "http://127.0.0.1:9/v1",
        "confirmed_host": "127.0.0.1:9",
    });
    let (status, refused) = workshop.models(&ada, "mine", closed).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused["code"], "unreachable");
    let port = workshop.fake.rsplit(':').next().expect("a port");
    for (address, host) in [
        (format!("http://[::1]:{port}/v1"), format!("[::1]:{port}")),
        ("https://no-such-host.invalid/v1".to_string(), String::new()),
    ] {
        let host = (!host.is_empty()).then_some(host);
        let probe = compatible(&address, host.as_deref(), None);
        let (status, refused) = workshop.models(&ada, "mine", probe).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{address}");
        assert_eq!(refused["code"], "unreachable", "{address}");
    }
    let unconfirmed = json!({ "kind": "openai_compatible", "address": "http://ollama:11434" });
    let (status, refused) = workshop.models(&ada, "mine", unconfirmed).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "confirm_host");
}

#[tokio::test]
async fn listing_models_needs_a_signed_in_profile() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let response = common::client()
        .post(format!("{}/server/models", workshop.url))
        .json(&json!({ "kind": "anthropic", "key": KEY }))
        .send()
        .await
        .expect("list models");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_saved_key_is_sent_only_to_the_address_it_was_saved_for() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let saved = workshop
        .put(&ada, "mine", workshop.local("keyed", Some(KEY)))
        .await;
    assert_eq!(saved.0, StatusCode::OK);
    let (status, _) = workshop
        .models(&ada, "mine", workshop.local("keyed", None))
        .await;
    assert_eq!(status, StatusCode::OK);
    let elsewhere = workshop.elsewhere("keyed");
    let (status, refused) = workshop.models(&ada, "mine", elsewhere).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused["code"], "key_refused");
}

#[tokio::test]
async fn an_address_off_the_network_may_not_lead_to_a_private_one() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    // 0.0.0.0 is not on the network, so it needs no confirming, but connecting to it reaches this
    // machine. It is refused before any connection is made.
    let port = workshop.fake.rsplit(':').next().expect("a port");
    let nowhere = compatible(&format!("https://0.0.0.0:{port}/v1"), None, None);
    let (status, refused) = workshop.models(&ada, "mine", nowhere).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused["code"], "private_address");
}

#[tokio::test]
async fn a_key_changed_while_the_provider_is_checked_is_not_saved_over() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let first = workshop
        .put(&ada, "mine", workshop.local("pause", Some(KEY)))
        .await;
    assert_eq!(first.0, StatusCode::OK);
    let replaced = async {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        sqlx::query("update ai_providers set sealed_key = $1")
            .bind(b"another save's key".as_slice())
            .execute(&db.pool)
            .await
            .expect("replace the key");
    };
    let save = workshop.put(&ada, "mine", workshop.local("pause", None));
    let ((status, refused), ()) = tokio::join!(save, replaced);
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        refused["error"],
        "This provider was changed while it was being checked. Check it again."
    );
    let kept: Vec<u8> = sqlx::query_scalar("select sealed_key from ai_providers")
        .fetch_one(&db.pool)
        .await
        .expect("the key");
    assert_eq!(kept, b"another save's key");
}
