//! Reading your spools back through the API: the list grouped by filament, and one spool by its
//! code, against a disposable owner database and the test catalog.

use crate::support::{self, Service};
use reqwest::Method;
use serde_json::Value;
use serde_json::json;

/// Colors in the test catalog.
const BASIC_RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";
const BASIC_JADE: &str = "0f6c2f6e-0001-4000-8000-000000000002";
const PETG_ORANGE: &str = "0f6c2f6e-0001-4000-8000-000000000005";

async fn service() -> Service {
    support::service()
        .await
        .with_client(support::workshop_client("member"))
}

/// Adds a place of `kind` named `name` and answers its code.
async fn place(service: &Service, kind: &str, name: &str) -> String {
    if kind == "external" {
        let printer: uuid::Uuid = sqlx::query_scalar(
            "insert into printers (id, name) values (gen_random_uuid(), $1) returning id",
        )
        .bind(name)
        .fetch_one(&service.machines_pool)
        .await
        .expect("printer");
        let slot = service
            .get(&format!("/api/filament/printer-slot?printer={printer}"))
            .await;
        return slot["place"]["code"].as_str().unwrap().to_string();
    }
    let mut form = json!({ "kind": kind, "name": name });
    if matches!(kind, "shelf" | "cabinet") {
        form["columns"] = json!(1);
        form["rows"] = json!(1);
    }
    let (status, place) = service.post("/api/filament/places", form).await;
    assert_eq!(status, 201, "{place}");
    place["code"].as_str().expect("place code").to_owned()
}

async fn use_up(service: &Service, number: i64) {
    let at = chrono::DateTime::parse_from_rfc3339("2026-12-13T12:00:00Z")
        .unwrap()
        .to_utc();
    crate::owner_sql!(
        &service.pool,
        |time| sqlx::query(
            "update spools set remaining_weight_grams = 0, archived_at = $2 where number = $1",
        )
        .bind(number)
        .bind(time(at)),
        execute
    )
    .expect("use up spool");
}

fn spool(color: &str, place: Option<String>) -> Value {
    json!({
        "color_id": color,
        "starting_weight_grams": 1000,
        "bought_as": "spool",
        "place": place,
    })
}

#[tokio::test]
async fn my_spools_are_grouped_by_filament_and_counted() {
    let service = service().await;
    let printer = place(&service, "external", "H2D Workshop").await;
    let dryer = place(&service, "dryer", "Sunlu dryer").await;
    service.add(spool(PETG_ORANGE, None)).await;
    let places = service.get("/api/filament/places").await;
    let holder = places["places"]
        .as_array()
        .expect("places")
        .iter()
        .find(|place| place["code"] == printer)
        .expect("external holder");
    let review = holder["placement_reviews"][0]["token"].as_str();
    service
        .add_reviewed(spool(BASIC_JADE, Some(printer)), review)
        .await;
    service.add(spool(BASIC_RED, Some(dryer))).await;
    service.add(spool(BASIC_RED, None)).await;
    crate::owner_sql!(
        &service.pool,
        sqlx::query("update spools set remaining_weight_grams = 200 where number = 3"),
        execute
    )
    .expect("set the remaining weight");
    use_up(&service, 4).await;

    let (status, shelf) = service
        .send(Method::GET, "/api/filament/spools", None)
        .await;

    assert_eq!(status, 200);
    assert_eq!(
        shelf["counts"],
        json!({"spools": 3, "in_printers": 1, "drying": 1, "running_low": 1, "used_up": 1, "on_order": 0})
    );
    let groups = shelf["groups"].as_array().expect("groups");
    let names: Vec<_> = groups
        .iter()
        .map(|group| {
            let filament = &group["filament"];
            format!("{} {}", filament["brand"], filament["name"]).replace('"', "")
        })
        .collect();
    assert_eq!(names, ["Bambu Lab PLA Basic", "Prusament PETG"]);
    let basic: Vec<_> = groups[0]["spools"]
        .as_array()
        .expect("spools")
        .iter()
        .map(|spool| (spool["code"].clone(), spool["color"]["name"].clone()))
        .collect();
    assert_eq!(
        basic,
        [
            (json!(service.code(2).await), json!("Jade White")),
            (json!(service.code(3).await), json!("Red"))
        ]
    );
    let red = &groups[0]["spools"][1];
    assert_eq!(red["place"]["name"], "Sunlu dryer");
    assert_eq!(red["remaining_grams"], 200.0);
    assert_eq!(red["running_low"], true);
    assert!(shelf["attribution"].is_string());
}

#[tokio::test]
async fn a_spool_whose_color_the_catalog_lacks_keeps_it_and_shows_it_unavailable() {
    // Such as a spool added from a newer catalog before a rollback (ADR 0018).
    let service = service().await;
    let lacking = "9f1c0d6e-0001-4000-8000-0000000000ff"
        .parse::<uuid::Uuid>()
        .unwrap();
    crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "insert into spools (id, code, catalog_id, starting_weight_grams, remaining_weight_grams, \
             bought_as) values ($1, 'XYZ22', $2, 1000, 1000, 'spool')",
        )
        .bind(uuid::Uuid::new_v4())
        .bind(lacking),
        execute
    )
    .expect("spool from a newer catalog");

    let shelf = service.get("/api/filament/spools").await;
    assert_eq!(shelf["groups"][0]["filament"], Value::Null);
    assert_eq!(shelf["groups"][0]["spools"][0]["color"], Value::Null);
    assert_eq!(shelf["counts"]["spools"], 1);

    let first = format!("/api/filament/spools/{}", service.code(1).await);
    let (status, one) = service.send(Method::GET, &first, None).await;
    assert_eq!(status, 200);
    assert_eq!(
        (&one["color"], &one["filament"]),
        (&Value::Null, &Value::Null)
    );
    let (status, _) = service
        .send(
            Method::GET,
            &format!("/api/filament/catalog/colors/{lacking}"),
            None,
        )
        .await;
    assert_eq!(status, 404);

    // Nothing rewrote or dropped its reference.
    let kept: uuid::Uuid = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select catalog_id from spools where number = 1"),
        fetch_one
    )
    .expect("spool");
    assert_eq!(kept, lacking);
}

#[tokio::test]
async fn my_spools_lists_where_and_in_which_order_each_spool_was_purchased() {
    let service = service().await;
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "spool",
            "seller": "Polymaker",
            "order_number": "112-4471",
        }))
        .await;
    service.add(spool(BASIC_JADE, None)).await;

    let shelf = service.get("/api/filament/spools").await;

    let spools: Vec<&Value> = shelf["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|group| group["spools"].as_array().unwrap())
        .collect();
    let red = spools
        .iter()
        .find(|spool| spool["color"]["name"] == "Red")
        .unwrap();
    let jade = spools
        .iter()
        .find(|spool| spool["color"]["name"] == "Jade White")
        .unwrap();
    assert_eq!(red["seller"], "Polymaker");
    assert_eq!(red["order_number"], "112-4471");
    assert_eq!(jade["seller"], Value::Null);
    assert_eq!(jade["order_number"], Value::Null);
}

#[tokio::test]
async fn one_spool_opens_by_its_code_with_everything_bought() {
    let service = service().await;
    let shelf = place(&service, "shelf", "Shelf A").await;
    let code = service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "spool",
            "empty_spool_weight_grams": 145,
            "place": shelf,
            "price": 24.99,
            "currency": "USD",
            "seller": "Polymaker",
            "bought_on": "2026-12-01",
            "lot": "PM2411-07",
        }))
        .await;

    let (status, one) = service
        .send(Method::GET, &format!("/api/filament/spools/{code}"), None)
        .await;

    assert_eq!(status, 200);
    assert_eq!(one["color"]["name"], "Red");
    assert_eq!(one["filament"]["name"], "PLA Basic");
    assert_eq!(one["filament"]["density"], 1.26);
    assert_eq!(one["place"]["name"], "Shelf A");
    assert_eq!(
        one["holder"],
        json!({ "kind": "own", "empty_grams": 145.0 })
    );
    assert_eq!(one["history"][0]["kind"], "added");
    assert_eq!(one["price"], "24.99");
    assert_eq!(one["currency"], "USD");
    assert_eq!(one["bought_on"], "2026-12-01");
    assert_eq!(one["lot"], "PM2411-07");
    assert_eq!(one["archived_at"], Value::Null);
}

#[tokio::test]
async fn a_used_up_spool_still_opens_and_an_unknown_code_does_not() {
    let service = service().await;
    service.add(spool(BASIC_RED, None)).await;
    use_up(&service, 1).await;

    let first = format!("/api/filament/spools/{}", service.code(1).await);
    let (status, one) = service.send(Method::GET, &first, None).await;
    assert_eq!(status, 200);
    assert!(one["archived_at"].is_string());

    let (status, _) = service
        .send(Method::GET, "/api/filament/spools/00000", None)
        .await;
    assert_eq!(status, 404);
}
