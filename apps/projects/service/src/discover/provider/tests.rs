mod handoff;
mod preview;
mod requests;

use axum::Router;
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::{Failure, Provider, WebSearch};

const PROVIDERS: [Provider; 4] = [
    Provider::Searxng,
    Provider::Brave,
    Provider::Tavily,
    Provider::Serper,
];

async fn fixture(router: Router) -> WebSearch {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });
    WebSearch::fixture(&format!("http://{address}"))
}

fn response(provider: Provider, payload: Value, domains: &[&str]) -> Result<Value, Failure> {
    let domains: Vec<_> = domains.iter().map(|s| s.to_string()).collect();
    let page = super::normalize(
        provider,
        &serde_json::to_vec(&payload).unwrap(),
        &domains,
        1,
        None,
    )?;
    Ok(serde_json::to_value(page).unwrap())
}

fn cards(provider: Provider, hits: Value, domains: &[&str]) -> Vec<Value> {
    let payload =
        match provider {
            Provider::Brave => json!({"web":{"results":hits}}),
            Provider::Searxng | Provider::Tavily => json!({"results":hits}),
            Provider::Serper => {
                let organic: Vec<_> = hits.as_array().unwrap().iter().map(|hit| {
                json!({"title":hit["title"],"link":hit["url"],"snippet":hit["snippet"]})
            }).collect();
                json!({"organic":organic})
            }
        };
    response(provider, payload, domains).unwrap()["results"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn saved_credential_ids_match_the_provider_names_on_the_wire() {
    for provider in PROVIDERS {
        assert_eq!(serde_json::to_value(provider).unwrap(), provider.id());
    }
}

#[test]
fn every_adapter_keeps_only_selected_web_links_in_order() {
    let hits = json!([
        {"title":"Clip","url":"https://www.printables.com/model/1"},
        {"title":"Repeat","url":"https://www.printables.com/model/1#other"},
        {"title":"Wrong domain","url":"https://printables.com.example/model/2"},
        {"title":"Non-web","url":"ftp://printables.com/model/3"},
        {"title":"Other model site","url":"https://makerworld.com/en/models/4"},
        {"title":"Lid","url":"https://printables.com/model/5"},
        {"title":"Unexpected port","url":"https://printables.com:5000/model/6"},
        {"title":"No credentials in results","url":"https://user:secret@printables.com/model/6"},
        {"title":"Blank credentials","url":"https://@printables.com/model/6"},
        {"title":" ","url":"https://printables.com/model/7"},
        {"title":"Missing URL"},
        {"title":"Bad URL","url":"/model/8"},
        {"title":"Oversized","url":format!("https://printables.com/{}", "x".repeat(4096))}
    ]);
    for provider in PROVIDERS {
        let results = cards(
            provider,
            hits.clone(),
            &["printables.com", "www.printables.com"],
        );
        assert_eq!(results.len(), 2);
        assert_eq!(results[0]["title"], "Clip");
        assert_eq!(results[0]["domain"], "www.printables.com");
        assert_eq!(results[1]["title"], "Lid");
        assert_eq!(results[1]["domain"], "printables.com");
        assert_eq!(results[1]["snippet"], Value::Null);
        assert_eq!(results[1]["images"], json!([]));
        assert!(results[1].get("details").is_none());
    }
}

#[test]
fn searxng_distinguishes_empty_outage_and_partial_results() {
    let empty = json!({"results":[], "unresponsive_engines":[]});
    let domains = &["printables.com"];
    assert_eq!(
        response(Provider::Searxng, empty, domains).unwrap(),
        json!({"results":[], "partial":false, "next_page":null})
    );
    let mut failed = json!({"results":[], "unresponsive_engines":[["example","timeout"]]});
    assert!(matches!(
        response(Provider::Searxng, failed.clone(), domains),
        Err(Failure::Unavailable)
    ));
    failed["results"] = json!([{"title":"Clip","url":"https://printables.com/clip",
        "engines":["brave","google","brave",null]}]);
    let page = response(Provider::Searxng, failed, domains).unwrap();
    assert_eq!(page["partial"], true);
    assert_eq!(page["results"][0]["title"], "Clip");
    assert_eq!(page["results"][0]["engine_count"], 2);
    assert_eq!(page["next_page"], 2);
}

#[test]
fn searxng_treats_a_partial_page_without_usable_matches_as_unavailable() {
    let partial = json!({
        "results": [{"title":"Wrong site","url":"https://example.com/clip"}],
        "unresponsive_engines": [["google","access denied"]]
    });
    assert!(matches!(
        response(Provider::Searxng, partial, &["printables.com"]),
        Err(Failure::Unavailable)
    ));
}

#[test]
fn searxng_keeps_paging_when_every_hit_is_outside_the_selected_sites() {
    let body = json!({"results":[{"title":"Wrong site","url":"https://example.com/clip"}]});
    let page = response(Provider::Searxng, body, &["printables.com"]).unwrap();
    assert_eq!(page["results"], json!([]));
    assert_eq!(page["next_page"], 2);
}

#[test]
fn brave_can_continue_after_filtering_an_entire_page_without_showing_offsite_results() {
    let body = json!({
        "query": {"more_results_available":true},
        "web": {"results":[{"title":"Wrong site","url":"https://example.com/clip"}]}
    });
    let page = response(Provider::Brave, body, &["printables.com"]).unwrap();
    assert_eq!(page["results"], json!([]));
    assert_eq!(page["next_page"], 2);
}

#[test]
fn serper_accepts_empty_organic_or_a_recognizable_search_envelope_but_not_errors() {
    let domains = &["printables.com"];
    let echo = json!({"q":"clip (site:printables.com)","type":"search"});
    for body in [
        json!({"organic":[]}),
        json!({"searchParameters":echo,"credits":1}),
    ] {
        assert_eq!(
            response(Provider::Serper, body, domains).unwrap(),
            json!({"results":[], "partial":false, "next_page":null})
        );
    }
    for body in [
        json!({"searchParameters":{},"credits":1}),
        json!({"searchParameters":{"type":"images","q":"clip"},"credits":1}),
        json!({"searchParameters":echo,"credits":1,"organic":{}}),
        json!({"searchParameters":echo,"credits":1,"message":"Request refused"}),
        json!({"searchParameters":echo,"statusCode":403,"organic":[]}),
    ] {
        assert!(matches!(
            response(Provider::Serper, body, domains),
            Err(Failure::UnexpectedReply)
        ));
    }
}

#[test]
fn malformed_and_error_responses_are_not_empty_pages_or_successful_connection_tests() {
    for provider in PROVIDERS {
        for body in [
            json!({"error":"refused"}),
            json!({"results":null}),
            json!({}),
        ] {
            assert!(matches!(
                response(provider, body, &["printables.com"]),
                Err(Failure::UnexpectedReply)
            ));
        }
    }
    for empty in [
        json!({"query":{"original":"clip","more_results_available":false}}),
        json!({"type":"search"}),
    ] {
        assert_eq!(
            response(Provider::Brave, empty, &["printables.com"]).unwrap()["results"],
            json!([])
        );
    }
}
