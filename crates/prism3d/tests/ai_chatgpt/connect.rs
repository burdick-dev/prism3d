//! Signing in with ChatGPT connects it once for the workshop, and only a sign-in that finishes
//! with a plan that lists its models is saved.

use reqwest::Method;
use reqwest::StatusCode;
use serde_json::json;

use crate::CLIENT_ID;
use crate::Workshop;
use crate::common;
use crate::settings_key;

fn pair(address: &url::Url, name: &str) -> Option<String> {
    address
        .query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

#[tokio::test]
async fn a_finished_sign_in_connects_chatgpt_for_that_profile_alone() {
    let (_db, workshop, ada) = crate::signed_in().await;
    let first = workshop.start(&ada).await;
    assert_eq!(first.path(), "/api/accounts/authorize");
    assert_eq!(
        pair(&first, "client_id").as_deref(),
        Some("dynamic_agent_client")
    );
    assert_eq!(pair(&first, "agent_name_hint").as_deref(), Some("Prism3D"));

    let connected = workshop.connected(&ada, "first").await;
    assert_eq!(connected["kind"], "chatgpt");
    assert_eq!(connected["address"], json!(null));
    assert_eq!(connected["has_key"], true);
    assert_eq!(connected["shared"], false);
    assert_eq!(workshop.listed(&ada).await, vec![connected.clone()]);

    let (status, offered) = workshop.models(&ada, &connected["id"]).await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<_> = offered["models"]
        .as_array()
        .expect("models")
        .iter()
        .map(|m| m["id"].clone())
        .collect();
    assert_eq!(ids, vec![json!("gpt-5.5"), json!("gpt-5.5-mini")]);
    assert_eq!(offered["models"][0]["name"], "GPT-5.5");

    let later = workshop.start(&ada).await;
    assert_eq!(pair(&later, "client_id").as_deref(), Some(CLIENT_ID));
    assert_eq!(pair(&later, "agent_name_hint"), None);
    assert_eq!(
        pair(&later, "ext_agent_host_id"),
        pair(&first, "ext_agent_host_id")
    );
}

#[tokio::test]
async fn a_saved_sign_in_does_not_hold_its_access_token_in_the_clear() {
    let (_db, workshop, ada) = crate::signed_in().await;
    workshop.connected(&ada, "first").await;
    let sealed = workshop.sealed().await;
    assert!(!sealed.is_empty());
    assert!(!String::from_utf8_lossy(&sealed).contains("access-first")); // allow-text-assert: proves the access token is absent from what is stored
}

#[tokio::test]
async fn signing_in_again_replaces_the_saved_sign_in_once_it_finishes() {
    let (_db, workshop, ada) = crate::signed_in().await;
    let connected = workshop.connected(&ada, "first").await;
    let before = workshop.sealed().await;

    let (status, _) = workshop.replaced(&ada, "limit", &connected).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(workshop.sealed().await, before);

    let (status, replaced) = workshop.replaced(&ada, "again", &connected).await;
    assert_eq!(status, StatusCode::OK, "{replaced}");
    assert_eq!(replaced["id"], connected["id"]);
    assert_ne!(replaced["updated_at"], connected["updated_at"]);
    assert_ne!(workshop.sealed().await, before);
    assert_eq!(workshop.listed(&ada).await, vec![replaced]);
}

#[tokio::test]
async fn a_sign_in_saves_only_over_the_connection_it_started_from() {
    let (_db, workshop, ada) = crate::signed_in().await;
    let connected = workshop.connected(&ada, "first").await;

    let another = workshop.approved(&ada, "another").await;
    let (status, refused) = workshop.finish(&ada, &another).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "provider_changed");

    let stale = workshop
        .approved_replacing(&ada, "stale", Some(&connected))
        .await;
    let (_, replaced) = workshop.replaced(&ada, "again", &connected).await;
    let (status, refused) = workshop.finish(&ada, &stale).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "provider_changed");
    assert_eq!(workshop.listed(&ada).await, vec![replaced.clone()]);

    let late = workshop
        .approved_replacing(&ada, "late", Some(&replaced))
        .await;
    let path = format!("/providers/{}", replaced["id"].as_str().expect("an id"));
    let (status, _) = workshop.send(&ada, Method::DELETE, &path, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(workshop.finish(&ada, &late).await.0, StatusCode::CONFLICT);
    assert!(workshop.listed(&ada).await.is_empty());
}

#[tokio::test]
async fn a_sign_in_finishes_once_and_only_from_its_own_address() {
    let (_db, workshop, ada) = crate::signed_in().await;
    let pasted = workshop.approved(&ada, "first").await;

    let (status, wrong) = workshop
        .finish(&ada, "http://127.0.0.1:1455/auth/callback")
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        wrong["error"]
            .as_str()
            .expect("a reason")
            .starts_with("That isn't the address")
    );
    let declined = "http://127.0.0.1:1455/auth/callback?error=access_denied&state=x";
    assert_eq!(
        workshop.finish(&ada, declined).await.1["code"],
        "sign_in_refused"
    );
    let unknown = pasted.replace("state=", "state=other");
    assert_eq!(
        workshop.finish(&ada, &unknown).await.1["code"],
        "sign_in_expired"
    );
    let unapproved = workshop
        .approved(&ada, "first")
        .await
        .replace("code=first", "code=never");
    assert_eq!(
        workshop.finish(&ada, &unapproved).await.1["code"],
        "sign_in_expired"
    );
    let denied = workshop.approved(&ada, "denied").await;
    assert_eq!(
        workshop.finish(&ada, &denied).await.1["code"],
        "sign_in_refused"
    );
    let moved = workshop.approved(&ada, "moved").await;
    assert_eq!(workshop.finish(&ada, &moved).await.1["code"], "redirect");

    let later = workshop.approved(&ada, "second").await;
    assert_eq!(workshop.finish(&ada, &later).await.0, StatusCode::CREATED);
    let (status, used) = workshop.finish(&ada, &later).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(used["code"], "sign_in_expired");
    assert_eq!(
        used["error"],
        "This sign-in expired or was already used. Open sign-in again."
    );
    let other_client = workshop
        .approved(&ada, "third")
        .await
        .replace(CLIENT_ID, "oaiapp_other");
    let (status, refused) = workshop.finish(&ada, &other_client).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused["code"], "sign_in_refused");
}

#[tokio::test]
async fn a_plan_that_cannot_be_used_saves_nothing() {
    let (_db, workshop, ada) = crate::signed_in().await;
    let cases = [
        ("plan-free", "plan_not_shared"),
        ("unshared", "plan_not_shared"),
        ("limit", "usage_limit"),
        ("wrong-nonce", "sign_in_refused"),
    ];
    for (code, expected) in cases {
        let pasted = workshop.approved(&ada, code).await;
        let (status, refused) = workshop.finish(&ada, &pasted).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY, "{code}");
        assert_eq!(refused["code"], expected, "{code}");
    }
    assert!(workshop.listed(&ada).await.is_empty());
}

#[tokio::test]
async fn chatgpt_is_never_connected_or_changed_with_a_key() {
    let (_db, workshop, ada) = crate::signed_in().await;
    let form = json!({ "kind": "chatgpt", "key": "sk-test" });
    let (status, refused) = workshop
        .send(&ada, Method::POST, "/providers", Some(form))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        refused["error"],
        "Connect ChatGPT by signing in with ChatGPT."
    );

    let connected = workshop.connected(&ada, "first").await;
    let path = format!("/providers/{}", connected["id"].as_str().expect("an id"));
    let edit = json!({ "key": "sk-test", "revision": connected["updated_at"] });
    assert_eq!(
        workshop.send(&ada, Method::PUT, &path, Some(edit)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        workshop.send(&ada, Method::DELETE, &path, None).await.0,
        StatusCode::NO_CONTENT
    );
    assert!(workshop.listed(&ada).await.is_empty());
}

#[tokio::test]
async fn only_a_signed_in_profile_with_a_settings_key_signs_in() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let (status, _) = workshop
        .send("", Method::POST, "/chatgpt/sign-in", Some(json!({})))
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let body = Some(json!({ "address": "x" }));
    let (status, _) = workshop
        .send("", Method::POST, "/chatgpt/sign-in/finish", body)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let keyless = Workshop::new(&db.pool, None).await;
    let ada = keyless.person().await;
    let (status, refusal) = keyless
        .send(&ada, Method::POST, "/chatgpt/sign-in", Some(json!({})))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refusal["code"], "no_settings_key");
    let wrong = Some(json!({ "replacing": { "id": "x" } }));
    let (status, _) = keyless
        .send(&ada, Method::POST, "/chatgpt/sign-in", wrong)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let junk = Some(json!({ "address": 1 }));
    let (status, _) = keyless
        .send(&ada, Method::POST, "/chatgpt/sign-in/finish", junk)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_settings_key_other_than_the_saved_one_saves_no_sign_in() {
    let (db, workshop, ada) = crate::signed_in().await;
    let other = prism3d::SettingsKey::from_hex(&"cd".repeat(32)).expect("a key");
    sqlx::query("insert into ai_settings_key_check (sealed) values ($1)")
        .bind(other.seal_check().expect("sealed"))
        .execute(&db.pool)
        .await
        .expect("name another key");
    let pasted = workshop.approved(&ada, "first").await;
    assert_eq!(workshop.finish(&ada, &pasted).await.0, StatusCode::CONFLICT);
    assert!(workshop.listed(&ada).await.is_empty());
}

#[tokio::test]
async fn an_address_missing_its_client_id_can_be_pasted_again_whole() {
    let (_db, workshop, ada) = crate::signed_in().await;
    let pasted = workshop.approved(&ada, "first").await;
    let cut = pasted.replace(&format!("&client_id={CLIENT_ID}"), "");
    assert_eq!(
        workshop.finish(&ada, &cut).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(workshop.finish(&ada, &pasted).await.0, StatusCode::CREATED);
}

#[tokio::test]
async fn of_two_first_sign_ins_only_the_client_id_kept_connects() {
    let (_db, workshop, ada) = crate::signed_in().await;
    let one = workshop.approved(&ada, "one").await;
    let other = workshop
        .approved(&ada, "other")
        .await
        .replace(CLIENT_ID, "oaiapp_other");
    let (status, connected) = workshop.finish(&ada, &one).await;
    assert_eq!(status, StatusCode::CREATED);
    let path = format!("/providers/{}", connected["id"].as_str().expect("an id"));
    workshop.send(&ada, Method::DELETE, &path, None).await;

    let (status, refused) = workshop.finish(&ada, &other).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "provider_changed");
    assert!(workshop.listed(&ada).await.is_empty());
    let later = workshop.start(&ada).await;
    assert_eq!(pair(&later, "client_id").as_deref(), Some(CLIENT_ID));
}

#[tokio::test]
async fn another_profile_neither_sees_nor_uses_nor_finishes_a_sign_in() {
    let (_db, workshop, ada) = crate::signed_in().await;
    let grace = workshop.person().await;
    let connected = workshop.connected(&ada, "first").await;
    assert!(workshop.listed(&grace).await.is_empty());
    assert_eq!(
        workshop.models(&grace, &connected["id"]).await.0,
        StatusCode::NOT_FOUND
    );
    let path = format!("/providers/{}", connected["id"].as_str().expect("an id"));
    let edit = json!({ "key": "sk-test", "revision": connected["updated_at"] });
    for (method, body) in [(Method::PUT, Some(edit)), (Method::DELETE, None)] {
        let (status, _) = workshop.send(&grace, method, &path, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    let (status, _) = workshop.replaced(&grace, "stolen", &connected).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(workshop.listed(&ada).await, vec![connected.clone()]);

    let adas = workshop.approved(&ada, "again").await;
    let (status, refused) = workshop.finish(&grace, &adas).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(refused["code"], "sign_in_expired");

    let own = workshop.connected(&grace, "grace").await;
    assert_ne!(own["id"], connected["id"]);
    assert_eq!(workshop.listed(&grace).await, vec![own]);
    assert_eq!(workshop.listed(&ada).await, vec![connected]);
}
