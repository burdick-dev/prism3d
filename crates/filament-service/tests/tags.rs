//! A spool's NFC tags through the API (#123 step 5.5.6): typed in by hand on its page, refused
//! while another spool has them, removed, and kept in its history.

// The tags need only part of the shared service helper.
#[allow(dead_code)]
mod support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::kinds;
use support::service;

async fn spool(service: &Service) -> i64 {
    service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await
}

fn tags(spool: &Value) -> Vec<(String, String, bool)> {
    spool["tags"]
        .as_array()
        .expect("tags")
        .iter()
        .map(|tag| {
            (
                tag["kind"].as_str().expect("kind").to_string(),
                tag["value"].as_str().expect("value").to_string(),
                tag["released_at"].is_string(),
            )
        })
        .collect()
}

fn nfc(value: &str, released: bool) -> (String, String, bool) {
    ("nfc".to_string(), value.to_string(), released)
}

#[tokio::test]
async fn a_tag_typed_on_the_spools_page_is_listed_and_in_its_history() {
    let service = service().await;
    let number = spool(&service).await;
    let path = format!("/api/filament/spools/{number}/tags");

    let (status, answer) = service
        .post(&path, json!({ "value": "  04:A2:5B:7C:91:3E:80 " }))
        .await;

    assert_eq!(status, 200, "{answer}");
    assert_eq!(tags(&answer), [nfc("04:A2:5B:7C:91:3E:80", false)]);
    assert_eq!(kinds(&answer), ["added", "tag_added"]);
    let event = &answer["history"][1]["detail"];
    assert_eq!(
        *event,
        json!({ "kind": "nfc", "value": "04:A2:5B:7C:91:3E:80" })
    );
    let page = service.get(&format!("/api/filament/spools/{number}")).await;
    assert_eq!(tags(&page), tags(&answer));

    let (status, blank) = service.post(&path, json!({ "value": "   " })).await;
    assert_eq!(status, 422, "{blank}");
}

#[tokio::test]
async fn a_tag_written_another_way_is_the_same_tag() {
    let service = service().await;
    let first = spool(&service).await;
    let second = spool(&service).await;
    let (status, answer) = service
        .post(
            &format!("/api/filament/spools/{first}/tags"),
            json!({ "value": "04:a1:b2" }),
        )
        .await;
    assert_eq!(status, 200, "{answer}");

    let (status, refused) = service
        .post(
            &format!("/api/filament/spools/{second}/tags"),
            json!({ "value": "04A1B2" }),
        )
        .await;
    assert_eq!(status, 409, "{refused}");
    assert_eq!(
        refused["error"],
        "That NFC tag is already on another spool."
    );
}

#[tokio::test]
async fn a_tag_on_one_spool_is_refused_for_another_until_it_is_removed() {
    let service = service().await;
    let first = spool(&service).await;
    let second = spool(&service).await;
    let (_, answer) = service
        .post(
            &format!("/api/filament/spools/{first}/tags"),
            json!({ "value": "04:A1" }),
        )
        .await;
    let id = answer["tags"][0]["id"].as_str().expect("id").to_string();
    let second_tags = format!("/api/filament/spools/{second}/tags");

    let (status, refused) = service
        .post(&second_tags, json!({ "value": "04:A1" }))
        .await;
    assert_eq!(status, 409, "{refused}");
    assert_eq!(
        refused["error"],
        "That NFC tag is already on another spool."
    );

    // Only the spool it is on can take it off.
    let (status, _) = service
        .send(Method::DELETE, &format!("{second_tags}/{id}"), None)
        .await;
    assert_eq!(status, 404);
    let (status, removed) = service
        .send(
            Method::DELETE,
            &format!("/api/filament/spools/{first}/tags/{id}"),
            None,
        )
        .await;
    assert_eq!(status, 200, "{removed}");
    assert!(tags(&removed).is_empty());
    assert_eq!(kinds(&removed), ["added", "tag_added", "tag_removed"]);

    let (status, moved) = service
        .post(&second_tags, json!({ "value": "04:A1" }))
        .await;
    assert_eq!(status, 200, "{moved}");
    assert_eq!(tags(&moved), [nfc("04:A1", false)]);
}

#[tokio::test]
async fn a_used_up_spool_lists_its_released_tag_and_takes_no_new_one() {
    let service = service().await;
    let number = spool(&service).await;
    let path = format!("/api/filament/spools/{number}/tags");
    service.post(&path, json!({ "value": "04:B2" })).await;
    let (status, _) = service
        .post(
            &format!("/api/filament/spools/{number}/weight"),
            json!({ "remaining_grams": 0 }),
        )
        .await;
    assert_eq!(status, 200);

    let page = service.get(&format!("/api/filament/spools/{number}")).await;
    assert_eq!(tags(&page), [nfc("04:B2", true)]);
    let (status, refused) = service.post(&path, json!({ "value": "04:C3" })).await;
    assert_eq!(status, 409, "{refused}");
}
