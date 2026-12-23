use super::{Provider, cards, response};
use serde_json::{Value, json};

fn brave_cards(hits: impl serde::Serialize) -> Vec<Value> {
    cards(Provider::Brave, json!(hits), &["printables.com"])
}

#[test]
fn keep_a_whole_brave_page_in_rank_order() {
    let hits: Vec<_> = (1..=20)
        .map(|rank| json!({"title":rank.to_string(), "url":format!("https://printables.com/model/{rank}")}))
        .collect();
    let cards = brave_cards(hits);
    assert_eq!(cards.len(), 20);
    assert_eq!(cards[0]["title"], "1");
    assert_eq!(cards[19]["title"], "20");
}

#[test]
fn brave_extras_without_a_description_stay_in_preview_paragraphs_only() {
    let cards = brave_cards(json!([{
        "title":"Clip", "url":"https://printables.com/clip",
        "extra_snippets":[" ", null, "Snap <b>fit</b>", "Snap fit", "No supports", "PLA", "Sixth"]
    }]));
    assert_eq!(cards[0]["snippet"], Value::Null);
    assert_eq!(cards[0]["details"], "Snap fit\n\nNo supports\n\nPLA");
}

#[test]
fn only_brave_served_preview_urls_are_exposed_as_thumbnails() {
    let preview = "https://imgs.search.brave.com/model-preview";
    let thumbnails = [
        json!({"src":preview, "original":"https://images.printables.com/full-image"}),
        json!({"src":preview, "logo":true}),
        json!({"src":preview, "logo":"true"}),
        json!({"url":preview}),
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
    assert_eq!(cards[0]["images"], json!([preview]));
    assert_eq!(cards.len(), hits.len());
    for item in &cards[1..] {
        assert!(item.get("thumbnail_url").is_none());
        assert_eq!(item["images"], json!([]));
    }
}

#[test]
fn searxng_checks_both_images_on_each_web_hit_and_never_supplies_a_logo() {
    let first = "https://imgs.search.brave.com/clip";
    let second = "https://imgs.search.brave.com/side";
    let hits = json!([
        {"title":"Clip", "url":"https://printables.com/1", "thumbnail":first, "img_src":second},
        {"title":"Blank", "url":"https://printables.com/2", "thumbnail":null, "content":null},
        {"title":"Unsafe", "url":"https://printables.com/3", "thumbnail":"data:image/png,xxx", "img_src":"http://localhost/p"},
        {"title":"Logo", "url":"https://printables.com/4", "thumbnail":first, "logo":true},
        {"title":"View", "url":"https://printables.com/5", "thumbnail":"https://printables.com/5.png", "img_src":second},
        {"title":"Same", "url":"https://printables.com/6", "thumbnail":first, "img_src":format!("{first}#other")},
        {"title":"Object", "url":"https://printables.com/7", "thumbnail":{"src":first, "logo":true}},
        {"title":"Icon", "url":"https://printables.com/8", "img_src":"https://imgs.search.brave.com/site-logo.png"}
    ]);
    let items = cards(Provider::Searxng, hits, &["printables.com"]);
    assert_eq!(items[0]["thumbnail_url"], first);
    assert_eq!(items[0]["images"], json!([first, second]));
    assert_eq!(items[4]["thumbnail_url"], second);
    assert_eq!(items[5]["images"], json!([first]));
    for i in [1, 2, 3, 6, 7] {
        assert!(items[i].get("thumbnail_url").is_none());
        assert_eq!(items[i]["images"], json!([]));
    }
}

#[test]
fn tavily_uses_only_bounded_distinct_per_result_photos_and_plain_content() {
    let first = "https://imgs.search.brave.com/clip?w=120";
    let mut photos = vec![
        json!("https://printables.com/local"),
        json!({"url":first, "logo":true}),
        json!(first),
        json!({"url":"https://imgs.search.brave.com/clip?w=640"}),
        json!("https://imgs.search.brave.com/clip-640x480"),
        json!({"url":"https://imgs.search.brave.com/side","description":"Side"}),
    ];
    photos.extend((0..10).map(|n| json!(format!("https://imgs.search.brave.com/image{n}"))));
    let payload = json!({
        "images":["https://imgs.search.brave.com/unrelated"], "answer":"Ignore me",
        "results":[
            {"title":"<b>Clip</b> &amp; lid", "url":"https://printables.com/model/1", "images":photos,
             "content":format!("<strong>Clip</strong>\n<script>hidden</script>{}", "é".repeat(3000))},
            {"title":"Handle", "url":"https://printables.com/model/2", "raw_content":"Not an excerpt"}
        ]
    });
    let page = response(Provider::Tavily, payload, &["printables.com"]).unwrap();
    let items = &page["results"];
    assert_eq!(items[0]["title"], "Clip & lid");
    assert_eq!(items[0]["snippet"], format!("Clip {}", "é".repeat(395)));
    assert_eq!(items[0]["details"], format!("Clip {}", "é".repeat(1995)));
    assert_eq!(items[0]["thumbnail_url"], first);
    assert_eq!(items[0]["images"].as_array().unwrap().len(), 6);
    assert_eq!(items[0]["images"][1], "https://imgs.search.brave.com/side");
    assert_eq!(items[1]["images"], json!([]));
    assert_eq!(items[1]["snippet"], Value::Null);
    assert!(items[1].get("details").is_none());
}

#[test]
fn serper_never_exposes_untrusted_images_or_logo_metadata() {
    let trusted = "https://imgs.search.brave.com/preview";
    let page = response(Provider::Serper, json!({"organic":[
        {"title":"Box","link":"https://printables.com/1","imageUrl":trusted},
        {"title":"Logo","link":"https://printables.com/2","imageUrl":trusted,"isLogo":true},
        {"title":"Site","link":"https://printables.com/3","imageUrl":"https://printables.com/box.jpg"}
    ]}), &["printables.com"]).unwrap();
    assert_eq!(page["results"][0]["images"], json!([trusted]));
    assert_eq!(page["results"][1]["images"], json!([]));
    assert_eq!(page["results"][2]["images"], json!([]));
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
