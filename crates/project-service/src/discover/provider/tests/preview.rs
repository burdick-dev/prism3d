use super::{Provider, parse, scoped_results};
use serde_json::{Value, json};

fn brave_cards(hits: impl serde::Serialize) -> Vec<Value> {
    let payload = json!({"web":{"results":hits}}).to_string();
    scoped_results(
        Provider::Brave,
        parse(Provider::Brave, payload.as_bytes()).unwrap(),
        &["printables.com".into()],
    )
    .into_iter()
    .map(|card| serde_json::to_value(card).unwrap())
    .collect()
}

#[test]
fn only_brave_served_preview_urls_are_exposed_as_thumbnails() {
    let preview = "https://imgs.search.brave.com/model-preview";
    let thumbnails = [
        json!({"src":preview, "original":"https://images.printables.com/full-image"}),
        json!({"src":preview, "logo":true}),
        json!({"src":"https://images.printables.com/direct.jpg"}),
        json!({"src":"https://imgs.search.brave.com.example/preview"}),
        json!({"src":"http://imgs.search.brave.com/preview"}),
        json!({"src":"https://imgs.search.brave.com:444/preview"}),
        json!({"src":"https://user@imgs.search.brave.com/preview"}),
        json!({"original":"https://images.printables.com/full-image"}),
        json!({"src":42}),
        json!("malformed optional metadata"),
    ];
    let hits: Vec<_> = thumbnails.into_iter().enumerate().map(|(i, thumbnail)| json!({
        "title":"Model", "url":format!("https://www.printables.com/model/{i}"), "thumbnail":thumbnail
    })).collect();
    let cards = brave_cards(&hits);
    assert_eq!(cards[0]["thumbnail_url"], preview);
    assert_eq!(cards.len(), hits.len());
    for item in &cards[1..] {
        assert!(item.get("thumbnail_url").is_none());
    }
    let mojeek = json!({"response":{"status":"OK","results":&hits[..1]}}).to_string();
    let result = scoped_results(
        Provider::Mojeek,
        parse(Provider::Mojeek, mojeek.as_bytes()).unwrap(),
        &["printables.com".into()],
    );
    assert!(
        serde_json::to_value(&result[0])
            .unwrap()
            .get("thumbnail_url")
            .is_none()
    );
}

#[test]
fn discover_keeps_results_but_omits_previews_over_the_upload_text_budget() {
    let prefix = "https://imgs.search.brave.com/";
    let padding = "a".repeat(4096 - prefix.len() - "%C3%A9".len());
    let boundary = format!("{prefix}{padding}é");
    let oversized = format!("{boundary}x");
    let results = brave_cards(json!([
        {"title":"At the limit", "url":"https://printables.com/model/1", "thumbnail":{"src":boundary}},
        {"title":"Past the limit", "url":"https://printables.com/model/2", "thumbnail":{"src":oversized}}
    ]));
    assert_eq!(results.len(), 2);
    assert_eq!(
        results[0]["thumbnail_url"],
        format!("{prefix}{padding}%C3%A9")
    );
    assert_eq!(results[1]["title"], "Past the limit");
    assert!(results[1].get("thumbnail_url").is_none());
}
