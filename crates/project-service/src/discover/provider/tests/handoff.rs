use super::{Provider, parse, scoped_results};
use serde_json::json;

#[test]
fn discover_keeps_distinct_makerworld_profiles_but_not_arbitrary_fragments() {
    let listing = "https://makerworld.com/en/models/42-clip";
    let profiles = [
        format!("{listing}#profileId-123"),
        format!("{listing}#profileId-456"),
    ];
    let hits = json!([
        {"title":"PLA","url":profiles[0]},
        {"title":"PETG","url":profiles[1]},
        {"title":"Repeat","url":profiles[0]},
        {"title":"Listing","url":format!("{listing}#profileId-123&other")},
        {"title":"Repeat listing","url":format!("{listing}#profileId-")},
        {"title":"Other","url":"https://makerworld.com.example.org/models/42#profileId-123"},
        {"title":"Printables","url":"https://www.printables.com/model/31?lang=en#comments"}
    ]);
    for (provider, payload) in [
        (Provider::Brave, json!({"web":{"results":hits}})),
        (
            Provider::Mojeek,
            json!({"response":{"status":"OK","results":hits}}),
        ),
    ] {
        let results = scoped_results(
            provider,
            parse(provider, payload.to_string().as_bytes()).unwrap(),
            &[
                "makerworld.com".into(),
                "example.org".into(),
                "printables.com".into(),
            ],
        );
        let urls: Vec<_> = results.iter().map(|item| item.url.as_str()).collect();
        let ids: Vec<_> = results
            .iter()
            .map(|item| serde_json::to_value(item).unwrap()["listing_profile_id"].clone())
            .collect();
        assert_eq!(json!(ids), json!(["123", "456", null, null, null]));
        assert_eq!(
            urls,
            [
                &profiles[0],
                &profiles[1],
                listing,
                "https://makerworld.com.example.org/models/42",
                "https://www.printables.com/model/31?lang=en",
            ]
        );
    }
}
