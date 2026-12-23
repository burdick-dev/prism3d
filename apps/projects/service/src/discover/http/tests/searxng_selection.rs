use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Form;

use super::*;

const REQUIRED: &str = "searxng_engines_required";
const CHANGED: &str = "searxng_engines_changed";
const MISSING: &str = "searxng_engines_missing";

struct Upstream {
    config: Mutex<(StatusCode, Value)>,
    config_reads: AtomicUsize,
    searches: Mutex<Vec<HashMap<String, String>>>,
    search_reply: Mutex<Option<Value>>,
}

impl Upstream {
    async fn start(pool: &PgPool) -> (ApiClient, Arc<Self>) {
        let upstream = Arc::new(Self {
            config: Mutex::new((StatusCode::OK, fixture_config())),
            config_reads: AtomicUsize::new(0),
            searches: Mutex::default(),
            search_reply: Mutex::default(),
        });
        let routes = Router::new()
            .route("/config", get(config))
            .route("/searxng", post(search))
            .with_state(upstream.clone());
        (
            ApiClient::with_providers(pool, None, routes).await,
            upstream,
        )
    }

    fn searches(&self) -> Vec<(String, String, String)> {
        self.searches
            .lock()
            .unwrap()
            .iter()
            .map(|form| {
                assert!(!form.contains_key("categories"));
                (
                    form["q"].clone(),
                    form["pageno"].clone(),
                    form["engines"].clone(),
                )
            })
            .collect()
    }
}

async fn config(State(upstream): State<Arc<Upstream>>) -> (StatusCode, Json<Value>) {
    upstream.config_reads.fetch_add(1, Ordering::Relaxed);
    let (status, body) = upstream.config.lock().unwrap().clone();
    (status, Json(body))
}

async fn search(
    State(upstream): State<Arc<Upstream>>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    assert!(!headers.contains_key("authorization"));
    let query = form["q"].clone();
    upstream.searches.lock().unwrap().push(form);
    if let Some(reply) = upstream.search_reply.lock().unwrap().clone() {
        return Json(reply).into_response();
    }
    match query.split_whitespace().next().unwrap() {
        "outage" => Json(json!({
            "results": [{"title":"Wrong site","url":"https://example.com/clip"}],
            "unresponsive_engines": [["duckduckgo","timeout"]]
        }))
        .into_response(),
        "limited" => StatusCode::TOO_MANY_REQUESTS.into_response(),
        "example" => Json(json!({"results":[]})).into_response(),
        _ => Json(json!({"results":[
            {"title":"Clip","url":"https://printables.com/model/42"}
        ]}))
        .into_response(),
    }
}

async fn choices(api: &ApiClient, profile: &str) -> Value {
    let reply = api
        .request(Method::GET, "searxng", profile)
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), StatusCode::OK);
    assert_eq!(reply.headers()["Cache-Control"], "private, no-store");
    reply.json().await.unwrap()
}

async fn conflict(reply: Reply, code: &str) {
    assert_eq!(reply.status(), StatusCode::CONFLICT);
    assert_eq!(reply.headers()["Cache-Control"], "private, no-store");
    assert_eq!(reply.json::<Value>().await.unwrap(), json!({"code":code}));
}

fn page(query: &str, n: u8, revision: Option<&str>) -> Value {
    let mut body = json!({
        "provider":"searxng", "query":query, "domains":["printables.com"], "page":n
    });
    if let Some(revision) = revision {
        body["searxng_revision"] = json!(revision);
    }
    body
}

async fn save(api: &ApiClient, profile: &str, names: &[&str]) {
    let reply = api.save_engines(profile, names).await;
    assert_eq!(reply.status(), StatusCode::NO_CONTENT);
    assert_eq!(reply.headers()["Cache-Control"], "private, no-store");
}

#[tokio::test]
async fn engine_choices_are_profile_scoped_and_only_accept_unique_general_web_names() {
    let db = test_support::postgres().await;
    let (api, upstream) = Upstream::start(&db.pool).await;
    let available = json!(["duckduckgo", "mwmbl"]);
    assert_eq!(
        choices(&api, PROFILE).await,
        json!({"available":available,"selected":[]})
    );
    api.choose_duckduckgo().await;
    assert_eq!(
        choices(&api, OTHER).await,
        json!({"available":available,"selected":[]})
    );
    save(&api, OTHER, &["mwmbl"]).await;
    for invalid in [
        &["duckduckgo", "duckduckgo"][..],
        &["image search"],
        &["encyclopedia"],
        &["missing", "mwmbl"],
        &["MWMBL"],
    ] {
        assert_eq!(
            api.save_engines(OTHER, invalid).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    for (profile, engine) in [(PROFILE, "duckduckgo"), (OTHER, "mwmbl")] {
        assert_eq!(
            choices(&api, profile).await,
            json!({"available":available,"selected":[engine]}),
        );
        let reply = api
            .request(Method::POST, "test", profile)
            .json(&json!({"provider":"searxng"}))
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::OK);
        assert_eq!(
            reply.json::<Value>().await.unwrap(),
            json!({"partial":false,"failed_engines":[]})
        );
    }
    assert_eq!(
        upstream.searches(),
        [
            (
                "example (site:example.com)".into(),
                "1".into(),
                "duckduckgo".into()
            ),
            (
                "example (site:example.com)".into(),
                "1".into(),
                "mwmbl".into()
            ),
        ]
    );
}

#[tokio::test]
async fn search_requires_a_saved_set_and_continues_only_with_that_profiles_revision() {
    let db = test_support::postgres().await;
    let (api, upstream) = Upstream::start(&db.pool).await;
    let first = page("clip", 1, None);
    conflict(api.post("search", first.clone()).await, REQUIRED).await;
    conflict(
        api.post("test", json!({"provider":"searxng"})).await,
        REQUIRED,
    )
    .await;
    conflict(api.post("search", page("clip", 2, None)).await, CHANGED).await;
    assert_eq!(upstream.config_reads.load(Ordering::Relaxed), 0);
    save(&api, PROFILE, &["mwmbl", "duckduckgo"]).await;
    let initial = api.page(first.clone()).await;
    let rev = initial["searxng_revision"].as_str().unwrap();
    assert_eq!(initial["next_page"], 2);
    assert_eq!(initial["searxng_engines"], json!(["duckduckgo", "mwmbl"]));
    conflict(api.post("search", page("clip", 2, None)).await, CHANGED).await;
    save(&api, PROFILE, &["duckduckgo", "mwmbl"]).await;
    let next = page("clip", 2, Some(rev));
    let same = api.page(next.clone()).await;
    assert_eq!(same["searxng_revision"], rev);
    assert_eq!(same["searxng_engines"], initial["searxng_engines"]);
    save(&api, OTHER, &["duckduckgo", "mwmbl"]).await;
    let wrong_profile = api
        .request(Method::POST, "search", OTHER)
        .json(&next)
        .send()
        .await
        .unwrap();
    conflict(wrong_profile, CHANGED).await;
    api.choose_duckduckgo().await;
    conflict(api.post("search", next).await, CHANGED).await;
    let changed = api.page(first.clone()).await;
    assert_ne!(changed["searxng_revision"], rev);
    assert_eq!(changed["searxng_engines"], json!(["duckduckgo"]));
    let reads = upstream.config_reads.load(Ordering::Relaxed);
    save(&api, PROFILE, &[]).await;
    conflict(
        api.post(
            "search",
            page("clip", 2, changed["searxng_revision"].as_str()),
        )
        .await,
        CHANGED,
    )
    .await;
    conflict(api.post("search", first).await, REQUIRED).await;
    assert_eq!(upstream.config_reads.load(Ordering::Relaxed), reads);
    assert_eq!(choices(&api, PROFILE).await["selected"], json!([]));
    assert_eq!(
        choices(&api, OTHER).await["selected"],
        json!(["duckduckgo", "mwmbl"])
    );
    let searches: Vec<_> = upstream
        .searches()
        .into_iter()
        .map(|(_, page, engines)| (page, engines))
        .collect();
    assert_eq!(
        searches,
        [
            ("1".into(), "duckduckgo,mwmbl".into()),
            ("2".into(), "duckduckgo,mwmbl".into()),
            ("1".into(), "duckduckgo".into()),
        ]
    );
}

#[tokio::test]
async fn unusable_catalogs_keep_choices_visible_and_report_an_outage_without_searching() {
    let db = test_support::postgres().await;
    let (api, upstream) = Upstream::start(&db.pool).await;
    api.choose_duckduckgo().await;
    let initial = api.page(page("clip", 1, None)).await;
    let next = page("clip", 2, initial["searxng_revision"].as_str());
    let mut automatic = fixture_config();
    automatic["engines"][2]["enabled"] = json!(true);
    for (status, catalog) in [
        (StatusCode::SERVICE_UNAVAILABLE, json!({})),
        (StatusCode::OK, automatic),
        (
            StatusCode::OK,
            json!({"engines":[{"name":"duckduckgo","categories":["general"]}]}),
        ),
    ] {
        *upstream.config.lock().unwrap() = (status, catalog);
        assert_eq!(
            choices(&api, PROFILE).await,
            json!({"available":null,"selected":["duckduckgo"]})
        );
        assert_eq!(
            api.post("search", page("clip", 1, None)).await.status(),
            StatusCode::BAD_GATEWAY
        );
        assert_eq!(
            api.post("search", next.clone()).await.status(),
            StatusCode::BAD_GATEWAY
        );
        assert_eq!(api.test("searxng").await, StatusCode::BAD_GATEWAY);
        conflict(api.save_engines(PROFILE, &["mwmbl"]).await, REQUIRED).await;
    }
    *upstream.config.lock().unwrap() = (StatusCode::OK, json!({}));
    let reads = upstream.config_reads.load(Ordering::Relaxed);
    save(&api, PROFILE, &[]).await;
    assert_eq!(upstream.config_reads.load(Ordering::Relaxed), reads);
    assert_eq!(
        choices(&api, PROFILE).await,
        json!({"available":null,"selected":[]})
    );
    assert_eq!(upstream.searches().len(), 1);
}

#[tokio::test]
async fn a_removed_engine_stops_searches_and_tests_even_when_other_selected_engines_remain() {
    let db = test_support::postgres().await;
    let (api, upstream) = Upstream::start(&db.pool).await;
    save(&api, PROFILE, &["duckduckgo", "mwmbl"]).await;
    let initial = api.page(page("clip", 1, None)).await;
    let next = page("clip", 2, initial["searxng_revision"].as_str());
    *upstream.config.lock().unwrap() = (
        StatusCode::OK,
        json!({"engines":[{"name":"mwmbl","enabled":false,"categories":["general"]}]}),
    );
    assert_eq!(
        choices(&api, PROFILE).await,
        json!({"available":["mwmbl"],"selected":["duckduckgo","mwmbl"]}),
    );
    conflict(api.post("search", page("clip", 1, None)).await, MISSING).await;
    conflict(api.post("search", next).await, MISSING).await;
    conflict(
        api.post("test", json!({"provider":"searxng"})).await,
        MISSING,
    )
    .await;
    assert_eq!(upstream.searches().len(), 1);
}

#[tokio::test]
async fn a_partial_search_reports_only_exact_selected_engine_names_and_hides_upstream_errors() {
    let db = test_support::postgres().await;
    let (api, upstream) = Upstream::start(&db.pool).await;
    api.choose_duckduckgo().await;
    *upstream.search_reply.lock().unwrap() = Some(json!({
        "results":[{"title":"Clip","url":"https://printables.com/model/42"}],
        "unresponsive_engines":[
            ["duckduckgo","private upstream detail"],
            ["mwmbl","not selected"],
            ["duckduckgo","duplicate"],
            ["DUCKDUCKGO","wrong case"],
            [" duckduckgo","leading space"],
        ]
    }));
    let result = api.page(page("clip", 1, None)).await;
    assert_eq!(result["partial"], true);
    assert_eq!(result["searxng_engines"], json!(["duckduckgo"]));
    assert_eq!(result["failed_engines"], json!(["duckduckgo"]));
    assert!(!result.to_string().contains("private upstream detail")); // allow-text-assert: upstream engine errors are untrusted
}

#[tokio::test]
async fn a_saved_test_reports_partial_failures_with_one_search_for_the_full_set() {
    let db = test_support::postgres().await;
    let (api, upstream) = Upstream::start(&db.pool).await;
    save(&api, PROFILE, &["duckduckgo", "mwmbl"]).await;
    *upstream.search_reply.lock().unwrap() = Some(json!({
        "results":[{"title":"Example","url":"https://example.com/item"}],
        "unresponsive_engines":[
            ["duckduckgo","timeout"],
            ["mwmbl"],
            ["mwmbl",42],
            {"engine":"mwmbl"},
        ]
    }));
    let reply = api.post("test", json!({"provider":"searxng"})).await;
    assert_eq!(reply.status(), StatusCode::OK);
    assert_eq!(reply.headers()["Cache-Control"], "private, no-store");
    assert_eq!(
        reply.json::<Value>().await.unwrap(),
        json!({"partial":true,"failed_engines":["duckduckgo"]}),
    );
    assert_eq!(
        upstream.searches(),
        [(
            "example (site:example.com)".into(),
            "1".into(),
            "duckduckgo,mwmbl".into()
        ),]
    );
}

#[tokio::test]
async fn an_actual_searxng_search_failure_preserves_the_provider_status() {
    let db = test_support::postgres().await;
    let (api, upstream) = Upstream::start(&db.pool).await;
    api.choose_duckduckgo().await;
    for (query, status) in [
        ("outage", StatusCode::BAD_GATEWAY),
        ("limited", StatusCode::TOO_MANY_REQUESTS),
    ] {
        assert_eq!(
            api.post("search", page(query, 1, None)).await.status(),
            status
        );
    }
    assert_eq!(upstream.searches().len(), 2);
}
