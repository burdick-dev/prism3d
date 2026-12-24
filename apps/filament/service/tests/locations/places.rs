//! Places through the API (#123 step 5.4): storage, dryers, printers' external holders, moving a
//! spool and putting it back where it lives. Columns, rows and spots are in `spots.rs`.

use crate::support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::kinds;
use support::service;
use uuid::Uuid;

/// Adds a place and answers its code.
async fn place(service: &Service, form: Value) -> String {
    let (status, body) = service.post("/api/filament/places", form).await;
    assert_eq!(status, 201, "{body}");
    body["code"].as_str().expect("code").to_string()
}

async fn spool_at(service: &Service, place: Option<&str>) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "refill",
            "place": place,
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
async fn a_machines_outage_preserves_known_places_but_cannot_confirm_a_placement() {
    let service = service().await;
    let path = "/api/filament/places";
    // Guests see the same inventory without placement reviews.
    let guest = support::workshop_client("guest");
    let places = || guest.get(service.url(path)).send();
    let printer = Uuid::new_v4();
    service.reads(printer, "ams:0", 1, None).await;
    let review = service
        .slot_review(printer, "ams:0", 1)
        .await
        .expect("review while Machines is healthy");
    let original = places().await.unwrap();
    assert_eq!(original.status(), 200);
    let original: Value = original.json().await.unwrap();
    let ams = named(&original, "H2D A");
    assert_eq!(ams["attached"], true);
    let code = spool_at(&service, None).await;
    let move_spool = |review: String| {
        let destination = json!({ "place": ams["code"], "position": 1 });
        let path = format!("/api/filament/spools/{code}/place");
        let service = &service;
        async move {
            service
                .send_reviewed(Method::PUT, &path, Some(destination), Some(&review))
                .await
        }
    };

    sqlx::query("alter table printer_positions rename to unavailable_positions")
        .execute(&service.machines_pool)
        .await
        .expect("interrupt workshop reads");
    let cached = places().await.unwrap();
    assert_eq!(cached.status(), 200);
    assert_eq!(named(&cached.json().await.unwrap(), "H2D A"), ams);
    let (status, outage) = service.send(Method::GET, path, None).await;
    assert_eq!(status, 200, "{outage}");
    assert!(named(&outage, "H2D A")["placement_reviews"].is_null());
    let (status, answer) = move_spool(review).await;
    assert_eq!(status, 503, "{answer}");
    let cached: Value = places().await.unwrap().json().await.unwrap();
    assert_eq!(cached["not_placed"][0]["code"], code);

    sqlx::query("alter table unavailable_positions rename to printer_positions")
        .execute(&service.machines_pool)
        .await
        .expect("restore workshop reads");
    let review = service
        .slot_review(printer, "ams:0", 1)
        .await
        .expect("review after recovery");
    let (status, answer) = move_spool(review).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["place"]["path"], "H2D A, position 1");
}

#[tokio::test]
async fn deletion_preserves_stock_when_it_cannot_verify_latest_usage() {
    let service = service().await;
    let code = spool_at(&service, None).await;
    let url = format!("/api/filament/spools/{code}");
    sqlx::query("alter table printer_positions rename to unavailable_positions")
        .execute(&service.machines_pool)
        .await
        .unwrap();
    assert_eq!(service.send(Method::DELETE, &url, None).await.0, 503);
    assert_eq!(service.get(&url).await["code"], code);

    sqlx::query("alter table unavailable_positions rename to printer_positions")
        .execute(&service.machines_pool)
        .await
        .unwrap();
    crate::owner_sql!(
        &service.pool,
        sqlx::query("alter table filament_machines_checkpoints rename to unavailable_checkpoints"),
        execute
    )
    .unwrap();
    assert_eq!(
        service
            .send(Method::GET, "/api/filament/places", None)
            .await
            .0,
        500
    );
    assert_eq!(service.send(Method::DELETE, &url, None).await.0, 500);
    crate::owner_sql!(
        &service.pool,
        sqlx::query("alter table unavailable_checkpoints rename to filament_machines_checkpoints"),
        execute
    )
    .unwrap();
    assert_eq!(service.get(&url).await["code"], code);
    assert_eq!(service.send(Method::DELETE, &url, None).await.0, 204);
}

#[tokio::test]
async fn a_saved_placement_cannot_use_the_location_of_a_removed_printer() {
    let service = service().await;
    let printer = Uuid::new_v4();
    service.reads(printer, "ams:0", 1, None).await;
    let review = service.slot_review(printer, "ams:0", 1).await.unwrap();
    let places = service.get("/api/filament/places").await;
    let ams = &named(&places, "H2D A")["code"];
    let spool = spool_at(&service, None).await;
    sqlx::query("delete from printers where id = $1")
        .bind(printer)
        .execute(&service.machines_pool)
        .await
        .unwrap();
    service.catch_up_materials().await;
    let (status, body) = service
        .send_reviewed(
            Method::PUT,
            &format!("/api/filament/spools/{spool}/place"),
            Some(json!({"place": ams, "position": 1, "expected": {"place": ams, "occupants": []}})),
            Some(&review),
        )
        .await;
    assert_eq!(status, 409);
    assert_eq!(body["code"], "stale_placement_review");
    assert!(service.get(&format!("/api/filament/spools/{spool}")).await["place"].is_null());
}

#[tokio::test]
async fn a_machine_review_cannot_confirm_a_move_to_a_shelf() {
    let service = service().await;
    let printer = Uuid::new_v4();
    service.reads(printer, "ams:0", 1, None).await;
    let review = service.slot_review(printer, "ams:0", 1).await.unwrap();
    let shelf = place(&service, json!({"name":"Shelf","kind":"shelf"})).await;
    let spool = spool_at(&service, None).await;
    let url = format!("/api/filament/spools/{spool}");

    let (status, body) = service
        .send_reviewed(
            Method::PUT,
            &format!("{url}/place"),
            Some(json!({"place": shelf})),
            Some(&review),
        )
        .await;

    assert_eq!(status, 409);
    assert_eq!(body["code"], "stale_placement_review");
    assert_eq!(service.get(&url).await["place"], Value::Null);
}

#[tokio::test]
async fn a_storage_move_can_confirm_its_occupants_without_a_machine_review() {
    let service = service().await;
    let shelf = place(&service, json!({"name":"Shelf","kind":"shelf"})).await;
    let spool = spool_at(&service, None).await;
    let url = format!("/api/filament/spools/{spool}/place");
    let mismatched = json!({"place": shelf, "expected": {"place": "ZZZ", "occupants": []}});
    let (status, answer) = service.send(Method::PUT, &url, Some(mismatched)).await;
    assert_eq!(status, 409);
    assert_eq!(answer["code"], "stale_placement_review");
    let right = json!({"place": shelf, "expected": {"place": shelf, "occupants": []}});
    let (status, answer) = service.send(Method::PUT, &url, Some(right)).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["place"]["path"], "Shelf");
}

#[tokio::test]
async fn a_printer_that_reports_no_holder_has_one_external_holder_named_after_it() {
    let service = service().await;
    let printer = Uuid::from_u128(7);
    sqlx::query("insert into printers (id, name, model) values ($1, 'Voron', 'Voron 2.4')")
        .bind(printer)
        .execute(&service.machines_pool)
        .await
        .expect("printer");

    // Two first reads at once still add one holder for the printer.
    let (first, second) = tokio::join!(
        service.send(Method::GET, "/api/filament/places", None),
        service.send(Method::GET, "/api/filament/places", None)
    );
    assert_eq!((first.0, second.0), (200, 200));
    let places = service.get("/api/filament/places").await;
    assert_eq!(names(&places), ["Voron External"]);
    let holder = named(&places, "Voron External");
    assert_eq!(holder["kind"], "external");
    assert_eq!(holder["label"], "External");
    assert_eq!(
        holder["printer"],
        json!({ "id": printer, "name": "Voron", "model": "Voron 2.4", "offline": false })
    );

    let id = holder["code"].as_str().expect("code").to_string();
    let review = holder["placement_reviews"][0]["token"].as_str();
    let code = service
        .add_reviewed(
            json!({
                "color_id": BASIC_RED,
                "starting_weight_grams": 1000,
                "bought_as": "refill",
                "place": id,
            }),
            review,
        )
        .await;
    sqlx::query("update printers set name = 'Big Voron' where id = $1")
        .bind(printer)
        .execute(&service.machines_pool)
        .await
        .expect("rename");
    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(
        spool["place"]["path"], "Big Voron External",
        "a spool names its holder after the printer as it is named now, before Places is read"
    );
    let places = service.get("/api/filament/places").await;
    assert_eq!(
        names(&places),
        ["Big Voron External"],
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
    assert_eq!(status, 409, "a holder its printer has is not deleted");
}

#[tokio::test]
async fn a_spool_moved_to_a_dryer_keeps_its_home_and_returns_to_it() {
    let service = service().await;
    let shelf = place(&service, json!({ "name": "Shelf A", "kind": "shelf" })).await;
    let dryer = place(&service, json!({ "name": "Sunlu", "kind": "dryer" })).await;
    let code = spool_at(&service, Some(&shelf)).await;
    let path = format!("/api/filament/spools/{code}");

    let (status, body) = service
        .send(
            Method::PUT,
            &format!("{path}/place"),
            Some(json!({ "place": dryer })),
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
    assert_eq!(named(&places, "Sunlu")["spools"][0]["code"], code);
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
        service.get("/api/filament/places").await["not_placed"][0]["code"],
        loose
    );
}

#[tokio::test]
async fn a_place_is_deleted_only_once_empty_and_places_keep_your_order() {
    let service = service().await;
    let shelf = place(&service, json!({ "name": "Shelf A", "kind": "shelf" })).await;
    let other = place(&service, json!({ "name": "Shelf B", "kind": "shelf" })).await;
    let dryer = place(&service, json!({ "name": "Sunlu", "kind": "dryer" })).await;
    let code = spool_at(&service, Some(&shelf)).await;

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
            &format!("/api/filament/spools/{code}/place"),
            Some(json!({ "place": other })),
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
            Some(json!({ "codes": [dryer, other] })),
        )
        .await;
    assert_eq!(status, 204);
    let places = service.get("/api/filament/places").await;
    assert_eq!(names(&places), ["Sunlu", "Shelf B"]);
}

/// The place where finished spools go, with the code `UZD`.
async fn used_up(service: &Service) {
    let added = crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "insert into places (id, code, kind, name) values ($1, 'UZD', 'used', 'Used up')"
        )
        .bind(Uuid::new_v4()),
        execute
    )
    .expect("add the used-up place");
    assert_eq!(added, 1);
}

#[tokio::test]
async fn a_spool_moves_only_to_a_place_you_have_and_a_move_to_where_it_is_changes_nothing() {
    let service = service().await;
    let shelf = place(&service, json!({ "name": "Shelf A", "kind": "shelf" })).await;
    let code = spool_at(&service, Some(&shelf)).await;
    let path = format!("/api/filament/spools/{code}");
    used_up(&service).await;

    for (to, error) in [
        ("OOO", "No place has that code."),
        (
            "uzd",
            "Use Finished with it to put a spool with the used ones.",
        ),
    ] {
        let (status, body) = service
            .send(
                Method::PUT,
                &format!("{path}/place"),
                Some(json!({ "place": to })),
            )
            .await;
        assert_eq!((status, body["error"].as_str()), (422, Some(error)), "{to}");
    }

    let (status, body) = service
        .send(
            Method::PUT,
            &format!("{path}/place"),
            Some(json!({ "place": shelf.to_lowercase() })),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let spool = service.get(&path).await;
    assert_eq!(spool["place"]["name"], "Shelf A");
    assert_eq!(kinds(&spool), ["added"]);
}

#[tokio::test]
async fn a_place_the_service_keeps_is_not_changed_here() {
    let service = service().await;
    used_up(&service).await;
    let (status, body) = service
        .send(
            Method::PATCH,
            "/api/filament/places/UZD",
            Some(json!({ "name": "Gone" })),
        )
        .await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"], "This place is not changed here.");
}
