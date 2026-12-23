//! Storing a purchase reviewed from its invoice (ADR 0026), against a disposable Postgres: every
//! spool the person kept is added with the order's details and its share of its line's total, in
//! the place chosen or On order, and a purchase that fails adds none.

use crate::support;

use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::service;

const JADE_WHITE: &str = "0f6c2f6e-0001-4000-8000-000000000002";
/// A color id the test catalog does not have.
const MISSING: &str = "0f6c2f6e-0001-4000-8000-0000000000ff";

const IMPORT: &str = "/api/filament/invoices/import";

/// Bambu Lab's order BL-20517: two refills of Basic Red sharing 51.97 USD, a gift of Jade White
/// whose line still names its usual price, and a spool its file named Ocean Blue that the person
/// will choose later.
fn purchase(arrival: Value) -> Value {
    let mut purchase = json!({
        "order": {
            "seller": "Bambu Lab",
            "order_number": "BL-20517",
            "bought_on": "2026-12-12",
            "currency": "USD",
        },
        "lines": [
            {
                "name": "PLA Basic · Red", "total": 51.97, "bought_as": "refill", "net_grams": 1000,
                "spools": [{ "color_id": BASIC_RED }, { "color_id": BASIC_RED }],
            },
            {
                "name": "PLA Basic · Jade White", "total": 19.99, "gift": true, "bought_as": "spool",
                "net_grams": 1000, "spools": [{ "color_id": JADE_WHITE }],
            },
            {
                "name": "PLA Matte · Ocean Blue", "total": 24, "net_grams": 500,
                "spools": [{ "candidates": [BASIC_RED] }],
            },
        ],
    });
    let fields = purchase.as_object_mut().expect("an object");
    fields.extend(arrival.as_object().expect("an object").clone());
    purchase
}

/// A shelf of one column and two rows, answering its code.
async fn shelf(service: &Service) -> String {
    let form = json!({ "name": "Shelf A", "kind": "shelf", "columns": 1, "rows": 2 });
    let (status, body) = service.post("/api/filament/places", form).await;
    assert_eq!(status, 201, "{body}");
    body["code"].as_str().expect("code").to_string()
}

fn codes(answer: &Value) -> Vec<String> {
    answer["spools"]
        .as_array()
        .expect("spools")
        .iter()
        .map(|spool| spool["code"].as_str().expect("code").to_string())
        .collect()
}

/// A printer's external holder, which the service adds when it first lists the places.
async fn holder(service: &Service) -> String {
    sqlx::query(
        "insert into printers (id, name, model) values (gen_random_uuid(), 'Voron', 'Voron 2.4')",
    )
    .execute(&service.machines_pool)
    .await
    .expect("printer");
    let places = service.get("/api/filament/places").await;
    places["places"]
        .as_array()
        .expect("places")
        .iter()
        .find(|place| place["kind"] == "external")
        .and_then(|place| place["code"].as_str())
        .expect("a holder")
        .to_string()
}

async fn spool(service: &Service, code: &str) -> Value {
    service.get(&format!("/api/filament/spools/{code}")).await
}

async fn spools_held(service: &Service) -> Value {
    service.get("/api/filament/spools").await["counts"].clone()
}

#[tokio::test]
async fn spools_that_arrived_are_added_to_the_place_with_the_order_details() {
    let service = service().await;
    let shelf = shelf(&service).await;
    let to = json!({ "to": { "place": shelf, "column": 1, "row": 2 } });

    let (status, answer) = service.post(IMPORT, purchase(to)).await;
    assert_eq!(status, 201, "{answer}");
    let codes = codes(&answer);
    assert_eq!(codes.len(), 4, "every spool kept: {answer}");

    let red = spool(&service, &codes[0]).await;
    assert_eq!(red["color"]["name"], "Red");
    assert_eq!(red["bought_as"], "refill");
    assert_eq!(red["price"], "25.99", "51.97 shared by two, half a cent up");
    assert_eq!(red["currency"], "USD");
    assert_eq!(red["seller"], "Bambu Lab");
    assert_eq!(red["order_number"], "BL-20517");
    assert_eq!(red["bought_on"], "2026-12-12");
    assert_eq!(red["notes"], Value::Null);
    assert_eq!(red["on_order"], false);
    assert_eq!(red["place"]["code"], shelf.as_str());
    assert_eq!(red["place"]["row"], 2);
    assert_eq!(red["home"]["code"], shelf.as_str(), "a shelf is its home");
    assert_eq!(spool(&service, &codes[1]).await["price"], "25.99");

    let gift = spool(&service, &codes[2]).await;
    assert_eq!(gift["color"]["name"], "Jade White");
    assert_eq!(gift["price"], "0.00", "a gift is free");
    assert_eq!(gift["notes"], "Gift");
    assert_eq!(gift["bought_as"], "spool");

    let chosen_later = spool(&service, &codes[3]).await;
    assert_eq!(chosen_later["to_choose"], "PLA Matte · Ocean Blue");
    assert_eq!(chosen_later["starting_grams"], 500.0);
    assert_eq!(
        chosen_later["bought_as"], "spool",
        "a spool unless the line says"
    );
    assert_eq!(chosen_later["price"], "24.00");
    assert_eq!(chosen_later["place"]["code"], shelf.as_str());
    let choices = service
        .get(&format!("/api/filament/spools/{}/choices", codes[3]))
        .await;
    assert_eq!(choices["candidates"][0]["id"], BASIC_RED, "{choices}");

    assert_eq!(spools_held(&service).await["spools"], 4);
}

#[tokio::test]
async fn arrived_spools_default_to_holding_even_with_a_shelf_available() {
    let service = service().await;
    shelf(&service).await;
    let (status, answer) = service
        .post(IMPORT, purchase(json!({ "to": { "place": null } })))
        .await;
    assert_eq!(status, 201, "{answer}");
    let places = service.get("/api/filament/places").await;
    let holding = places["not_placed"].as_array().expect("Holding");
    for code in codes(&answer) {
        assert!(holding.iter().any(|chip| chip["code"] == code), "{places}");
    }
    let counts = spools_held(&service).await;
    assert_eq!(counts["spools"], 4);
    assert_eq!(counts["on_order"], 0);
}

#[tokio::test]
async fn spools_not_arrived_are_added_on_order() {
    let service = service().await;

    let (status, answer) = service
        .post(IMPORT, purchase(json!({ "on_order": true })))
        .await;
    assert_eq!(status, 201, "{answer}");

    let on_order = service.get("/api/filament/spools/on-order").await;
    assert_eq!(codes(&on_order), codes(&answer));
    let red = spool(&service, &codes(&answer)[0]).await;
    assert_eq!(red["on_order"], true);
    assert_eq!(red["place"], Value::Null);
    assert_eq!(red["price"], "25.99");
    let counts = spools_held(&service).await;
    assert_eq!(counts["spools"], 0, "none in stock: {counts}");
    assert_eq!(counts["on_order"], 4);
}

#[tokio::test]
async fn a_purchase_without_a_currency_is_added_without_prices() {
    let service = service().await;
    let mut form = purchase(json!({ "on_order": true }));
    form["order"]["currency"] = Value::Null;
    form["order"]["order_number"] = Value::Null;

    let (status, answer) = service.post(IMPORT, form).await;
    assert_eq!(status, 201, "{answer}");

    let gift = spool(&service, &codes(&answer)[2]).await;
    assert_eq!(gift["price"], Value::Null);
    assert_eq!(gift["currency"], Value::Null);
    assert_eq!(gift["order_number"], Value::Null);
    assert_eq!(gift["notes"], "Gift", "still a gift");
}

#[tokio::test]
async fn a_purchase_that_fails_adds_no_spool() {
    let service = service().await;
    let shelf = shelf(&service).await;
    let mut missing = purchase(json!({ "on_order": true }));
    missing["lines"][2]["spools"] = json!([{ "color_id": MISSING }]);
    // The spools are inserted before the move finds the place has no third row.
    let past_the_shelf = purchase(json!({ "to": { "place": shelf, "column": 1, "row": 3 } }));

    for form in [missing, past_the_shelf] {
        let (status, body) = service.post(IMPORT, form).await;
        assert_eq!(status, 422, "{body}");
        let counts = spools_held(&service).await;
        assert_eq!(counts["spools"], 0, "{body}");
        assert_eq!(counts["on_order"], 0, "{body}");
    }
}

#[tokio::test]
async fn a_purchase_that_breaks_a_rule_is_refused_in_words() {
    let service = service().await;
    let shelf = shelf(&service).await;
    let mut empty = purchase(json!({ "on_order": true }));
    empty["lines"] = json!([]);
    let mut below_zero = purchase(json!({ "on_order": true }));
    // Shared by three, -0.01 would round to free spools.
    below_zero["lines"][0]["total"] = json!(-0.01);
    below_zero["lines"][0]["spools"] = json!(vec![json!({ "color_id": BASIC_RED }); 3]);
    let mut too_many = purchase(json!({ "on_order": true }));
    too_many["lines"][1]["spools"] = json!(vec![json!({ "color_id": JADE_WHITE }); 198]);
    let mut most = too_many.clone();
    most["lines"][1]["spools"] = json!(vec![json!({ "color_id": JADE_WHITE }); 197]);
    let cases = [
        (empty, "Choose at least one spool to import."),
        (
            purchase(json!({ "on_order": true, "to": { "place": shelf } })),
            "Spools on order have no place until they are received.",
        ),
        (purchase(json!({})), "Choose a place to put them in."),
        (
            purchase(json!({ "to": { "place": null, "row": 1 } })),
            "Only a shelf or a cabinet has columns and rows.",
        ),
        (
            purchase(json!({ "to": { "place": shelf, "position": 1 } })),
            "Only one spool can take an AMS position.",
        ),
        (below_zero, "The price cannot be below 0."),
        (too_many, "Import at most 200 spools at once."),
    ];

    for (form, error) in cases {
        let (status, body) = service.post(IMPORT, form).await;
        assert_eq!(status, 422, "{body}");
        assert_eq!(body["error"], error);
    }
    assert_eq!(spools_held(&service).await["spools"], 0);
    let (status, body) = service.post(IMPORT, most).await;
    assert_eq!(status, 201, "200 spools: {body}");
    assert_eq!(codes(&body).len(), 200);
}

#[tokio::test]
async fn an_external_holder_takes_one_spool() {
    let service = service().await;
    let holder = holder(&service).await;
    let mut one = purchase(json!({ "to": { "place": holder } }));
    one["lines"] = json!([one["lines"][1].clone()]);

    let (status, body) = service
        .post(IMPORT, purchase(json!({ "to": { "place": holder } })))
        .await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(
        body["error"],
        "An external holder takes one spool. Choose a shelf or cabinet for several."
    );
    assert_eq!(spools_held(&service).await["spools"], 0);

    let (status, body) = service.post(IMPORT, one).await;
    assert_eq!(status, 201, "{body}");
    let gift = spool(&service, &codes(&body)[0]).await;
    assert_eq!(gift["place"]["code"], holder.as_str());
}
