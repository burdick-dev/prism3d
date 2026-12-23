use std::collections::HashMap;

use axum::extract::{Form, Query};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Redirect;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};

#[cfg(unix)]
use super::super::searxng::fixture_config;
use super::super::searxng::fixture_selection;
use super::super::{SearchResults, WebSearch};
use super::{Failure, PROVIDERS, Provider, fixture};

type Fields = HashMap<String, String>;
const KEY: Option<&str> = Some("fixture-only-key");

async fn search(
    web: &WebSearch,
    provider: Provider,
    query: &str,
    domains: &[String],
    page: u8,
) -> Result<SearchResults, Failure> {
    if provider == Provider::Searxng {
        let names = ["duckduckgo".into(), "mwmbl".into()];
        web.search_searxng(fixture_selection(&names), query, domains, page)
            .await
    } else {
        web.search_hosted(provider, KEY, query, domains, page).await
    }
}

#[cfg(unix)]
#[tokio::test]
async fn bundled_catalog_and_search_reach_the_private_socket_without_a_tcp_listener() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("search.sock");
    let socket = tokio::net::UnixListener::bind(&path).unwrap();
    let app = Router::new()
        .route(
            "/config",
            get(|headers: HeaderMap| async move {
                assert_eq!(headers["host"], "localhost");
                assert!(!headers.contains_key("authorization"));
                Json(fixture_config())
            }),
        )
        .route(
            "/search",
            post(
                |uri: Uri, headers: HeaderMap, form: Form<Fields>| async move {
                    assert_eq!(headers["host"], "localhost");
                    searxng(uri, headers, form).await
                },
            ),
        );
    tokio::spawn(async move { axum::serve(socket, app).await });
    let web = WebSearch::with_socket(&path).unwrap();
    let catalog = web.searxng_catalog().await.unwrap();
    let names = ["duckduckgo".into(), "mwmbl".into()];
    let result = web
        .search_searxng(
            catalog.select(&names).unwrap(),
            "clip 1:12",
            &["printables.com".into(), "models.example".into()],
            1,
        )
        .await
        .unwrap();
    assert_eq!(result.results.len(), 1);
    assert_eq!(result.next_page, Some(2));
}

#[cfg(unix)]
#[tokio::test]
async fn an_unreachable_socket_has_no_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let web = WebSearch::with_socket(&dir.path().join("missing.sock")).unwrap();
    assert!(web.searxng_catalog().await.is_none());
}

#[tokio::test]
async fn searxng_uses_only_form_parameters_not_engine_bangs_credentials_or_a_total() {
    let web = fixture(Router::new().route("/searxng", post(searxng))).await;
    let domains = ["printables.com".into(), "models.example".into()];
    for (page, next) in [(1, Some(2)), (2, Some(3)), (10, None)] {
        let result = search(
            &web,
            Provider::Searxng,
            "clip (1:12) !images !!g :fr <500 !! | OR site:other.example",
            &domains,
            page,
        )
        .await
        .unwrap();
        assert_eq!(result.next_page, next);
        assert!(!result.partial);
        let results = serde_json::to_value(result).unwrap();
        assert_eq!(results["results"][0]["snippet"], format!("Page {page}"));
    }
}

async fn searxng(uri: Uri, headers: HeaderMap, Form(form): Form<Fields>) -> Json<Value> {
    assert!(uri.query().is_none());
    for name in ["authorization", "x-api-key", "x-subscription-token"] {
        assert!(!headers.contains_key(name));
    }
    assert_eq!(form.len(), 5);
    assert_eq!(form["format"], "json");
    assert_eq!(form["engines"], "duckduckgo,mwmbl");
    assert!(!form.contains_key("categories"));
    assert_eq!(form["safesearch"], "2");
    assert_eq!(
        form["q"],
        "clip 1:12 (site:printables.com OR site:models.example)"
    );
    Json(json!({"number_of_results":0,"results":[
        {"title":"Clip","url":"https://www.printables.com/clip","content":format!("Page {}",form["pageno"])}
    ]}))
}

#[tokio::test]
async fn removing_operators_cannot_turn_a_query_into_a_site_wide_search() {
    let web = fixture(Router::new()).await;
    for provider in [Provider::Searxng, Provider::Brave, Provider::Serper] {
        let result = search(
            &web,
            provider,
            "!!g OR (SITE:example.org) !images",
            &["models.example".into()],
            1,
        )
        .await
        .unwrap();
        assert!(result.results.is_empty());
        assert_eq!(result.next_page, None);
    }
}

#[tokio::test]
async fn brave_uses_offsets_and_the_providers_more_flag_even_when_pages_overlap() {
    let web = fixture(Router::new().route("/brave", get(brave))).await;
    let domains = ["printables.com".into()];
    for (page, next) in [(1, Some(2)), (2, None), (10, None)] {
        let result = web
            .search_hosted(Provider::Brave, KEY, "cable clip", &domains, page)
            .await
            .unwrap();
        assert_eq!(result.next_page, next);
        let cards = serde_json::to_value(result.results).unwrap();
        assert_eq!(cards[0]["snippet"], "Snap fit");
        assert_eq!(cards[0]["details"], "Snap fit\n\nNo supports");
        assert_eq!(cards[1]["title"], format!("Offset {}", page - 1));
    }
}

async fn brave(headers: HeaderMap, Query(q): Query<Fields>) -> Json<Value> {
    assert_eq!(headers["x-subscription-token"], "fixture-only-key");
    assert_eq!(q["count"], "20");
    assert_eq!(q["q"], "cable clip (site:printables.com)");
    assert_eq!(q["safesearch"], "strict");
    assert_eq!(q["result_filter"], "web");
    assert_eq!(q["text_decorations"], "false");
    assert_eq!(q["spellcheck"], "false");
    assert_eq!(q["extra_snippets"], "true");
    assert!(!q.values().any(|value| value.contains("fixture-only-key"))); // allow-text-assert: the API key is a secret
    Json(json!({
        "query":{"more_results_available": q["offset"] != "1"},
        "web":{"results":[
            {"title":"Clip","url":"https://printables.com/clip","description":"Snap fit",
             "extra_snippets":["Snap fit", "No <b>supports</b>"]},
            {"title":format!("Offset {}",q["offset"]),"url":format!("https://printables.com/{}", q["offset"])}
        ]}
    }))
}

#[tokio::test]
async fn tavily_requests_basic_scoped_search_without_answers_raw_content_or_paging() {
    let router = Router::new().route(
        "/tavily",
        post(
            |uri: Uri, headers: HeaderMap, Json(body): Json<Value>| async move {
                assert!(uri.query().is_none());
                assert_eq!(headers["authorization"], "Bearer fixture-only-key");
                assert_eq!(
                    body,
                    json!({
                        "query":"cable clip", "search_depth":"basic", "max_results":20,
                        "include_domains":["models.example","printables.com"], "safe_search":true,
                        "include_images":true, "include_answer":false, "include_raw_content":false
                    })
                );
                let hits: Vec<_> = (0..21)
                    .map(|n| json!({"title":"Clip","url":format!("https://models.example/{n}")}))
                    .collect();
                Json(json!({"results":hits}))
            },
        ),
    );
    let result = fixture(router)
        .await
        .search_hosted(
            Provider::Tavily,
            KEY,
            "cable clip",
            &["models.example".into(), "printables.com".into()],
            1,
        )
        .await
        .unwrap();
    assert_eq!(result.results.len(), 20);
    assert_eq!(result.next_page, None);
}

#[tokio::test]
async fn serper_requests_organic_results_only_once_without_guessing_a_next_page() {
    async fn serper(uri: Uri, headers: HeaderMap, Json(body): Json<Value>) -> Json<Value> {
        assert!(uri.query().is_none());
        assert_eq!(headers["x-api-key"], "fixture-only-key");
        assert_eq!(
            body,
            json!({"q":"clip (site:printables.com)","safe":"active"})
        );
        Json(json!({
            "images":["https://imgs.search.brave.com/unrelated"],
            "organic":[{"title":"Clip","link":"https://printables.com/clip","snippet":"Spring clip",
                        "imageUrl":"https://images.printables.com/not-approved.jpg"}]
        }))
    }
    let result = fixture(Router::new().route("/serper", post(serper)))
        .await
        .search_hosted(Provider::Serper, KEY, "clip", &["printables.com".into()], 1)
        .await
        .unwrap();
    assert_eq!(result.next_page, None);
    let cards = serde_json::to_value(result.results).unwrap();
    assert_eq!(cards[0]["snippet"], "Spring clip");
    assert_eq!(cards[0]["images"], json!([]));
}

#[tokio::test]
async fn invalid_pages_fail_before_network_access() {
    let web = fixture(Router::new()).await;
    let domains = ["printables.com".into()];
    for provider in PROVIDERS {
        let last = if matches!(provider, Provider::Serper | Provider::Tavily) {
            1
        } else {
            10
        };
        for page in [0, last + 1, 255] {
            assert!(matches!(
                search(&web, provider, "clip", &domains, page).await,
                Err(Failure::InvalidPage)
            ));
        }
    }
}

#[tokio::test]
async fn missing_or_invalid_keys_fail_before_network_access() {
    let web = fixture(Router::new()).await;
    let domains = ["printables.com".into()];
    for provider in [Provider::Brave, Provider::Serper, Provider::Tavily] {
        for key in [None, Some(""), Some("bad\nheader")] {
            assert!(matches!(
                web.search_hosted(provider, key, "clip", &domains, 1).await,
                Err(Failure::KeyRejected)
            ));
        }
    }
    assert!(matches!(
        web.search_hosted(Provider::Searxng, KEY, "clip", &domains, 1)
            .await,
        Err(Failure::KeyRejected)
    ));
}

#[tokio::test]
async fn overlong_scopes_fail_before_network_access() {
    let web = fixture(Router::new()).await;
    let domains = ["printables.com".into()];
    for query in ["clip ".repeat(75), "x".repeat(600)] {
        assert!(matches!(
            web.search_hosted(Provider::Brave, KEY, &query, &domains, 1)
                .await,
            Err(Failure::ScopeTooLong)
        ));
    }
}

#[tokio::test]
async fn provider_errors_keep_credentials_private_and_distinguish_limits_from_outages() {
    for (provider, status, expected) in [
        (Provider::Brave, 401, Failure::KeyRejected),
        (Provider::Serper, 403, Failure::KeyRejected),
        (Provider::Searxng, 403, Failure::Unavailable),
        (Provider::Searxng, 429, Failure::Limit),
        (Provider::Tavily, 432, Failure::Limit),
        (Provider::Tavily, 433, Failure::Limit),
        (Provider::Brave, 500, Failure::Unavailable),
    ] {
        let web = fixture(Router::new().fallback(move || async move {
            (StatusCode::from_u16(status).unwrap(), "fixture-only-key")
        }))
        .await;
        let result = search(&web, provider, "clip", &["printables.com".into()], 1).await;
        assert_eq!(result.err(), Some(expected));
    }
}

#[tokio::test]
async fn never_follow_redirects_or_accept_oversized_or_malformed_bodies() {
    let router = Router::new()
        .route("/brave", get(|| async { Redirect::temporary("/other") }))
        .route(
            "/other",
            get(|| async { Json(json!({"web":{"results":[]}})) }),
        )
        .route(
            "/searxng",
            post(|| async {
                format!(r#"{{"results":[],"padding":"{}"}}"#, "x".repeat(512 * 1024))
            }),
        )
        .route("/tavily", post(|| async { "not JSON" }));
    let web = fixture(router).await;
    for provider in [Provider::Brave, Provider::Searxng, Provider::Tavily] {
        assert!(matches!(
            search(&web, provider, "clip", &["printables.com".into()], 1).await,
            Err(Failure::UnexpectedReply)
        ));
    }
}
