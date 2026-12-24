//! Adding spools through the API, against a disposable owner database and the test catalog.

use crate::support::{self, Service};
use chrono::{TimeZone, Utc};
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use uuid::Uuid;

/// Colors in the test catalog.
const BASIC_RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";
const BASIC_JADE: &str = "0f6c2f6e-0001-4000-8000-000000000002";
const PETG_ORANGE: &str = "0f6c2f6e-0001-4000-8000-000000000005";
const SPOOLS: &str = "/api/filament/spools";

async fn service() -> Service {
    support::service()
        .await
        .with_client(support::workshop_client("member"))
}

async fn get(service: &Service, path: &str) -> Value {
    let (status, body) = service.send(Method::GET, path, None).await;
    assert_eq!(status, 200, "{path}: {body}");
    body
}

/// Adds a shelf named `name` and answers its code.
async fn place(service: &Service, name: &str) -> String {
    let (status, shelf) = service
        .post(
            "/api/filament/places",
            json!({ "kind": "shelf", "name": name, "columns": 1, "rows": 1 }),
        )
        .await;
    assert_eq!(status, 201, "{shelf}");
    shelf["code"].as_str().expect("shelf code").to_owned()
}

async fn spool_count(service: &Service) -> i64 {
    crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select count(*) from spools"),
        fetch_one
    )
    .expect("count")
}

/// Five capital letters and digits, without 0, O, 1, I and L.
fn is_code(code: &str) -> bool {
    code.len() == 5
        && code
            .chars()
            .all(|c| "ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(c))
}

#[tokio::test]
async fn a_person_adds_a_spool_from_the_catalog_and_then_owns_it() {
    let service = service().await;
    let shelf = place(&service, "Shelf A").await;

    let (status, body) = service
        .post(
            SPOOLS,
            json!({
                "color_id": BASIC_RED,
                "starting_weight_grams": 1000,
                "bought_as": "spool",
                "empty_spool_weight_grams": 250,
                "place": shelf,
                "price": 24.99,
                "currency": "USD",
                "seller": "Polymaker",
                "order_number": "  112-4471 ",
                "bought_on": "2026-12-11",
                "nfc_tag": "04:A2:5B:7C:91:3E:80",
            }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    let code = body["spools"][0]["code"].as_str().expect("code");
    assert!(is_code(code), "{code}");
    // Typed in lower case, the code still finds the spool.
    let found = get(&service, &format!("{SPOOLS}/{}", code.to_lowercase())).await;
    assert_eq!(
        (found["code"].as_str(), found["order_number"].as_str()),
        (Some(code), Some("112-4471"))
    );
    assert_stored_purchase(&service, &shelf).await;

    // You own N spools, on the card and on the filament's colors; Only what I own keeps it.
    let page = get(&service, "/api/filament/catalog/filaments?owned=true").await;
    assert_eq!(page["total"], 1);
    assert_eq!(page["filaments"][0]["id"], "bambu-pla-basic");
    assert_eq!(page["filaments"][0]["owned"], 1);
    let detail = get(&service, "/api/filament/catalog/filaments/bambu-pla-basic").await;
    assert_eq!(detail["owned"], json!({ BASIC_RED: 1 }));
}

async fn assert_stored_purchase(service: &Service, shelf: &str) {
    let stored: (f64, f64, String, Option<f64>, f64, String, Option<String>) = crate::owner_sql!(
        &service.pool,
        sqlx::query_as(
            "select cast(remaining_weight_grams as double precision), \
             cast(starting_weight_grams as double precision), bought_as, \
             cast(own_spool_weight_grams as double precision), \
             cast(price as double precision), currency, seller \
             from spools where place_id = (select id from places where code = $1)",
        )
        .bind(shelf),
        fetch_one
    )
    .expect("stored");
    assert_eq!(
        stored,
        (
            1000.0,
            1000.0,
            "spool".to_string(),
            Some(250.0),
            24.99,
            "USD".to_string(),
            Some("Polymaker".to_string()),
        )
    );
    let tag: String = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select value from spool_tags where kind = 'nfc'"),
        fetch_one
    )
    .expect("tag");
    assert_eq!(tag, "04:A2:5B:7C:91:3E:80");
}

#[tokio::test]
async fn adding_several_gives_each_its_own_code_and_a_refill_has_no_spool_of_its_own() {
    let service = service().await;
    let (status, body) = service
        .post(
            SPOOLS,
            json!({
                "color_id": BASIC_JADE,
                "count": 3,
                "starting_weight_grams": 1000,
                "bought_as": "refill",
            }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    let codes: Vec<String> = body["spools"]
        .as_array()
        .expect("spools")
        .iter()
        .map(|spool| spool["code"].as_str().expect("code").to_string())
        .collect();
    assert_eq!(codes.len(), 3);
    assert!(codes.iter().all(|code| is_code(code)), "{codes:?}");
    assert!(
        codes[0] != codes[1] && codes[1] != codes[2] && codes[0] != codes[2],
        "{codes:?}"
    );
    let without_holder: i64 = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar(
            "select count(*) from spools where bought_as = 'refill' \
             and own_spool_weight_grams is null and reusable_spool_type_id is null",
        ),
        fetch_one
    )
    .expect("count");
    assert_eq!(without_holder, 3);
    let page = get(&service, "/api/filament/catalog/filaments?q=basic").await;
    assert_eq!(page["filaments"][0]["owned"], 3);
}

#[tokio::test]
async fn a_spool_that_cannot_be_added_is_refused_and_nothing_is_stored() {
    let service = service().await;
    let spool = |fields: Value| {
        let mut form = json!({
            "color_id": PETG_ORANGE,
            "starting_weight_grams": 1000,
            "bought_as": "spool",
        });
        for (key, value) in fields.as_object().expect("fields") {
            form[key] = value.clone();
        }
        form
    };
    let refusals = [
        (
            json!({ "color_id": Uuid::new_v4() }),
            "That color is not in the catalog.",
        ),
        (json!({ "place": "OOO" }), "No place has that code."),
        (json!({ "position": 2 }), "Choose the AMS for its position."),
        (
            json!({ "price": 10 }),
            "A price needs a currency, and a currency a price.",
        ),
        (
            json!({ "starting_weight_grams": 1e12 }),
            "A weight or price is too large.",
        ),
        // Weights are kept to the milligram, so one that rounds to 0 g is not more than 0 g.
        (
            json!({ "starting_weight_grams": 0.0004 }),
            "The starting weight must be more than 0 g.",
        ),
        (
            json!({ "count": -1 }),
            "Add between 1 and 50 spools at a time.",
        ),
    ];
    for (fields, message) in refusals {
        let (status, body) = service.post(SPOOLS, spool(fields)).await;
        assert_eq!((status, body["error"].as_str()), (422, Some(message)));
    }

    // A form the service cannot read gets the same envelope, so the app always has words.
    let (status, body) = service
        .post(SPOOLS, spool(json!({ "bought_as": "box" })))
        .await;
    assert_eq!(status, 422);
    let envelope = body.as_object().expect("an envelope");
    assert_eq!(envelope.keys().collect::<Vec<_>>(), ["error"], "{body}");
    assert_ne!(body["error"].as_str(), Some(""), "{body}");
    assert!(body["error"].is_string(), "{body}");
    let response = support::workshop_client("member")
        .post(service.url(SPOOLS))
        .header("content-type", "application/json")
        .body("{not json")
        .send()
        .await
        .expect("request");
    assert_eq!(response.status(), 400);
    let body: Value = response.json().await.expect("json error");
    assert!(body["error"].is_string(), "{body}");
    assert_eq!(spool_count(&service).await, 0);

    // A tag on one spool cannot go on another while it is linked.
    let tagged = spool(json!({ "nfc_tag": "04:FF" }));
    assert_eq!(service.post(SPOOLS, tagged.clone()).await.0, 201);
    let (status, body) = service.post(SPOOLS, tagged).await;
    assert_eq!(status, 409);
    assert_eq!(body["error"], "That NFC tag is already on another spool.");
    assert_eq!(spool_count(&service).await, 1);
}

#[tokio::test]
async fn the_database_keeps_the_spool_rules_and_an_archived_spool_is_no_longer_owned() {
    let service = service().await;
    let (_, body) = service
        .post(SPOOLS, json!({ "color_id": PETG_ORANGE, "starting_weight_grams": 750, "bought_as": "cardboard" }))
        .await;
    let id: Uuid = body["spools"][0]["id"]
        .as_str()
        .expect("id")
        .parse()
        .expect("uuid");
    // Archiving with filament left needs a reason; a refill has no spool of its own; how it was
    // bought is one of three.
    let at = Utc.with_ymd_and_hms(2026, 12, 13, 12, 0, 0).unwrap();
    assert!(
        crate::owner_sql!(
            &service.pool,
            |time| sqlx::query("update spools set archived_at = $2 where id = $1")
                .bind(id)
                .bind(time(at)),
            execute
        )
        .is_err()
    );
    for statement in [
        "update spools set bought_as = 'refill', own_spool_weight_grams = 1 where id = $1",
        "update spools set bought_as = 'box' where id = $1",
    ] {
        assert!(
            crate::owner_sql!(&service.pool, sqlx::query(statement).bind(id), execute).is_err(),
            "refused: {statement}"
        );
    }

    crate::owner_sql!(
        &service.pool,
        |time| sqlx::query(
            "update spools set archived_at = $2, archive_reason = 'Gave it away' where id = $1",
        )
        .bind(id)
        .bind(time(at)),
        execute
    )
    .expect("archive");
    let page = get(&service, "/api/filament/catalog/filaments?owned=true").await;
    assert_eq!(page["total"], 0);
}
