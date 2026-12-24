//! Spools on order (ADR 0026), against a disposable Postgres: a spool bought but not yet arrived
//! is listed on its own and nowhere in stock, takes no move, weighing, use or drying, and joins
//! stock when it is received into a place, alone or with others from the order.

use crate::support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::public;
use support::service;
use support::spoolman;

/// A 1000 g spool of Basic Red from order BL-10482, on order.
fn on_order() -> Value {
    json!({
        "color_id": BASIC_RED,
        "starting_weight_grams": 1000,
        "bought_as": "spool",
        "seller": "Bambu Lab",
        "order_number": "BL-10482",
        "bought_on": "2026-12-18",
        "on_order": true,
    })
}

/// A shelf of one column and two rows, answering its code.
async fn shelf(service: &Service) -> String {
    let form = json!({ "name": "Shelf A", "kind": "shelf", "columns": 1, "rows": 2 });
    let (status, body) = service.post("/api/filament/places", form).await;
    assert_eq!(status, 201, "{body}");
    body["code"].as_str().expect("code").to_string()
}

async fn receive(service: &Service, spools: &[&str], to: Value) -> (u16, Value) {
    let body = json!({ "spools": spools, "to": to });
    service.post("/api/filament/spools/receive", body).await
}

fn codes(list: &Value) -> Vec<&str> {
    list["spools"]
        .as_array()
        .expect("spools")
        .iter()
        .map(|spool| spool["code"].as_str().expect("code"))
        .collect()
}

#[tokio::test]
async fn standalone_receives_and_labels_stock_without_exposing_the_order_or_tag_to_guests() {
    let service = support::standalone().await;
    let color = format!("/api/filament/catalog/colors/{BASIC_RED}");
    let code = service.add(on_order()).await;
    let ordered = service.get("/api/filament/spools/on-order").await;
    assert_eq!(codes(&ordered), [code.as_str()]);
    assert_eq!(service.get(&color).await["owned"], 0);

    let home = shelf(&service).await;
    let (status, body) = receive(&service, &[&code], json!({ "place": home, "row": 2 })).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(service.get(&color).await["owned"], 1);
    let label = service
        .fetch(&format!(
            "/api/filament/labels/spools/{code}.png?slot4=home"
        ))
        .await;
    assert_eq!(label.status(), 200);
    assert_eq!(
        crate::labels::scan(&label.bytes().await.unwrap()),
        format!("https://prism3d.example/filament/s/{code}")
    );

    let path = format!("/api/filament/spools/{code}");
    let tags = format!("{path}/tags");
    let tag = json!({ "value": "04:A2:5B:7C:91:3E:80" });
    let guest = reqwest::Client::new();
    let denied = guest
        .post(service.url(&tags))
        .json(&tag)
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), 403);
    let (status, body) = service.post(&tags, tag.clone()).await;
    assert_eq!(status, 200, "{body}");
    let spool = service.get(&path).await;
    assert_eq!(spool["order_number"], "BL-10482");
    assert_eq!(spool["tags"][0]["kind"], "nfc");
    assert_eq!(spool["tags"][0]["value"], tag["value"]);
    assert_eq!(
        support::kinds(&spool),
        ["added", "received", "moved", "tag_added"]
    );

    let response = guest.get(service.url(&path)).send().await.unwrap();
    assert_eq!(response.status(), 200);
    let visible = response.json::<Value>().await.unwrap();
    assert_eq!(visible["code"], code);
    assert_eq!(visible["place"]["code"], home);
    assert!(visible["order_number"].is_null());
    assert!(visible["seller"].is_null());
    assert_eq!(visible["tags"], json!([]));
    assert_eq!(support::kinds(&visible), ["added", "received", "moved"]);
    assert_eq!(visible["history"][2]["detail"], json!({}));
}

#[tokio::test]
async fn a_spool_on_order_is_listed_on_its_own_and_counts_in_no_stock() {
    let service = service().await;
    let code = service.add(on_order()).await;
    let owned = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;

    let list = service.get("/api/filament/spools/on-order").await;
    assert_eq!(codes(&list), [code.as_str()]);
    let listed = &list["spools"][0];
    assert_eq!(listed["filament"]["name"], "PLA Basic");
    assert_eq!(listed["color"]["name"], "Red");
    assert_eq!(listed["order_number"], "BL-10482");
    assert_eq!(listed["bought_on"], "2026-12-18");

    let shelf = service.get("/api/filament/spools").await;
    assert_eq!(shelf["counts"]["spools"], 1, "only the spool in stock");
    assert_eq!(shelf["counts"]["on_order"], 1);
    assert_eq!(codes(&shelf["groups"][0]), [owned.as_str()]);
    let places = service.get("/api/filament/places").await;
    assert_eq!(
        places["not_placed"].as_array().map(Vec::len),
        Some(1),
        "it is not a spool waiting for a place: {places}"
    );
    let color = service
        .get(&format!("/api/filament/catalog/colors/{BASIC_RED}"))
        .await;
    assert_eq!(color["owned"], 1, "a spool on order is not owned yet");

    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(spool["on_order"], true);
    assert_eq!(spool["place"], Value::Null);
}

#[tokio::test]
async fn a_spool_on_order_is_added_with_no_place_tag_or_use() {
    let service = service().await;
    let place = shelf(&service).await;
    for (field, value) in [
        ("place", json!(place)),
        ("nfc_tag", json!("04A2B3C4D5E6F7")),
        ("remaining_weight_grams", json!(600)),
    ] {
        let mut form = on_order();
        form[field] = value;
        let (status, body) = service.post("/api/filament/spools", form).await;
        assert_eq!(status, 422, "{field}: {body}");
        assert_eq!(
            body["error"], "A spool on order has no place, tag or use until it is received.",
            "{field}"
        );
    }
}

#[tokio::test]
async fn a_spool_on_order_takes_no_change_that_needs_it_in_hand() {
    let service = service().await;
    let code = service.add(on_order()).await;
    let place = shelf(&service).await;
    let path = |action: &str| format!("/api/filament/spools/{code}/{action}");
    for (method, action, body) in [
        (Method::PUT, "place", json!({ "place": place })),
        (Method::POST, "weight", json!({ "remaining_grams": 500 })),
        (Method::POST, "used-up", json!({})),
        (Method::POST, "tags", json!({ "value": "04A2B3C4D5E6F7" })),
        (Method::POST, "return", json!({})),
    ] {
        let (status, body) = service.send(method, &path(action), Some(body)).await;
        assert_eq!(status, 409, "{action}: {body}");
        assert_eq!(
            body["error"], "This spool is on order. Receive it first.",
            "{action}"
        );
    }

    let dryer = json!({ "name": "Sunlu S4", "kind": "dryer" });
    let (_, dryer) = service.post("/api/filament/places", dryer).await;
    let run = json!({
        "place": dryer["code"], "spools": [code], "temperature_celsius": 50, "hours": 8,
        "started_at": "2026-12-08T14:00:00Z",
    });
    let (status, body) = service.post("/api/filament/drying", run).await;
    assert_eq!(status, 409, "{body}");
    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(spool["drying"], json!([]), "no run was recorded: {spool}");

    let owned = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let replaced = format!("/api/filament/spools/{owned}?replacement={code}");
    let (status, body) = service.send(Method::DELETE, &replaced, None).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(
        body["error"],
        "The replacement is on order. Choose a spool you have."
    );
}

#[tokio::test]
async fn receiving_puts_the_spools_in_a_place_and_into_stock() {
    let service = service().await;
    let first = service.add(on_order()).await;
    let second = service.add(on_order()).await;
    let third = service.add(on_order()).await;
    let place = shelf(&service).await;

    let to = json!({ "place": place.to_lowercase(), "row": 2 });
    let (status, body) = receive(&service, &[&second.to_lowercase(), &first], to).await;
    assert_eq!(status, 200, "{body}");
    let mut both = [first.clone(), second.clone()];
    both.sort();
    assert_eq!(body["received"], json!(both));

    let spool = service.get(&format!("/api/filament/spools/{first}")).await;
    assert_eq!(spool["on_order"], false);
    assert_eq!(spool["place"]["code"], place);
    assert_eq!(spool["place"]["row"], 2);
    assert_eq!(spool["home"]["code"], place, "the shelf is its home");
    let list = service.get("/api/filament/spools/on-order").await;
    assert_eq!(
        codes(&list),
        [third.as_str()],
        "the rest of the order waits"
    );
    let shelf = service.get("/api/filament/spools").await;
    assert_eq!(shelf["counts"]["spools"], 2);
    assert_eq!(shelf["counts"]["on_order"], 1);

    let path = format!("/api/filament/spools/{first}/weight");
    let (status, body) = service.post(&path, json!({ "remaining_grams": 900 })).await;
    assert_eq!(status, 200, "a received spool is in hand: {body}");

    let (status, body) = receive(&service, &[&first], json!({ "place": place })).await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(
        body["error"],
        format!("Spool {first} is not on order. It was received already.")
    );
}

#[tokio::test]
async fn receiving_into_holding_needs_no_shelf() {
    let service = service().await;
    let first = service.add(on_order()).await;
    let second = service.add(on_order()).await;
    let (status, body) = receive(&service, &[&first], json!({ "place": null })).await;
    assert_eq!(status, 200, "{body}");
    let places = service.get("/api/filament/places").await;
    assert_eq!(places["not_placed"][0]["code"], first);
    assert_eq!(places["not_placed"].as_array().map(Vec::len), Some(1));

    let (status, _) = service
        .post(
            "/api/filament/spools/receive",
            json!({ "spools": [second] }),
        )
        .await;
    assert_eq!(status, 422);
    let shelf = service.get("/api/filament/spools").await;
    assert_eq!(shelf["counts"]["on_order"], 1);
    assert_eq!(shelf["counts"]["spools"], 1);
    assert_eq!(places["places"], json!([]));
}

#[tokio::test]
async fn receiving_needs_spools_and_gives_only_one_spool_a_position() {
    let service = service().await;
    let first = service.add(on_order()).await;
    let second = service.add(on_order()).await;
    let place = shelf(&service).await;
    let many: Vec<String> = (0..101).map(|_| first.clone()).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();

    for (spools, to, detail) in [
        (
            vec![],
            json!({ "place": place }),
            "Choose the spools that arrived.",
        ),
        (
            many,
            json!({ "place": place }),
            "Receive at most 100 spools at once.",
        ),
        (
            vec![first.as_str()],
            json!({ "place": null, "position": 1 }),
            "Only an AMS has positions.",
        ),
        (
            vec![first.as_str(), second.as_str()],
            json!({ "place": place, "position": 1 }),
            "Only one spool can take an AMS position.",
        ),
        (
            vec![first.as_str()],
            json!({ "place": "ZZZ" }),
            "No place has that code.",
        ),
    ] {
        let (status, body) = receive(&service, &spools, to).await;
        assert_eq!(status, 422, "{body}");
        assert_eq!(body["error"], detail);
    }
    let (status, _) = receive(&service, &["ZZZZZ"], json!({ "place": place })).await;
    assert_eq!(status, 404);

    let list = service.get("/api/filament/spools/on-order").await;
    assert_eq!(codes(&list).len(), 2, "nothing was received");
}

#[tokio::test]
async fn the_public_api_shows_a_spool_on_order_and_refuses_to_move_it() {
    let service = service().await;
    let code = service.add(on_order()).await;
    let owned = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let place = shelf(&service).await;
    let client = public::client(&service, &["spools:read", "places:write"]).await;
    let token = Some(client.token.as_str());

    let spool = spoolman::public_spool(&service, &code).await;
    assert_eq!(spool["state"], "on_order");
    let path = "/spools?state=on_order";
    let (status, list) = public::get(&service, token, "/spools", path).await;
    assert_eq!(status, 200, "{list}");
    assert_eq!(codes(&json!({ "spools": list["items"] })), [code.as_str()]);
    let (_, list) = public::get(&service, token, "/spools", "/spools?state=in_stock").await;
    assert_eq!(codes(&json!({ "spools": list["items"] })), [owned.as_str()]);

    let template = "/spools/{code}/move";
    let moving = format!("/spools/{code}/move");
    let body = Some((json!({ "place": { "code": place } }), true));
    let (status, problem) = public::send(
        &service,
        &client.token,
        Method::POST,
        (template, &moving),
        body,
    )
    .await;
    assert_eq!(status, 409, "{problem}");
}

#[tokio::test]
async fn spoolman_clients_see_a_spool_only_once_it_is_received() {
    let service = spoolman::listed().await;
    let code = service.add(on_order()).await;
    let number = spoolman::number(&service, &code).await;

    let (status, spools) = spoolman::get(&service, "/spool").await;
    assert_eq!(status, 200, "{spools}");
    assert_eq!(spools, json!([]));
    let (status, _) = spoolman::get(&service, &format!("/spool/{number}")).await;
    assert_eq!(status, 404);
    let (_, filaments) = spoolman::get(&service, "/filament").await;
    assert_eq!(filaments, json!([]), "no spool shows a filament yet");

    let place = shelf(&service).await;
    let (status, body) = receive(&service, &[&code], json!({ "place": place })).await;
    assert_eq!(status, 200, "{body}");
    let (status, spool) = spoolman::get(&service, &format!("/spool/{number}")).await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["id"], number);
}

#[tokio::test]
async fn several_spools_are_not_received_into_one_external_holder() {
    let service = service().await;
    sqlx::query(
        "insert into printers (id, name, model) values (gen_random_uuid(), 'Voron', 'Voron 2.4')",
    )
    .execute(&service.machines_pool)
    .await
    .expect("printer");
    let places = service.get("/api/filament/places").await;
    let holder = places["places"][0]["code"]
        .as_str()
        .expect("the holder")
        .to_string();
    let first = service.add(on_order()).await;
    let second = service.add(on_order()).await;

    let (status, body) = receive(&service, &[&first, &second], json!({ "place": holder })).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(
        body["error"],
        "An external holder takes one spool. Choose a shelf or cabinet for several."
    );
    let list = service.get("/api/filament/spools/on-order").await;
    assert_eq!(codes(&list).len(), 2, "both still on order");

    let review = places["places"][0]["placement_reviews"][0]["token"].as_str();
    let (status, body) = service
        .send_reviewed(
            reqwest::Method::POST,
            "/api/filament/spools/receive",
            Some(json!({ "spools": [first], "to": { "place": holder } })),
            review,
        )
        .await;
    assert_eq!(status, 200, "{body}");
}
