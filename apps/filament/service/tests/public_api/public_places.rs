//! Places through the public API (#123 step 6, ADR 0021): only a client with `places:read` reads
//! them, in the workshop's order and in the contract's shape, filtered by kind, each by its code
//! with an `ETag`. The place used-up spools go to is not one of them.

use crate::support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::public;
use support::public::PREFIX;
use support::service;
use uuid::Uuid;

const LIST: &str = "/places";
const ONE: &str = "/places/{place_code}";

/// Adds a place and answers its code.
async fn add(service: &Service, form: Value) -> String {
    let (status, body) = service.post("/api/filament/places", form).await;
    assert_eq!(status, 201, "{body}");
    let code = body["code"].as_str().unwrap_or_default();
    assert_eq!(code.len(), 3, "{body}");
    code.to_string()
}

/// An AMS of four positions on the printer `H2D`, as the printer service's report adds it, with
/// the code `AM2`; and the place used-up spools go to, `UZD`.
async fn ams(service: &Service) -> Uuid {
    let printer = Uuid::new_v4();
    sqlx::query("insert into printers (id, name, model) values ($1, 'H2D', 'H2D')")
        .bind(printer)
        .execute(&service.machines_pool)
        .await
        .expect("printer");
    let ams = Uuid::new_v4();
    crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "insert into places (id, code, kind, name, printer_id, unit_id, position_count) \
             values ($1, 'AM2', 'ams', 'A', $2, 0, 4)",
        )
        .bind(ams)
        .bind(printer),
        execute
    )
    .expect("AMS");
    let used = Uuid::new_v4();
    crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "insert into places (id, code, kind, name) values ($1, 'UZD', 'used', 'Used up')"
        )
        .bind(used),
        execute
    )
    .expect("used-up place");
    printer
}

fn codes(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|place| place["code"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn only_a_token_with_places_read_reads_places() {
    check_places_scope(service().await).await;
}

#[tokio::test]
async fn standalone_only_lists_and_opens_places_with_places_read() {
    check_places_scope(support::local::required().await).await;
}

async fn check_places_scope(service: Service) {
    let shelf = add(&service, json!({ "name": "Shelf A", "kind": "shelf" })).await;
    let path = format!("/places/{shelf}");
    let other = public::client(&service, &["spools:read"]).await;
    let (status, _) = public::get(&service, None, LIST, LIST).await;
    assert_eq!(status, 401);
    let (status, problem) = public::get(&service, Some(&other.token), LIST, LIST).await;
    assert_eq!(status, 403, "{problem}");
    let (status, _) = public::get(&service, Some(&other.token), ONE, &path).await;
    assert_eq!(status, 403);

    let reader = public::client(&service, &["places:read"]).await;
    let (status, page) = public::get(&service, Some(&reader.token), LIST, LIST).await;
    assert_eq!(status, 200, "{page}");
    assert_eq!(codes(&page), [shelf]);
    let (status, place) = public::get(&service, Some(&reader.token), ONE, &path).await;
    assert_eq!(status, 200, "{place}");
    assert_eq!(place, page["items"][0]);
    assert_eq!(place["name"], "Shelf A");
    assert_eq!(place["printer"], Value::Null);
}

/// A shelf with one spool, a cabinet with a dehumidifier and a dryer, put in the order dryer,
/// shelf, cabinet; and an AMS on the printer answered.
struct Workshop {
    shelf: String,
    cabinet: String,
    dryer: String,
    printer: Uuid,
}

async fn workshop(service: &Service) -> Workshop {
    let shelf = add(
        service,
        json!({ "name": "Shelf A", "kind": "shelf", "columns": 3, "rows": 4 }),
    )
    .await;
    let cabinet = add(
        service,
        json!({ "name": "Dry box", "kind": "cabinet", "columns": 1, "rows": 2, "dehumidifier": true }),
    )
    .await;
    let dryer = add(service, json!({ "name": "Sunlu S4", "kind": "dryer" })).await;
    let printer = ams(service).await;
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "refill",
            "place": shelf,
        }))
        .await;
    let (status, _) = service
        .send(
            Method::PUT,
            "/api/filament/places/order",
            Some(json!({ "codes": [dryer, shelf, cabinet] })),
        )
        .await;
    assert_eq!(status, 204);
    Workshop {
        shelf,
        cabinet,
        dryer,
        printer,
    }
}

#[tokio::test]
async fn places_read_in_the_workshops_order_with_what_each_holds() {
    let service = service().await;
    let reader = public::client(&service, &["places:read"]).await;
    let Workshop {
        shelf,
        cabinet,
        dryer,
        printer,
    } = workshop(&service).await;

    let (status, page) = public::get(&service, Some(&reader.token), LIST, LIST).await;
    assert_eq!(status, 200, "{page}");
    assert_eq!(page["next"], Value::Null);
    let listed = codes(&page);
    let yours: Vec<&String> = listed
        .iter()
        .filter(|code| [&dryer, &shelf, &cabinet].contains(code))
        .collect();
    assert_eq!(yours, [&dryer, &shelf, &cabinet], "in your order: {page}");
    assert!(listed.iter().all(|code| code != "UZD"), "{page}");
    let items = page["items"].as_array().cloned().unwrap_or_default();
    let named = |code: &str| {
        items
            .iter()
            .find(|place| place["code"] == code)
            .cloned()
            .unwrap_or(Value::Null)
    };
    assert_eq!(
        named(&shelf),
        json!({
            "code": shelf,
            "name": "Shelf A",
            "kind": "shelf",
            "grid": { "columns": 3, "rows": 4 },
            "positions": null,
            "dehumidifier": false,
            "printer": null,
            "spool_count": 1,
        })
    );
    assert_eq!(named(&cabinet)["dehumidifier"], true);
    assert_eq!(named(&dryer)["grid"], Value::Null);
    let unit = named("AM2");
    assert_eq!(unit["kind"], "ams");
    assert_eq!(unit["positions"], 4);
    assert_eq!(unit["printer"], json!({ "id": printer, "name": "H2D" }));
    let holders: Vec<&Value> = items
        .iter()
        .filter(|place| place["kind"] == "external")
        .collect();
    assert_eq!(holders.len(), 1, "the printer's External holder: {page}");
    assert_eq!(holders[0]["printer"]["name"], "H2D");
}

#[tokio::test]
async fn places_are_filtered_by_kind_and_paged() {
    let service = service().await;
    let reader = public::client(&service, &["places:read"]).await;
    let Workshop { dryer, .. } = workshop(&service).await;
    let (_, all) = public::get(&service, Some(&reader.token), LIST, LIST).await;

    let (status, dryers) =
        public::get(&service, Some(&reader.token), LIST, "/places?kind=dryer").await;
    assert_eq!(status, 200, "{dryers}");
    assert_eq!(codes(&dryers), [dryer.as_str()]);
    let (status, first) = public::get(&service, Some(&reader.token), LIST, "/places?limit=2").await;
    assert_eq!(status, 200, "{first}");
    assert_eq!(codes(&first), codes(&all)[..2]);
    assert!(first["next"].is_string(), "{first}");
    let (status, problem) =
        public::get(&service, Some(&reader.token), LIST, "/places?kind=used").await;
    assert_eq!(status, 422, "{problem}");
    assert_eq!(problem["errors"][0]["pointer"], "#/kind");
}

#[tokio::test]
async fn a_place_reads_by_its_code_in_any_case_with_an_etag() {
    let service = service().await;
    let reader = public::client(&service, &["places:read"]).await;
    let shelf = add(
        &service,
        json!({ "name": "Shelf A", "kind": "shelf", "columns": 3, "rows": 4 }),
    )
    .await;
    ams(&service).await;

    let path = format!("/places/{}", shelf.to_lowercase());
    let (status, place) = public::get(&service, Some(&reader.token), ONE, &path).await;
    assert_eq!(status, 200, "{place}");
    assert_eq!(place["code"], shelf);
    assert_eq!(place["spool_count"], 0);
    let response = reqwest::Client::new()
        .get(service.url(&format!("{PREFIX}{path}")))
        .bearer_auth(&reader.token)
        .send()
        .await;
    let etag = response
        .ok()
        .and_then(|response| response.headers().get("etag").cloned());
    assert!(etag.is_some(), "a place carries an ETag");

    for missing in ["/places/ZZZ", "/places/UZD"] {
        let (status, problem) = public::get(&service, Some(&reader.token), ONE, missing).await;
        assert_eq!(status, 404, "{missing}: {problem}");
    }
}
