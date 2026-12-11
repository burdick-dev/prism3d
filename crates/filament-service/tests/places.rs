//! Places through the API (#123 step 5.4): storage with boxes inside it, dryers, the workshop's
//! printers, moving a spool and putting it back where it lives.

mod support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::kinds;
use support::service;
use uuid::Uuid;

/// Adds a place and answers its id.
async fn place(service: &Service, form: Value) -> String {
    let (status, body) = service.post("/api/filament/places", form).await;
    assert_eq!(status, 201, "{body}");
    body["id"].as_str().expect("id").to_string()
}

async fn spool_at(service: &Service, place: Option<&str>) -> i64 {
    service
        .add(json!({
            "colour_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "refill",
            "place_id": place,
        }))
        .await
}

fn named<'a>(places: &'a Value, name: &str) -> &'a Value {
    places["places"]
        .as_array()
        .expect("places")
        .iter()
        .find(|place| place["name"] == name)
        .unwrap_or_else(|| panic!("no place named {name} in {places}"))
}

fn names(places: &Value) -> Vec<String> {
    places["places"]
        .as_array()
        .expect("places")
        .iter()
        .map(|place| place["name"].as_str().expect("name").to_string())
        .collect()
}

#[tokio::test]
async fn each_workshop_printer_is_a_place_and_follows_its_name() {
    let service = service().await;
    let printer = Uuid::from_u128(7);
    sqlx::query("insert into printers (id, name, model) values ($1, 'Voron', 'Voron 2.4')")
        .bind(printer)
        .execute(&service.pool)
        .await
        .expect("printer");

    // Two first reads at once still add one place for the printer.
    let (first, second) = tokio::join!(
        service.send(Method::GET, "/api/filament/places", None),
        service.send(Method::GET, "/api/filament/places", None)
    );
    assert_eq!((first.0, second.0), (200, 200));
    let places = service.get("/api/filament/places").await;
    assert_eq!(names(&places), ["Voron"]);
    let voron = named(&places, "Voron");
    assert_eq!(voron["kind"], "printer");
    assert_eq!(voron["printer_model"], "Voron 2.4");

    let id = voron["id"].as_str().expect("id").to_string();
    let number = spool_at(&service, Some(&id)).await;
    sqlx::query("update printers set name = 'Big Voron' where id = $1")
        .bind(printer)
        .execute(&service.pool)
        .await
        .expect("rename");
    let spool = service.get(&format!("/api/filament/spools/{number}")).await;
    assert_eq!(
        spool["place"]["path"], "Big Voron",
        "a spool names its printer as it is named now, before Places is read"
    );
    let places = service.get("/api/filament/places").await;
    assert_eq!(
        names(&places),
        ["Big Voron"],
        "read again, it is not added twice"
    );

    let (status, refused) = service
        .send(
            Method::PATCH,
            &format!("/api/filament/places/{id}"),
            Some(json!({ "name": "Mine" })),
        )
        .await;
    assert_eq!(status, 409, "{refused}");
    let (status, _) = service
        .send(Method::DELETE, &format!("/api/filament/places/{id}"), None)
        .await;
    assert_eq!(status, 409, "a printer's place goes when the printer does");
}

#[tokio::test]
async fn boxes_go_one_level_deep_inside_storage() {
    let service = service().await;
    let rack = place(
        &service,
        json!({ "name": "Rack C", "kind": "shelf", "capacity": 24 }),
    )
    .await;
    let dry_box = place(
        &service,
        json!({ "name": "Dry box 1", "kind": "shelf", "parent_id": rack }),
    )
    .await;
    let dryer = place(&service, json!({ "name": "Sunlu", "kind": "dryer" })).await;

    for (form, why) in [
        (
            json!({ "name": "Tray", "kind": "shelf", "parent_id": dry_box }),
            "a box inside a box",
        ),
        (
            json!({ "name": "Tray", "kind": "shelf", "parent_id": dryer }),
            "a box inside a dryer",
        ),
        (
            json!({ "name": "Hot", "kind": "dryer", "parent_id": rack }),
            "a dryer inside storage",
        ),
        (json!({ "name": "  ", "kind": "shelf" }), "no name"),
        (
            json!({ "name": "Tray", "kind": "shelf", "capacity": 0 }),
            "room for nothing",
        ),
    ] {
        let (status, body) = service.post("/api/filament/places", form).await;
        assert_eq!(status, 422, "{why}: {body}");
    }
    let (status, body) = service
        .send(
            Method::PATCH,
            &format!("/api/filament/places/{rack}"),
            Some(json!({ "name": "Rack C", "parent_id": dryer })),
        )
        .await;
    assert_eq!(
        status, 422,
        "storage with boxes in it stays on its own: {body}"
    );

    let number = spool_at(&service, Some(&dry_box)).await;
    let spool = service.get(&format!("/api/filament/spools/{number}")).await;
    assert_eq!(spool["place"]["path"], "Rack C › Dry box 1");

    let one = service.get(&format!("/api/filament/places/{rack}")).await;
    assert_eq!(one["place"]["capacity"], 24);
    assert_eq!(
        one["shelf"]["counts"]["spools"], 1,
        "a place counts the boxes inside it: {one}"
    );
}

#[tokio::test]
async fn a_spool_moved_to_a_dryer_keeps_its_home_and_returns_to_it() {
    let service = service().await;
    let shelf = place(&service, json!({ "name": "Shelf A", "kind": "shelf" })).await;
    let dryer = place(&service, json!({ "name": "Sunlu", "kind": "dryer" })).await;
    let number = spool_at(&service, Some(&shelf)).await;
    let path = format!("/api/filament/spools/{number}");

    let (status, body) = service
        .send(
            Method::PUT,
            &format!("{path}/place"),
            Some(json!({ "place_id": dryer })),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let spool = service.get(&path).await;
    assert_eq!(spool["place"]["name"], "Sunlu");
    assert_eq!(spool["home"]["path"], "Shelf A");
    let moved = spool["history"]
        .as_array()
        .expect("history")
        .iter()
        .find(|event| event["kind"] == "moved")
        .expect("moved");
    assert_eq!(moved["detail"], json!({ "from": "Shelf A", "to": "Sunlu" }));

    let places = service.get("/api/filament/places").await;
    assert_eq!(named(&places, "Sunlu")["spools"][0]["number"], number);
    assert_eq!(named(&places, "Shelf A")["spools"], json!([]));

    let (status, body) = service.post(&format!("{path}/return"), json!({})).await;
    assert_eq!(status, 200, "{body}");
    let spool = service.get(&path).await;
    assert_eq!(spool["place"]["name"], "Shelf A");
    assert_eq!(kinds(&spool), ["added", "moved", "moved"]);

    let loose = spool_at(&service, None).await;
    let (status, _) = service
        .post(&format!("/api/filament/spools/{loose}/return"), json!({}))
        .await;
    assert_eq!(status, 409, "a spool that never sat in storage has no home");
    assert_eq!(
        service.get("/api/filament/places").await["not_placed"][0]["number"],
        loose
    );
}

#[tokio::test]
async fn a_place_is_deleted_only_once_empty_and_places_keep_your_order() {
    let service = service().await;
    let shelf = place(&service, json!({ "name": "Shelf A", "kind": "shelf" })).await;
    let other = place(&service, json!({ "name": "Shelf B", "kind": "shelf" })).await;
    let dryer = place(&service, json!({ "name": "Sunlu", "kind": "dryer" })).await;
    let number = spool_at(&service, Some(&shelf)).await;

    let (status, refused) = service
        .send(
            Method::DELETE,
            &format!("/api/filament/places/{shelf}"),
            None,
        )
        .await;
    assert_eq!(status, 409, "{refused}");
    assert_eq!(
        refused["error"],
        "Move its spools first. A place with spools in it is not deleted."
    );

    let (status, _) = service
        .send(
            Method::PUT,
            &format!("/api/filament/spools/{number}/place"),
            Some(json!({ "place_id": other })),
        )
        .await;
    assert_eq!(status, 200);
    let (status, _) = service
        .send(
            Method::DELETE,
            &format!("/api/filament/places/{shelf}"),
            None,
        )
        .await;
    assert_eq!(status, 204);

    let (status, _) = service
        .send(
            Method::PUT,
            "/api/filament/places/order",
            Some(json!({ "ids": [dryer, other] })),
        )
        .await;
    assert_eq!(status, 204);
    let places = service.get("/api/filament/places").await;
    assert_eq!(names(&places), ["Sunlu", "Shelf B"]);
}
