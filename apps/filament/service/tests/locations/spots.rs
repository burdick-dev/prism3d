//! Shelves and cabinets as columns and rows, and a spool's spot on them, through the API
//! (ADR 0019).

use crate::support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::service;

async fn place(service: &Service, form: Value) -> String {
    let (status, body) = service.post("/api/filament/places", form).await;
    assert_eq!(status, 201, "{body}");
    body["code"].as_str().expect("code").to_string()
}

async fn spool_at(service: &Service, place: &str) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "refill",
            "place": place,
        }))
        .await
}

async fn move_to(service: &Service, code: &str, to: Value) -> (u16, Value) {
    service
        .send(
            Method::PUT,
            &format!("/api/filament/spools/{code}/place"),
            Some(to),
        )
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

#[tokio::test]
async fn standalone_moves_a_spool_through_holding_and_deletes_it_and_its_empty_place() {
    let service = support::standalone().await;
    let stock = "/api/filament/spools";
    let places = "/api/filament/places";
    assert_eq!(service.get(stock).await["counts"]["spools"], 0);
    assert_eq!(service.get(places).await["places"], json!([]));

    let shelf = place(
        &service,
        json!({ "kind": "shelf", "name": "Shelf", "rows": 2 }),
    )
    .await;
    let code = spool_at(&service, &shelf).await;
    let path = format!("{stock}/{code}");
    let home = format!("{places}/{shelf}");
    let (status, body) = move_to(&service, &code, json!({ "place": shelf, "row": 2 })).await;
    assert_eq!(status, 200, "{body}");
    let one = service.get(&home).await;
    assert_eq!(one["shelf"]["groups"][0]["spools"][0]["code"], code);
    assert_eq!(service.send(Method::DELETE, &home, None).await.0, 409);

    let (status, body) = move_to(&service, &code, json!({ "place": null })).await;
    assert_eq!(status, 200, "{body}");
    let overview = service.get(places).await;
    assert_eq!(named(&overview, "Shelf")["spools"], json!([]));
    assert_eq!(overview["not_placed"][0]["code"], code);
    assert_eq!(
        overview["not_placed"][0]["taken_out"]["from"],
        "Shelf, row 2"
    );
    let (status, spool) = service.post(&format!("{path}/return"), json!({})).await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["place"]["path"], "Shelf, row 2");
    assert_eq!(support::kinds(&spool), ["added", "moved", "moved", "moved"]);

    assert_eq!(service.send(Method::DELETE, &path, None).await.0, 204);
    assert_eq!(service.fetch(&path).await.status(), 404);
    assert_eq!(service.get(stock).await["counts"]["spools"], 0);
    assert_eq!(service.send(Method::DELETE, &home, None).await.0, 204);
    assert_eq!(service.get(places).await["places"], json!([]));
}

#[tokio::test]
async fn standalone_refuses_printer_move_guards_without_moving_the_spool_or_recording_history() {
    let service = support::standalone().await;
    let shelf = place(&service, json!({ "kind": "shelf", "name": "Shelf" })).await;
    let dryer = place(&service, json!({ "kind": "dryer", "name": "Dryer" })).await;
    let code = spool_at(&service, &shelf).await;
    let path = format!("/api/filament/spools/{code}");
    let before = service.get(&path).await;
    assert_eq!(before["place"]["code"], shelf);
    for (field, value) in [
        ("seen_at", "2025-01-02T12:00:00Z"),
        ("from_place", shelf.as_str()),
    ] {
        let mut to = json!({ "place": dryer, "expected": { "place": dryer, "occupants": [] } });
        to["expected"][field] = json!(value);
        let (status, body) = move_to(&service, &code, to).await;
        assert_eq!(status, 422, "{field}: {body}");
        assert_eq!(service.get(&path).await, before, "{field}");
    }
    let (status, spool) = move_to(&service, &code, json!({ "place": dryer })).await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["place"]["code"], dryer);
}

#[tokio::test]
async fn a_shelf_or_cabinet_has_columns_and_rows_and_a_cabinet_its_dehumidifier() {
    let service = service().await;
    let cube = place(
        &service,
        json!({ "name": "Cube shelf", "kind": "shelf", "columns": 3, "rows": 2 }),
    )
    .await;
    place(
        &service,
        json!({ "name": "Dry cabinet", "kind": "cabinet", "rows": 2, "dehumidifier": true }),
    )
    .await;
    for (form, why) in [
        (
            json!({ "name": "Hot", "kind": "dryer", "rows": 2 }),
            "a dryer with rows",
        ),
        (
            json!({ "name": "Open", "kind": "shelf", "dehumidifier": true }),
            "a shelf with a dehumidifier",
        ),
        (
            json!({ "name": "Flat", "kind": "shelf", "columns": 0 }),
            "no columns",
        ),
        (json!({ "name": "  ", "kind": "cabinet" }), "no name"),
    ] {
        let (status, body) = service.post("/api/filament/places", form).await;
        assert_eq!(status, 422, "{why}: {body}");
    }

    let places = service.get("/api/filament/places").await;
    let shelf = named(&places, "Cube shelf");
    assert_eq!((&shelf["columns"], &shelf["rows"]), (&json!(3), &json!(2)));
    let cabinet = named(&places, "Dry cabinet");
    assert_eq!(cabinet["kind"], "cabinet");
    assert_eq!(
        (&cabinet["columns"], &cabinet["rows"]),
        (&json!(1), &json!(2))
    );
    assert_eq!(cabinet["dehumidifier"], true);

    let one = service.get(&format!("/api/filament/places/{cube}")).await;
    assert_eq!(
        (&one["place"]["columns"], &one["place"]["rows"]),
        (&json!(3), &json!(2))
    );
}

#[tokio::test]
async fn a_spool_goes_to_a_spot_and_returns_to_it_from_a_dryer() {
    let service = service().await;
    let cube = place(
        &service,
        json!({ "name": "Cube shelf", "kind": "shelf", "columns": 3, "rows": 2 }),
    )
    .await;
    let bookcase = place(
        &service,
        json!({ "name": "Bookshelf", "kind": "shelf", "rows": 3 }),
    )
    .await;
    let dryer = place(&service, json!({ "name": "Sunlu", "kind": "dryer" })).await;
    let code = spool_at(&service, &cube).await;
    let path = format!("/api/filament/spools/{code}");
    assert_eq!(
        service.get(&path).await["place"]["path"],
        "Cube shelf",
        "a spool can sit in a place with no spot yet"
    );

    for (to, why) in [
        (
            json!({ "place": cube, "column": 4, "row": 1 }),
            "past the last column",
        ),
        (json!({ "place": cube, "row": 1 }), "a row without a column"),
        (json!({ "place": dryer, "row": 1 }), "a row in a dryer"),
    ] {
        let (status, body) = move_to(&service, &code, to).await;
        assert_eq!(status, 422, "{why}: {body}");
    }

    let (status, body) = move_to(
        &service,
        &code,
        json!({ "place": cube, "column": 3, "row": 1 }),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let spool = service.get(&path).await;
    assert_eq!(spool["place"]["path"], "Cube shelf, column 3, row 1");
    assert_eq!(
        (&spool["place"]["column"], &spool["place"]["row"]),
        (&json!(3), &json!(1))
    );
    let places = service.get("/api/filament/places").await;
    let chip = &named(&places, "Cube shelf")["spools"][0];
    assert_eq!((&chip["column"], &chip["row"]), (&json!(3), &json!(1)));

    let (status, _) = move_to(&service, &code, json!({ "place": dryer })).await;
    assert_eq!(status, 200);
    let home = &service.get(&path).await["home"];
    assert_eq!(home["path"], "Cube shelf, column 3, row 1");
    assert_eq!((&home["column"], &home["row"]), (&json!(3), &json!(1)));
    let (status, _) = move_to(&service, &code, json!({ "place": null })).await;
    assert_eq!(status, 200);
    let places = service.get("/api/filament/places").await;
    assert_eq!(
        places["not_placed"][0]["home"], "Cube shelf, column 3, row 1",
        "a spool taken out of every place still knows its home"
    );
    let (status, body) = service.post(&format!("{path}/return"), json!({})).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        service.get(&path).await["place"]["path"],
        "Cube shelf, column 3, row 1"
    );

    let (status, _) = move_to(&service, &code, json!({ "place": bookcase, "row": 2 })).await;
    assert_eq!(status, 200, "a place with one column needs only the row");
    let spool = service.get(&path).await;
    assert_eq!(spool["place"]["path"], "Bookshelf, row 2");
    let last = spool["history"]
        .as_array()
        .expect("history")
        .last()
        .cloned();
    assert_eq!(
        last.expect("moved")["detail"],
        json!({ "from": "Cube shelf, column 3, row 1", "to": "Bookshelf, row 2" })
    );
}

#[tokio::test]
async fn turning_off_a_grid_hides_the_first_spot_without_losing_the_home() {
    let service = service().await;
    let cabinet = place(
        &service,
        json!({ "name": "Bin", "kind": "cabinet", "rows": 2 }),
    )
    .await;
    let code = spool_at(&service, &cabinet).await;
    let path = format!("/api/filament/spools/{code}");
    let (status, spool) = move_to(&service, &code, json!({ "place": cabinet, "row": 1 })).await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["place"]["path"], "Bin, row 1");

    let (status, body) = service
        .send(
            Method::PATCH,
            &format!("/api/filament/places/{cabinet}"),
            Some(json!({ "name": "Bin", "columns": 1, "rows": 1 })),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let spool = service.get(&path).await;
    assert_eq!(spool["place"]["path"], "Bin");
    assert_eq!(spool["home"]["path"], "Bin");
    let stock = service.get("/api/filament/spools").await;
    assert_eq!(stock["groups"][0]["spools"][0]["place"]["path"], "Bin");

    let (status, away) = move_to(&service, &code, json!({ "place": null })).await;
    assert_eq!(status, 200, "{away}");
    let places = service.get("/api/filament/places").await;
    assert_eq!(places["not_placed"][0]["home"], "Bin");
    assert_eq!(places["not_placed"][0]["taken_out"]["from"], "Bin");
    let (status, back) = service.post(&format!("{path}/return"), json!({})).await;
    assert_eq!(status, 200, "{back}");
    assert_eq!(back["place"]["path"], "Bin");
    let history = back["history"].as_array().expect("history");
    assert_eq!(history.last().expect("return")["detail"]["to"], "Bin");
}

#[tokio::test]
async fn a_resize_conflict_names_unmatched_spools_without_inventing_filament_names() {
    let service = service().await;
    let shelf = place(
        &service,
        json!({ "name": "Shelf", "kind": "shelf", "rows": 4 }),
    )
    .await;
    // The seller's name is all we have for the first spool. The others have no
    // catalog copy yet, or only a material without a brand, product or color name.
    for (row, code, to_choose, details) in [
        (2, "RCK2A", Some(json!({ "name": "Ocean Blue" })), None),
        (3, "RCK3A", None, None),
        (
            4,
            "RCK4A",
            None,
            Some(json!({ "filament": { "material": "PLA" } })),
        ),
    ] {
        let added = crate::owner_sql!(
            &service.pool,
            sqlx::query(
                "insert into spools (id, place_id, spot_column, spot_row, remaining_weight_grams,
                                     starting_weight_grams, bought_as, to_choose, details, code)
                 select $2, id, 1, $3, 750, 1000, 'spool', $4, $5, $6
                 from places where code = $1",
            )
            .bind(&shelf)
            .bind(uuid::Uuid::new_v4())
            .bind(row)
            .bind(to_choose)
            .bind(details)
            .bind(code),
            execute
        )
        .expect("stock the shelf");
        assert_eq!(added, 1);
    }
    let pending = service.code(1).await;
    let missing = service.code(2).await;
    let unnamed = service.code(3).await;
    let (status, refused) = service
        .send(
            Method::PATCH,
            &format!("/api/filament/places/{shelf}"),
            Some(json!({ "name": "Shelf", "rows": 1 })),
        )
        .await;
    assert_eq!(status, 409, "{refused}");
    assert_eq!(
        refused["error"],
        format!(
            "Move spool {pending} (Ocean Blue), spool {missing}, spool {unnamed} first. \
             A spool sits in, or has its home in, a column or row this would remove."
        )
    );
}

#[tokio::test]
async fn a_shelf_is_not_made_smaller_past_a_spool_or_its_home() {
    let service = service().await;
    let cube = place(
        &service,
        json!({ "name": "Cube shelf", "kind": "shelf", "columns": 3, "rows": 2 }),
    )
    .await;
    let dryer = place(&service, json!({ "name": "Sunlu", "kind": "dryer" })).await;
    let code = spool_at(&service, &cube).await;
    move_to(
        &service,
        &code,
        json!({ "place": cube, "column": 3, "row": 1 }),
    )
    .await;
    move_to(&service, &code, json!({ "place": dryer })).await;
    let edit = format!("/api/filament/places/{cube}");

    let (status, refused) = service
        .send(
            Method::PATCH,
            &edit,
            Some(json!({ "name": "Cube shelf", "columns": 2, "rows": 2 })),
        )
        .await;
    assert_eq!(status, 409, "its home is in column 3: {refused}");
    assert_eq!(
        refused["error"],
        format!(
            "Move spool {code} (Bambu Lab PLA Basic Red) first. A spool sits in, or has its home in, a column or row this \
             would remove."
        )
    );

    let (status, body) = service
        .send(
            Method::PATCH,
            &edit,
            Some(json!({ "name": "Cube shelf", "columns": 3, "rows": 1 })),
        )
        .await;
    assert_eq!(status, 200, "row 2 holds nothing: {body}");
    let one = service.get(&edit).await;
    assert_eq!(
        (&one["place"]["columns"], &one["place"]["rows"]),
        (&json!(3), &json!(1))
    );
}

#[tokio::test]
async fn a_used_up_spool_put_back_loses_a_spot_its_shelf_no_longer_has() {
    let service = service().await;
    let cube = place(
        &service,
        json!({ "name": "Cube shelf", "kind": "shelf", "columns": 3, "rows": 2 }),
    )
    .await;
    let code = spool_at(&service, &cube).await;
    move_to(
        &service,
        &code,
        json!({ "place": cube, "column": 3, "row": 2 }),
    )
    .await;
    let path = format!("/api/filament/spools/{code}");
    let (status, body) = service.post(&format!("{path}/used-up"), json!({})).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = service
        .send(
            Method::PATCH,
            &format!("/api/filament/places/{cube}"),
            Some(json!({ "name": "Cube shelf", "columns": 2, "rows": 2 })),
        )
        .await;
    assert_eq!(
        status, 200,
        "a used-up spool does not hold its spot: {body}"
    );

    let (status, body) = service
        .post(&format!("{path}/restore"), json!({ "scale_grams": 450 }))
        .await;
    assert_eq!(status, 200, "{body}");
    let spool = service.get(&path).await;
    assert_eq!(
        spool["place"]["path"], "Cube shelf",
        "it comes back with no spot yet"
    );
    assert_eq!(spool["home"]["path"], "Cube shelf");
    assert!(spool["home"]["column"].is_null());
}
