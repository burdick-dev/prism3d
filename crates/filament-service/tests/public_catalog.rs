//! The published catalog through the public API (#123 step 6, ADR 0021): only a client with a live
//! token and `catalog:read` reads it, each answer is in the contract's shape and the units the
//! client asks for, a long search pages with a cursor, and a wrong request is told what is wrong.

// The public catalog tests need only part of the shared service helper.
#[allow(dead_code)]
mod support;

use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::public;
use support::public::PREFIX;
use support::service;

const SEARCH: &str = "/catalog/filaments";
const FILAMENT: &str = "/catalog/filaments/{filament_id}";
const COLOR: &str = "/catalog/colors/{color_id}";

#[tokio::test]
async fn only_a_live_token_with_catalog_read_reads_the_catalog() {
    let service = service().await;
    let reader = public::client(&service, &["catalog:read"]).await;
    let other = public::client(&service, &["spools:read"]).await;

    let (status, problem) = public::get(&service, None, SEARCH, SEARCH).await;
    assert_eq!(status, 401);
    assert_eq!(problem["type"], "urn:prism3d:problem:unauthorized");
    let response = reqwest::Client::new()
        .get(service.url(&format!("{PREFIX}{SEARCH}")))
        .send()
        .await
        .expect("request");
    let challenge = response
        .headers()
        .get("www-authenticate")
        .expect("a challenge");
    assert!(
        challenge.to_str().expect("text").starts_with("Bearer"),
        "{challenge:?}"
    );

    let in_address = format!("{SEARCH}?access_token={}", reader.token);
    let (status, problem) = public::get(&service, None, SEARCH, &in_address).await;
    assert_eq!(status, 401, "a token in the address is refused: {problem}");
    let (status, _) = public::get(&service, Some("not-a-token"), SEARCH, SEARCH).await;
    assert_eq!(status, 401);

    let (status, problem) = public::get(&service, Some(&other.token), SEARCH, SEARCH).await;
    assert_eq!(status, 403);
    assert_eq!(problem["type"], "urn:prism3d:problem:scope");
    assert!(
        problem["detail"]
            .as_str()
            .expect("detail")
            .contains("catalog:read"),
        "{problem}"
    );

    let (status, _) = public::get(&service, Some(&reader.token), SEARCH, SEARCH).await;
    assert_eq!(status, 200);
    sqlx::query("update api_tokens set expires_at = now() - interval '1 second'")
        .execute(&service.pool)
        .await
        .expect("expire");
    let (status, _) = public::get(&service, Some(&reader.token), SEARCH, SEARCH).await;
    assert_eq!(status, 401, "an expired token is refused");

    let fresh = public::client(&service, &["catalog:read"]).await;
    public::revoke(&service, &fresh).await;
    let (status, _) = public::get(&service, Some(&fresh.token), SEARCH, SEARCH).await;
    assert_eq!(status, 401, "a revoked client's token is refused");
}

#[tokio::test]
async fn a_search_pages_through_every_filament_with_a_cursor() {
    let service = service().await;
    let reader = public::client(&service, &["catalog:read"]).await;
    let token = Some(reader.token.as_str());

    let mut seen = Vec::new();
    let mut path = format!("{SEARCH}?limit=2");
    loop {
        let (status, page) = public::get(&service, token, SEARCH, &path).await;
        assert_eq!(status, 200, "{page}");
        let items = page["items"].as_array().expect("items");
        assert!(items.len() <= 2);
        seen.extend(
            items
                .iter()
                .map(|item| item["id"].as_str().expect("id").to_string()),
        );
        match page["next"].as_str() {
            Some(cursor) => path = format!("{SEARCH}?limit=2&cursor={cursor}"),
            None => break,
        }
    }
    let total = service.get("/api/filament/catalog").await["filament_count"].clone();
    assert_eq!(json!(seen.len()), total, "{seen:?}");
    let mut unique = seen.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), seen.len(), "no filament twice: {seen:?}");

    let (_, found) = public::get(
        &service,
        token,
        SEARCH,
        &format!("{SEARCH}?q=bambu&color_family=purple"),
    )
    .await;
    let ids: Vec<&str> = found["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|i| i["id"].as_str().expect("id"))
        .collect();
    assert!(ids.contains(&"bambu-pla-silk"), "{ids:?}");
    assert!(!ids.contains(&"prusa-petg"), "{ids:?}");

    service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let (_, stocked) = public::get(&service, token, SEARCH, &format!("{SEARCH}?owned=true")).await;
    let ids: Vec<&str> = stocked["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["id"].as_str().expect("id"))
        .collect();
    assert_eq!(ids, ["bambu-pla-basic"], "only what is in stock");
}

#[tokio::test]
async fn a_filament_and_a_color_answer_in_the_units_asked_with_what_is_in_stock() {
    let service = service().await;
    let reader = public::client(&service, &["catalog:read"]).await;
    let token = Some(reader.token.as_str());
    service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let app = service
        .get("/api/filament/catalog/filaments/bambu-pla-basic")
        .await;
    let app = &app["filament"];

    let (status, filament) = public::get(
        &service,
        token,
        FILAMENT,
        "/catalog/filaments/bambu-pla-basic",
    )
    .await;
    assert_eq!(status, 200, "{filament}");
    assert_eq!(filament["name"], app["name"]);
    assert_eq!(filament["owned"], 1);
    let red = filament["colors"]
        .as_array()
        .expect("colors")
        .iter()
        .find(|c| c["id"] == BASIC_RED)
        .expect("red");
    assert_eq!(red["owned"], 1);
    assert_eq!(
        filament["drying"]["duration"],
        json!({ "value": 480.0, "unit": "min" })
    );
    assert_eq!(filament["diameters"][0]["unit"], "mm");

    let path = "/catalog/filaments/bambu-pla-basic?units=temperature:F,duration:h,length:m";
    let (status, converted) = public::get(&service, token, FILAMENT, path).await;
    assert_eq!(status, 200, "{converted}");
    assert_eq!(
        converted["drying"]["duration"],
        json!({ "value": 8.0, "unit": "h" })
    );
    if let Some(celsius) = app["drying"]["temperature"].as_f64() {
        let fahrenheit = celsius * 9.0 / 5.0 + 32.0;
        assert_eq!(
            converted["drying"]["temperature"],
            json!({ "value": fahrenheit, "unit": "F" })
        );
    }
    let millimeters = filament["diameters"][0]["value"]
        .as_f64()
        .expect("diameter");
    assert_eq!(
        converted["diameters"][0]["value"],
        json!(millimeters / 1000.0)
    );

    let (status, color) = public::get(
        &service,
        token,
        COLOR,
        &format!("/catalog/colors/{BASIC_RED}"),
    )
    .await;
    assert_eq!(status, 200, "{color}");
    assert_eq!(color["name"], "Red");
    assert_eq!(color["owned"], 1);
    assert_eq!(color["filament"]["id"], "bambu-pla-basic");
    assert_eq!(
        color["transmission_distance"],
        json!({ "value": 1.6, "unit": "mm" })
    );
}

#[tokio::test]
async fn a_wrong_request_names_each_thing_wrong_and_a_missing_one_is_not_found() {
    let service = service().await;
    let reader = public::client(&service, &["catalog:read"]).await;
    let token = Some(reader.token.as_str());

    let path = format!(
        "{SEARCH}?limit=0&cursor=nonsense&units=weight:stone&color_family=teal&owned=maybe"
    );
    let (status, problem) = public::get(&service, token, SEARCH, &path).await;
    assert_eq!(status, 422, "{problem}");
    assert_eq!(problem["type"], "urn:prism3d:problem:invalid");
    let mut pointers: Vec<&str> = problem["errors"]
        .as_array()
        .expect("errors")
        .iter()
        .map(|e| e["pointer"].as_str().expect("pointer"))
        .collect();
    pointers.sort_unstable();
    assert_eq!(
        pointers,
        [
            "#/color_family",
            "#/cursor",
            "#/limit",
            "#/owned",
            "#/units"
        ]
    );

    let (status, problem) = public::get(
        &service,
        token,
        FILAMENT,
        "/catalog/filaments/unknown?units=length:in",
    )
    .await;
    assert_eq!(status, 422, "{problem}");
    let (status, problem) =
        public::get(&service, token, FILAMENT, "/catalog/filaments/unknown").await;
    assert_eq!(status, 404, "{problem}");
    assert_eq!(problem["type"], "urn:prism3d:problem:not-found");
    let (status, _) = public::get(&service, token, COLOR, "/catalog/colors/unknown").await;
    assert_eq!(status, 404);

    let client = reqwest::Client::new();
    for (method, path) in [
        (reqwest::Method::GET, "/nowhere"),
        (reqwest::Method::POST, SEARCH),
        (
            reqwest::Method::DELETE,
            "/catalog/filaments/bambu-pla-basic",
        ),
    ] {
        let response = client
            .request(method.clone(), service.url(&format!("{PREFIX}{path}")))
            .bearer_auth(&reader.token)
            .send()
            .await
            .expect("request");
        assert_eq!(response.status().as_u16(), 404, "{method} {path}");
        let problem: Value = response.json().await.expect("a problem");
        assert_eq!(
            problem["type"], "urn:prism3d:problem:not-found",
            "{method} {path}"
        );
    }
}

#[test]
fn the_contract_checker_passes_the_documents_own_examples_and_fails_a_broken_answer() {
    let examples = |name: &str| support::contract::example(name);
    support::contract::check(
        "get",
        FILAMENT,
        200,
        "application/json",
        &examples("CatalogFilament"),
    );
    support::contract::check(
        "get",
        COLOR,
        200,
        "application/json",
        &examples("CatalogColor"),
    );
    support::contract::check(
        "get",
        SEARCH,
        401,
        "application/problem+json",
        &examples("Unauthorized"),
    );

    let mut broken = examples("CatalogColor");
    broken.as_object_mut().expect("an object").remove("owned");
    let refused = std::panic::catch_unwind(|| {
        support::contract::check("get", COLOR, 200, "application/json", &broken);
    });
    assert!(
        refused.is_err(),
        "an answer without a required property fails"
    );
    let refused = std::panic::catch_unwind(|| {
        support::contract::check("get", COLOR, 418, "application/json", &json!({}));
    });
    assert!(
        refused.is_err(),
        "a status the contract does not list fails"
    );
}
