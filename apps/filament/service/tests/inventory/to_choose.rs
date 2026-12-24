//! Spools whose filament is still to be chosen (ADR 0026): one is
//! added with the name the seller gave it and its likely colors, is listed and named by that name,
//! and takes the catalog's values when the person chooses its filament, keeping the rest.

use crate::support;

use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::service;

/// Another source's id for Basic Red, which the test catalog keeps as an alias.
const RED_ALIAS: &str = "7a1d0c2e-0002-4000-8000-000000000001";

/// A color id the test catalog does not have.
const MISSING: &str = "0f6c2f6e-0001-4000-8000-0000000000ff";

/// Ocean Blue, sold by Bambu Lab for 24 USD, whose likely colors are `candidates`.
fn ocean_blue(candidates: Value) -> Value {
    json!({
        "to_choose": { "name": "  Ocean Blue ", "candidates": candidates },
        "starting_weight_grams": 1000,
        "bought_as": "spool",
        "price": 24, "currency": "USD", "seller": "Bambu Lab", "order_number": "BL-10482",
    })
}

#[tokio::test]
async fn a_spool_to_be_chosen_is_listed_by_the_name_it_was_sold_as() {
    let service = service().await;
    let code = service
        .add(ocean_blue(json!([MISSING, RED_ALIAS, BASIC_RED])))
        .await;
    service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;

    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(spool["to_choose"], "Ocean Blue");
    assert_eq!(spool["color"], Value::Null);
    assert_eq!(spool["filament"], Value::Null);
    assert_eq!(spool["custom"], false, "it is not a custom spool");
    assert_eq!(spool["starting_grams"], 1000.0);

    let shelf = service.get("/api/filament/spools").await;
    let [linked, group] = shelf["groups"].as_array().expect("groups").as_slice() else {
        panic!("two groups: {shelf}");
    };
    assert_eq!(linked["filament"]["name"], "PLA Basic");
    assert_eq!(linked["to_choose"], false);
    assert_eq!(group["filament"], Value::Null);
    assert_eq!(
        group["to_choose"], true,
        "its own group, after the filaments"
    );
    assert_eq!(group["spools"][0]["to_choose"], "Ocean Blue");
    assert_eq!(shelf["counts"]["spools"], 2);

    let choices = service
        .get(&format!("/api/filament/spools/{code}/choices"))
        .await;
    assert_eq!(choices["name"], "Ocean Blue");
    let ids: Vec<_> = choices["candidates"]
        .as_array()
        .expect("candidates")
        .iter()
        .map(|color| color["id"].clone())
        .collect();
    assert_eq!(
        ids,
        [json!(BASIC_RED)],
        "a color the catalog lacks is left out, and an alias names its color, listed once"
    );
    assert_eq!(choices["candidates"][0]["color"], "Red");
    let credit = service.get("/api/filament/catalog").await["attribution"].clone();
    assert!(credit.is_string(), "{credit}");
    assert_eq!(choices["attribution"], credit, "the catalog's credit");
}

#[tokio::test]
async fn choosing_its_filament_links_it_and_keeps_its_purchase() {
    let service = service().await;
    let code = service.add(ocean_blue(json!([BASIC_RED]))).await;

    let (status, body) = service
        .post(
            "/api/filament/spools/link",
            json!({ "color_id": BASIC_RED, "spools": [code] }),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let spool = &body["spools"][0];
    assert_eq!(spool["code"], code.as_str(), "it keeps its code");
    assert_eq!(spool["to_choose"], Value::Null);
    assert_eq!(spool["color"]["name"], "Red");
    assert_eq!(spool["filament"]["name"], "PLA Basic");
    assert_eq!(spool["custom"], false);
    assert_eq!(spool["price"], "24.00");
    assert_eq!(spool["seller"], "Bambu Lab");
    assert_eq!(spool["order_number"], "BL-10482");
    let linked = spool["history"]
        .as_array()
        .expect("history")
        .iter()
        .find(|event| event["kind"] == "linked")
        .expect("linked");
    assert_eq!(linked["detail"]["chosen"], true);

    let (status, body) = service
        .send(
            reqwest::Method::GET,
            &format!("/api/filament/spools/{code}/choices"),
            None,
        )
        .await;
    assert_eq!(status, 409, "{body}");
    let (status, _) = service
        .post(
            "/api/filament/spools/link",
            json!({ "color_id": BASIC_RED, "spools": [code] }),
        )
        .await;
    assert_eq!(status, 409, "it is linked once");
}

#[tokio::test]
async fn a_spool_to_be_chosen_needs_a_name_and_few_candidates_and_nothing_else() {
    let service = service().await;
    let message = "A filament to be chosen needs the name it was sold as, and at most 20 likely \
                   matches.";
    let mut blank = ocean_blue(json!([]));
    blank["to_choose"]["name"] = json!("  ");
    let many = ocean_blue(json!(vec![BASIC_RED; 21]));
    for form in [blank, many] {
        let (status, body) = service.post("/api/filament/spools", form).await;
        assert_eq!(status, 422, "{body}");
        assert_eq!(body["error"], message);
    }
    let mut with_color = ocean_blue(json!([]));
    with_color["color_id"] = json!(BASIC_RED);
    let mut like = ocean_blue(json!([]));
    like["like"] = json!("AAAA");
    for form in [with_color, like] {
        let (status, body) = service.post("/api/filament/spools", form).await;
        assert_eq!(status, 422, "{body}");
        assert_eq!(
            body["error"],
            "Choose a color from the catalog, or add a custom spool."
        );
    }
    let (status, _) = service
        .send(
            reqwest::Method::GET,
            "/api/filament/spools/ZZZZ/choices",
            None,
        )
        .await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn a_spool_to_be_chosen_has_no_values_to_edit_and_is_never_suggested_a_link() {
    let service = service().await;
    let code = service.add(ocean_blue(json!([BASIC_RED]))).await;
    let (status, _) = service
        .send(
            reqwest::Method::GET,
            &format!("/api/filament/spools/{code}/details"),
            None,
        )
        .await;
    assert_ne!(status, 200);
    let suggestions = service.get("/api/filament/spools/links").await;
    assert_eq!(suggestions, json!([]));
}

#[tokio::test]
async fn the_database_keeps_a_spool_to_be_chosen_named_and_unlinked() {
    let service = service().await;
    let code = service.add(ocean_blue(json!([BASIC_RED]))).await;
    for sql in [
        "update spools set to_choose = '{}' where code = $1",
        "update spools set to_choose = '{\"name\": \" \"}' where code = $1",
        "update spools set to_choose = '{\"name\": 7}' where code = $1",
        "update spools set details = '{}' where code = $1",
    ] {
        assert!(
            crate::owner_sql!(&service.pool, sqlx::query(sql).bind(&code), execute).is_err(),
            "refused: {sql}"
        );
    }
    assert!(
        crate::owner_sql!(
            &service.pool,
            sqlx::query("update spools set catalog_id = $2 where code = $1")
                .bind(&code)
                .bind(BASIC_RED.parse::<uuid::Uuid>().unwrap()),
            execute
        )
        .is_err(),
        "a spool to be chosen cannot have a catalog link"
    );
}
