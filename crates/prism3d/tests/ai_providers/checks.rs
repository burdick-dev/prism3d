//! A provider is saved only once it answers, checked by asking for its list of models under ADR
//! 0027's network rules, and a connected provider lists its models with its saved key.

use reqwest::Method;
use reqwest::StatusCode;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;

use crate::KEY;
use crate::Workshop;
use crate::anthropic;
use crate::common;
use crate::compatible;
use crate::other_settings_key;
use crate::settings_key;

/// A workshop with the fake provider, and Ada signed in to it.
async fn signed_in(pool: &PgPool) -> (Workshop, String) {
    let workshop = Workshop::new(pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    (workshop, ada)
}

fn ids(answer: &Value) -> Vec<&str> {
    answer["models"]
        .as_array()
        .expect("a list of models")
        .iter()
        .map(|model| model["id"].as_str().expect("an id"))
        .collect()
}

/// The models of the provider `form` connects, once it is saved.
async fn connected(workshop: &Workshop, cookie: &str, form: Value) -> Value {
    let (status, added) = workshop.add(cookie, form).await;
    assert_eq!(status, StatusCode::CREATED, "{added}");
    let (status, listed) = workshop.offered(cookie, &added["id"]).await;
    assert_eq!(status, StatusCode::OK);
    listed
}

#[tokio::test]
async fn each_provider_lists_its_models_in_its_own_shape() {
    let db = common::database().await;
    let (workshop, ada) = signed_in(&db.pool).await;
    let listed = connected(&workshop, &ada, anthropic(Some(KEY))).await;
    assert_eq!(
        listed["models"][0],
        json!({ "id": "claude-sonnet-5-5", "name": "Claude Sonnet 5.5" })
    );
    assert_eq!(ids(&listed), ["claude-sonnet-5-5", "claude-text"]);
    let gemini = json!({ "kind": "gemini", "key": KEY });
    assert_eq!(
        ids(&connected(&workshop, &ada, gemini).await),
        ["gemini-3-pro"]
    );
    let openai = json!({ "kind": "openai", "key": KEY });
    let both = ["gpt-5", "qwen3-vl"];
    assert_eq!(ids(&connected(&workshop, &ada, openai).await), both);
    let xai = json!({ "kind": "xai", "key": KEY });
    assert_eq!(ids(&connected(&workshop, &ada, xai).await), both);
    let local = workshop.local("v1", None);
    assert_eq!(ids(&connected(&workshop, &ada, local).await), both);
    let gone = json!(uuid::Uuid::new_v4().to_string());
    assert_eq!(workshop.offered(&ada, &gone).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_provider_that_refuses_the_key_is_not_saved() {
    let db = common::database().await;
    let (workshop, ada) = signed_in(&db.pool).await;
    let (status, refused) = workshop.add(&ada, anthropic(Some("sk-someone-else"))).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused["code"], "key_refused");
    let keyed = workshop.add(&ada, workshop.local("keyed", None)).await;
    assert_eq!(keyed.1["code"], "key_refused");
    assert!(workshop.listed(&ada).await.is_empty());

    let (_, claude) = workshop.add(&ada, anthropic(Some(KEY))).await;
    let kept = workshop.sealed_keys().await;
    let (status, refused) = workshop
        .change(&ada, &claude["id"], anthropic(Some("sk-someone-else")))
        .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused["code"], "key_refused");
    assert_eq!(workshop.sealed_keys().await, kept);
}

#[tokio::test]
async fn an_edit_to_an_address_that_does_not_answer_keeps_the_provider_as_it_was() {
    let db = common::database().await;
    let (workshop, ada) = signed_in(&db.pool).await;
    let (_, local) = workshop.add(&ada, workshop.local("v1", None)).await;
    let closed = compatible("http://127.0.0.1:9/v1", Some("127.0.0.1:9"), None);
    let (status, refused) = workshop.change(&ada, &local["id"], closed).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused["code"], "unreachable");
    assert_eq!(workshop.listed(&ada).await, vec![local]);
}

#[tokio::test]
async fn a_key_this_server_cannot_open_is_neither_checked_nor_listed() {
    let db = common::database().await;
    let (first, ada) = signed_in(&db.pool).await;
    let (_, claude) = first.add(&ada, anthropic(Some(KEY))).await;
    for settings_key in [other_settings_key(), None] {
        let second = Workshop::new(&db.pool, settings_key).await;
        let (status, refused) = second.offered(&ada, &claude["id"]).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(refused["code"], "no_settings_key");
        let kept = second.change(&ada, &claude["id"], anthropic(None)).await;
        assert_eq!(kept.0, StatusCode::CONFLICT);
        assert_eq!(kept.1["code"], "no_settings_key");
    }
}

#[tokio::test]
async fn a_provider_is_reached_only_within_the_network_rules() {
    let db = common::database().await;
    let (workshop, ada) = signed_in(&db.pool).await;
    for (path, code) in [
        ("slow", "timeout"),
        ("big", "answer"),
        ("text", "answer"),
        ("away", "redirect"),
        ("loop", "redirect"),
        ("broken", "provider_error"),
    ] {
        let (status, refused) = workshop.add(&ada, workshop.local(path, None)).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{path}");
        assert_eq!(refused["code"], code, "{path}");
        assert!(
            refused["error"]
                .as_str()
                .is_some_and(|why| why.ends_with('.'))
        );
    }
    let port = workshop.fake.rsplit(':').next().expect("a port");
    for (address, host) in [
        (
            format!("http://[::1]:{port}/v1"),
            Some(format!("[::1]:{port}")),
        ),
        ("https://no-such-host.invalid/v1".to_string(), None),
    ] {
        let form = compatible(&address, host.as_deref(), None);
        assert_eq!(workshop.add(&ada, form).await.1["code"], "unreachable");
    }
    // 0.0.0.0 is not on the network, so it needs no confirming, but connecting to it reaches this
    // machine. It is refused before any connection is made.
    let nowhere = compatible(&format!("https://0.0.0.0:{port}/v1"), None, None);
    let (status, refused) = workshop.add(&ada, nowhere).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused["code"], "private_address");
    assert!(workshop.listed(&ada).await.is_empty());
    let same = workshop.local("same", None);
    assert_eq!(
        ids(&connected(&workshop, &ada, same).await),
        ["gpt-5", "qwen3-vl"]
    );
}

#[tokio::test]
async fn listing_models_needs_a_signed_in_profile() {
    let db = common::database().await;
    let (workshop, ada) = signed_in(&db.pool).await;
    let (_, claude) = workshop.add(&ada, anthropic(Some(KEY))).await;
    let path = format!("/{}/models", claude["id"].as_str().expect("an id"));
    let (status, _) = workshop.send("", Method::GET, &path, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
