//! Adding, changing, weighing, tagging and deleting a spool through the Spoolman-compatible API
//! (#123 step 6, ADR 0014), each answer checked against `api/spoolman/spoolman.yaml` and then the
//! spool checked in the public API, which made each change.

use crate::support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::Service;
use support::spoolman::call;
use support::spoolman::get;
use support::spoolman::listed;
use support::spoolman::number;
use support::spoolman::public_spool;
use support::spoolman::red;
use support::spoolman::remaining;
use support::spoolman::send;
use support::spoolman::shelf;
use uuid::Uuid;

/// Spoolman's id of a spool of red, and its code.
async fn spool(service: &Service) -> (i64, String) {
    let code = red(service).await;
    (number(service, &code).await, code)
}

async fn patch(service: &Service, id: i64, body: Value) -> (u16, Value) {
    call(service, Method::PATCH, &format!("/spool/{id}"), body).await
}

#[tokio::test]
async fn a_spool_is_added_like_the_one_its_filament_is_shown_from() {
    let service = listed().await;
    let (id, _) = spool(&service).await;
    shelf(&service, "Shelf A").await;
    let (_, shown) = get(&service, &format!("/spool/{id}")).await;
    let filament = shown["filament"]["id"].as_i64().expect("filament");

    // A spool of the same size shows the same filament; another net weight is another filament.
    let body = json!({
        "filament_id": filament, "used_weight": 50,
        "location": "shelf a", "lot_nr": "52342", "comment": "Second roll",
    });
    let (status, added) = call(&service, Method::POST, "/spool", body).await;
    assert_eq!(status, 200, "{added}");
    assert_eq!(added["filament"]["id"], filament, "the same filament");
    assert_eq!(added["initial_weight"], 1000.0);
    assert_eq!(added["remaining_weight"], 950.0);
    assert_eq!(added["location"], "Shelf A");

    let code = added["extra"]["code"]
        .as_str()
        .expect("code")
        .trim_matches('"')
        .to_string();
    let public = public_spool(&service, &code).await;
    assert_eq!(public["place"]["name"], "Shelf A");
    assert_eq!(public["purchase"]["lot"], "52342");
    assert_eq!(public["notes"], "Second roll");
    assert_eq!(public["amount"]["remaining"]["value"], 950.0);
    let color: Option<Uuid> = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select catalog_id from spools where code = $1").bind(&code),
        fetch_one
    )
    .expect("color");
    assert_eq!(
        color,
        Some(Uuid::parse_str(support::BASIC_RED).expect("fixture color")),
        "linked to the same color"
    );
}

#[tokio::test]
async fn a_spool_of_a_filament_or_a_place_that_is_not_known_is_refused() {
    let service = listed().await;
    let (id, _) = spool(&service).await;
    let (status, body) = call(
        &service,
        Method::POST,
        "/spool",
        json!({ "filament_id": 99 }),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["message"], "No filament with ID 99 found.");
    let (status, shown) = get(&service, &format!("/spool/{id}")).await;
    assert_eq!(status, 200, "{shown}");
    let filament = shown["filament"]["id"].clone();
    let location = "Unlisted shelf";
    let request = json!({ "filament_id": filament, "location": location });
    let (status, body) = call(&service, Method::POST, "/spool", request.clone()).await;
    assert_eq!(status, 400, "{body}");
    let (status, _) = send(&service, Method::POST, "/spool", Some("{}")).await;
    assert_eq!(status, 422);
    let (_, spools) = get(&service, "/spool").await;
    assert_eq!(
        spools.as_array().expect("spools").len(),
        1,
        "nothing was added"
    );
    shelf(&service, location).await;
    let (status, added) = call(&service, Method::POST, "/spool", request).await;
    assert_eq!(status, 200, "{added}");
    assert_eq!(added["location"], location);
    assert_eq!(added["filament"]["id"], filament);
}

#[tokio::test]
async fn a_change_is_made_as_a_person_makes_it() {
    let service = listed().await;
    let (id, code) = spool(&service).await;
    shelf(&service, "Dry box 2").await;

    let body = json!({
        "location": "Dry box 2", "remaining_weight": 812.4, "initial_weight": 1000,
        "spool_weight": 196, "price": 19.99, "lot_nr": "52342", "comment": "Opened",
        "archived": false,
    });
    let (status, changed) = patch(&service, id, body).await;
    assert_eq!(status, 200, "{changed}");
    assert_eq!(changed["remaining_weight"], 812.4);
    assert_eq!(changed["spool_weight"], 196.0);
    assert_eq!(changed["price"], 19.99);
    assert_eq!(changed["location"], "Dry box 2");

    let public = public_spool(&service, &code).await;
    assert_eq!(public["amount"]["remaining"]["value"], 812.4);
    assert_eq!(public["amount"]["empty_spool"]["value"], 196.0);
    assert_eq!(public["purchase"]["price"]["currency"], "USD");
    assert_eq!(public["purchase"]["lot"], "52342");
    assert_eq!(public["notes"], "Opened");
    assert_eq!(public["place"]["name"], "Dry box 2");

    let (status, _) = patch(
        &service,
        id,
        json!({ "used_weight": 300, "location": null }),
    )
    .await;
    assert_eq!(status, 200);
    let public = public_spool(&service, &code).await;
    assert_eq!(public["amount"]["remaining"]["value"], 700.0);
    assert!(public["place"].is_null(), "{public}");
}

#[tokio::test]
async fn a_spool_is_used_up_and_brought_back_with_what_is_left() {
    let service = listed().await;
    let (id, code) = spool(&service).await;
    let (status, used_up) = patch(&service, id, json!({ "archived": true })).await;
    assert_eq!((status, used_up["archived"].clone()), (200, json!(true)));
    assert_eq!(public_spool(&service, &code).await["state"], "used_up");

    let (status, body) = patch(&service, id, json!({ "archived": false })).await;
    assert_eq!(status, 400, "what is left is asked for: {body}");
    let (status, body) = patch(&service, id, json!({ "remaining_weight": 5 })).await;
    assert_eq!(status, 409, "a used-up spool is not weighed: {body}");

    let back = json!({ "archived": false, "remaining_weight": 120 });
    let (status, body) = patch(&service, id, back).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(public_spool(&service, &code).await["state"], "in_stock");
    assert_eq!(remaining(&service, &code).await, 120.0);
}

#[tokio::test]
async fn a_change_prism3d_does_not_make_is_refused_and_changes_nothing() {
    let service = listed().await;
    let (id, code) = spool(&service).await;
    let (_, shown) = get(&service, &format!("/spool/{id}")).await;

    let repeated = json!({
        "filament_id": shown["filament"]["id"], "extra": shown["extra"], "first_used": null,
        "comment": "Kept",
    });
    let (status, body) = patch(&service, id, repeated).await;
    assert_eq!(
        status, 200,
        "repeating what it shows changes nothing: {body}"
    );

    for refused in [
        json!({ "filament_id": 99, "comment": "Not kept" }),
        json!({ "last_used": "2026-01-01T00:00:00Z", "comment": "Not kept" }),
        json!({ "location": "Nowhere", "comment": "Not kept" }),
        json!({ "remaining_weight": 1, "used_weight": 1 }),
    ] {
        let (status, body) = patch(&service, id, refused.clone()).await;
        assert_eq!(status, 400, "{refused}: {body}");
        assert!(body["message"].is_string());
    }
    assert_eq!(public_spool(&service, &code).await["notes"], "Kept");
    let (status, _) = send(
        &service,
        Method::PATCH,
        &format!("/spool/{id}"),
        Some(r#"{"price": -1}"#),
    )
    .await;
    assert_eq!(status, 422);
    let (status, _) = patch(&service, 99, json!({ "comment": "Gone" })).await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn measure_weighs_the_spool_less_its_empty_spool() {
    let service = listed().await;
    let (id, code) = spool(&service).await;
    let path = format!("/spool/{id}/measure");
    let (status, spool) = call(&service, Method::PUT, &path, json!({ "weight": 850 })).await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["remaining_weight"], 600.0);
    assert_eq!(remaining(&service, &code).await, 600.0);
    let (status, _) = send(&service, Method::PUT, &path, Some("{}")).await;
    assert_eq!(status, 422);
}

#[tokio::test]
async fn measure_leaves_stock_unchanged_until_the_empty_spool_weight_is_known() {
    let service = listed().await;
    let code = service
        .add(json!({
            "color_id": support::BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool",
        }))
        .await;
    let id = number(&service, &code).await;
    let path = format!("/spool/{id}/measure");
    let inventory = format!("/api/filament/spools/{code}");
    let reading = json!({ "weight": 850 });

    let (status, failure) = call(&service, Method::PUT, &path, reading.clone()).await;
    assert_eq!(status, 400, "{failure}");
    let unchanged = service.get(&inventory).await;
    assert_eq!(unchanged["remaining_grams"], 1000.0);
    assert_eq!(support::kinds(&unchanged), ["added"]);

    let edit = json!({ "starting_weight_grams": 1000, "empty_spool_weight_grams": 250 });
    let (status, edited) = service.send(Method::PATCH, &inventory, Some(edit)).await;
    assert_eq!(status, 200, "{edited}");

    let (status, measured) = call(&service, Method::PUT, &path, reading).await;
    assert_eq!(status, 200, "{measured}");
    assert_eq!(measured["remaining_weight"], 600.0);
    let saved = service.get(&inventory).await;
    assert_eq!(saved["remaining_grams"], 600.0);
    assert_eq!(support::kinds(&saved), ["added", "edited", "weighed"]);
}

#[tokio::test]
async fn a_tag_is_linked_as_spoolman_keeps_one_and_taken_off() {
    let service = listed().await;
    let (id, code) = spool(&service).await;
    let (other, _) = spool(&service).await;
    let link = json!({ "uid": "04:a2:b3:c4", "format": "ntag" });
    let path = format!("/spool/{id}/tag");
    let (status, tag) = call(&service, Method::POST, &path, link.clone()).await;
    assert_eq!(status, 201, "{tag}");
    assert_eq!(tag["uid"], "04A2B3C4");
    let public = public_spool(&service, &code).await;
    assert_eq!(public["tags"][0]["kind"], "nfc");
    assert_eq!(public["tags"][0]["value"], "04A2B3C4");

    let (status, taken) = call(&service, Method::POST, &format!("/spool/{other}/tag"), link).await;
    assert_eq!(status, 409, "{taken}");
    assert_eq!(taken["spool_id"], id);

    let label = format!("/spool/{id}/tag/{code}");
    assert_eq!(send(&service, Method::DELETE, &label, None).await.0, 400);
    let tag = format!("/spool/{id}/tag/04-A2-B3-C4");
    assert_eq!(send(&service, Method::DELETE, &tag, None).await.0, 204);
    assert_eq!(send(&service, Method::DELETE, &tag, None).await.0, 404);
    assert!(
        public_spool(&service, &code).await["tags"]
            .as_array()
            .expect("tags")
            .is_empty()
    );
}

#[tokio::test]
async fn a_spool_added_by_mistake_is_deleted_and_one_with_drying_recorded_is_kept() {
    let service = listed().await;
    let (mistake, _) = spool(&service).await;
    let (used, code) = spool(&service).await;
    let path = format!("/spool/{mistake}");
    let (status, body) = send(&service, Method::DELETE, &path, None).await;
    assert_eq!((status, body), (200, json!({ "message": "Success!" })));
    assert_eq!(get(&service, &path).await.0, 404);
    assert_eq!(send(&service, Method::DELETE, &path, None).await.0, 404);

    let (status, dryer) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Sunlu dryer", "kind": "dryer" }),
        )
        .await;
    assert_eq!(status, 201, "{dryer}");
    let run = json!({
        "place": dryer["code"], "spools": [code], "temperature_celsius": 50, "hours": 8,
        "started_at": "2026-12-08T14:00:00Z",
    });
    let (status, body) = service.post("/api/filament/drying", run).await;
    assert_eq!(status, 201, "{body}");
    let (status, body) = send(&service, Method::DELETE, &format!("/spool/{used}"), None).await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(public_spool(&service, &code).await["code"], code);
}

#[tokio::test]
async fn what_a_spool_can_not_take_is_refused_with_a_message() {
    let service = listed().await;
    let (id, _) = spool(&service).await;
    let bare = service
        .add(json!({
            "color_id": support::BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "refill",
        }))
        .await;
    let bare = number(&service, &bare).await;

    let weigh = |id: i64| format!("/spool/{id}/measure");
    let (status, _) = call(&service, Method::PUT, &weigh(id), json!({ "weight": -5 })).await;
    assert_eq!(status, 400, "a weight below nothing");
    let (status, _) = call(&service, Method::PUT, &weigh(99), json!({ "weight": 5 })).await;
    assert_eq!(status, 404);

    let (status, body) = patch(&service, bare, json!({ "price": 10 })).await;
    assert_eq!(status, 400, "no currency to keep a price in: {body}");
    let (_, shown) = get(&service, &format!("/spool/{bare}")).await;
    let filament = shown["filament"]["id"].clone();
    let body = json!({ "filament_id": filament, "price": 10 });
    let (status, body) = call(&service, Method::POST, "/spool", body).await;
    assert_eq!(status, 400, "{body}");

    shelf(&service, "Shelf A").await;
    shelf(&service, "shelf a").await;
    let (status, body) = patch(&service, id, json!({ "location": "Shelf A" })).await;
    assert_eq!(status, 400, "two places have that name: {body}");

    let (status, _) = call(
        &service,
        Method::POST,
        "/spool/99/tag",
        json!({ "uid": "04A2" }),
    )
    .await;
    assert_eq!(status, 404);
    let (status, _) = send(
        &service,
        Method::POST,
        &format!("/spool/{id}/tag"),
        Some("{}"),
    )
    .await;
    assert_eq!(status, 422);
    let (status, _) = send(&service, Method::DELETE, "/spool/99/tag/04A2", None).await;
    assert_eq!(status, 404);
    let (status, _) = send(&service, Method::DELETE, "/spool/first", None).await;
    assert_eq!(status, 422);
}
