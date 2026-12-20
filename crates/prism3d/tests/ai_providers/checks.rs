//! A provider is checked by listing its models, under ADR 0027's network rules: before it is
//! connected, with the key the form sent, and once connected, with its saved key. Nothing is saved.

use reqwest::Method;
use reqwest::StatusCode;
use serde_json::Value;
use serde_json::json;

use crate::KEY;
use crate::Workshop;
use crate::anthropic;
use crate::common;
use crate::compatible;
use crate::other_settings_key;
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
    let (status, listed) = workshop.models(&ada, anthropic(Some(KEY))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        listed["models"][0],
        json!({ "id": "claude-sonnet-5-5", "name": "Claude Sonnet 5.5" })
    );
    assert_eq!(ids(&listed), ["claude-sonnet-5-5", "claude-text"]);
    let gemini = json!({ "kind": "gemini", "key": KEY });
    assert_eq!(
        ids(&workshop.models(&ada, gemini).await.1),
        ["gemini-3-pro"]
    );
    let openai = json!({ "kind": "openai", "key": KEY });
    assert_eq!(
        ids(&workshop.models(&ada, openai).await.1),
        ["gpt-5", "qwen3-vl"]
    );
    let local = workshop.local("v1", None);
    assert_eq!(
        ids(&workshop.models(&ada, local).await.1),
        ["gpt-5", "qwen3-vl"]
    );
    assert!(workshop.listed(&ada).await.is_empty());
}

#[tokio::test]
async fn a_form_lists_nothing_without_the_key_its_provider_needs() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    for form in [anthropic(None), anthropic(Some(" "))] {
        let (status, refused) = workshop.models(&ada, form).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(refused["error"], "Enter the API key.");
    }
    let (status, refused) = workshop
        .models(&ada, anthropic(Some("sk-someone-else")))
        .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused["code"], "key_refused");
    let keyed = workshop.local("keyed", None);
    assert_eq!(workshop.models(&ada, keyed).await.1["code"], "key_refused");
    let spaced = workshop.models(&ada, anthropic(Some("sk-a b"))).await;
    assert_eq!(spaced.0, StatusCode::UNPROCESSABLE_ENTITY);
    let unread = workshop
        .models(&ada, json!({ "kind": "anthropic", "model": "m" }))
        .await;
    assert_eq!(unread.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_connected_provider_lists_its_models_with_its_saved_key() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let grace = workshop.person("Grace").await;
    let (_, claude) = workshop.add(&ada, anthropic(Some(KEY))).await;
    let (status, listed) = workshop.offered(&grace, &claude["id"]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&listed), ["claude-sonnet-5-5", "claude-text"]);
    let (_, keyed) = workshop.add(&ada, workshop.local("keyed", Some(KEY))).await;
    assert_eq!(workshop.offered(&ada, &keyed["id"]).await.0, StatusCode::OK);
    let (_, open) = workshop.add(&ada, workshop.local("v1", None)).await;
    assert_eq!(
        ids(&workshop.offered(&ada, &open["id"]).await.1),
        ["gpt-5", "qwen3-vl"]
    );
    let gone = json!(uuid::Uuid::new_v4().to_string());
    assert_eq!(workshop.offered(&ada, &gone).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_key_this_server_cannot_open_lists_nothing() {
    let db = common::database().await;
    let first = Workshop::new(&db.pool, settings_key()).await;
    let ada = first.person("Ada").await;
    let (_, claude) = first.add(&ada, anthropic(Some(KEY))).await;
    for settings_key in [other_settings_key(), None] {
        let second = Workshop::new(&db.pool, settings_key).await;
        let (status, refused) = second.offered(&ada, &claude["id"]).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(refused["error"].as_str().unwrap().contains("settings key"));
    }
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
        let (status, refused) = workshop.models(&ada, workshop.local(path, None)).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{path}");
        assert_eq!(refused["code"], code, "{path}");
        assert!(
            refused["error"]
                .as_str()
                .is_some_and(|why| why.ends_with('.'))
        );
    }
    let (status, listed) = workshop.models(&ada, workshop.local("same", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&listed), ["gpt-5", "qwen3-vl"]);
    let port = workshop.fake.rsplit(':').next().expect("a port");
    for (address, host) in [
        (
            "http://127.0.0.1:9/v1".to_string(),
            Some("127.0.0.1:9".to_string()),
        ),
        (
            format!("http://[::1]:{port}/v1"),
            Some(format!("[::1]:{port}")),
        ),
        ("https://no-such-host.invalid/v1".to_string(), None),
    ] {
        let form = compatible(&address, host.as_deref(), None);
        let (status, refused) = workshop.models(&ada, form).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{address}");
        assert_eq!(refused["code"], "unreachable", "{address}");
    }
    let unconfirmed = json!({ "kind": "openai_compatible", "address": "http://ollama:11434" });
    let (status, refused) = workshop.models(&ada, unconfirmed).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "confirm_host");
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
    let (status, refused) = workshop.models(&ada, nowhere).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused["code"], "private_address");
}

#[tokio::test]
async fn listing_models_needs_a_signed_in_profile() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let (_, claude) = workshop.add(&ada, anthropic(Some(KEY))).await;
    let path = format!("/{}/models", claude["id"].as_str().expect("an id"));
    let form = Some(anthropic(Some(KEY)));
    for (method, path, form) in [(Method::POST, "/models", form), (Method::GET, &path, None)] {
        let (status, _) = workshop.send("", method, path, form).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}
