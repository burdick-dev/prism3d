use super::{Provider, json, parse, scoped_results};

#[test]
fn discover_keeps_results_but_omits_previews_over_the_upload_text_budget() {
    let prefix = "https://imgs.search.brave.com/";
    let padding = "a".repeat(4096 - prefix.len() - "%C3%A9".len());
    let boundary = format!("{prefix}{padding}é");
    let oversized = format!("{boundary}x");
    let payload = json!({"web":{"results":[
        {"title":"At the limit", "url":"https://printables.com/model/1", "thumbnail":{"src":boundary}},
        {"title":"Past the limit", "url":"https://printables.com/model/2", "thumbnail":{"src":oversized}}
    ]}})
    .to_string();
    let results = scoped_results(
        Provider::Brave,
        parse(Provider::Brave, payload.as_bytes()).unwrap(),
        &["printables.com".into()],
    );
    let results = serde_json::to_value(results).unwrap();
    assert_eq!(results.as_array().unwrap().len(), 2);
    assert_eq!(
        results[0]["thumbnail_url"],
        format!("{prefix}{padding}%C3%A9")
    );
    assert_eq!(results[1]["title"], "Past the limit");
    assert!(results[1].get("thumbnail_url").is_none());
}
