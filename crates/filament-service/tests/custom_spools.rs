//! Custom spools and Edit details (#123), against a disposable Postgres: a spool the catalog does
//! not have is added from a catalog filament, another spool or nothing, always with its own copy
//! and no link; a spool's own values are set and cleared, and each change goes into its history.

mod support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::kinds;
use support::service;

fn kilo() -> Value {
    json!({ "weight": 1000, "diameter": 1.75, "refill": false })
}

/// Add a custom spool's form: one 1 kg spool, starting from `from`, with `values` typed.
fn custom(from: Value, values: Value) -> Value {
    json!({
        "custom": { "from": from, "values": values },
        "starting_weight_grams": 1000,
        "bought_as": "spool",
        "size": kilo(),
    })
}

/// The link and copy stored on spool `number`.
async fn stored(service: &Service, number: i64) -> (Option<String>, Value) {
    let (link, copy): (Option<String>, Option<Value>) =
        sqlx::query_as("select catalog_id::text, details from spools where number = $1")
            .bind(number)
            .fetch_one(&service.pool)
            .await
            .expect("spool");
    (link, copy.unwrap_or(Value::Null))
}

async fn patch(service: &Service, number: i64, changes: Value) -> (u16, Value) {
    let path = format!("/api/filament/spools/{number}/details");
    service.send(Method::PATCH, &path, Some(changes)).await
}

#[tokio::test]
async fn a_custom_spool_from_a_catalog_filament_copies_it_and_takes_the_color_typed() {
    let service = service().await;
    let values = json!({ "color.name": "Dark Gray", "color.hex": "4a4a4a" });
    let number = service
        .add(custom(json!({ "filament": "bambu-pla-basic" }), values))
        .await;

    let (link, copy) = stored(&service, number).await;
    assert_eq!(link, None);
    assert_eq!(copy["brand"], "Bambu Lab");
    assert_eq!(copy["filament"]["name"], "PLA Basic");
    assert_eq!(copy["filament"]["id"], Value::Null);
    assert_eq!(
        copy["filament"]["nozzle"],
        json!({ "min": 190.0, "max": 230.0 })
    );
    assert_eq!(copy["color"]["name"], "Dark Gray");
    assert_eq!(copy["color"]["hex"], "#4A4A4A");
    assert_eq!(copy["color"]["id"], Value::Null);
    assert_eq!(copy["size"]["empty_spool_weight"], 250.0);
    assert!(
        copy["credit"]
            .as_str()
            .is_some_and(|c| c.contains("Open Filament Database"))
    );

    let spool = service.get(&format!("/api/filament/spools/{number}")).await;
    assert_eq!(spool["custom"], true);
    assert_eq!(spool["color"]["name"], "Dark Gray");
    assert_eq!(spool["filament"]["brand"], "Bambu Lab");
    let shelf = service.get("/api/filament/spools").await;
    let group = &shelf["groups"][0];
    assert_eq!(
        group["filament"]["id"], "",
        "a custom spool's group links to no filament"
    );
    assert_eq!(group["spools"][0]["color"]["name"], "Dark Gray");
    let catalog = service
        .get("/api/filament/catalog/filaments/bambu-pla-basic")
        .await;
    assert_eq!(
        catalog["owned"],
        json!({}),
        "a custom spool is no catalog color's"
    );
}

#[tokio::test]
async fn a_blank_custom_spool_needs_a_brand_product_material_and_colour() {
    let service = service().await;
    let (status, body) = service
        .post(
            "/api/filament/spools",
            custom(Value::Null, json!({ "brand": "Acme" })),
        )
        .await;
    assert_eq!(status, 422);
    assert_eq!(
        body["error"],
        "A spool needs a product name, a material and a colour name."
    );
    let (status, body) = service
        .post(
            "/api/filament/spools",
            custom(
                Value::Null,
                json!({
                    "brand": "Acme", "filament.name": "Matte", "filament.material": "PLA",
                    "color.name": "Moss", "color.hex": "green",
                }),
            ),
        )
        .await;
    assert_eq!(status, 422);
    assert!(
        body["error"]
            .as_str()
            .is_some_and(|e| e.contains("not a hex color"))
    );

    let values = json!({
        "brand": "Acme", "filament.name": "Matte", "filament.material": "PLA",
        "color.name": "Moss", "color.transmission_distance": 3.2,
    });
    let number = service.add(custom(Value::Null, values)).await;
    let (link, copy) = stored(&service, number).await;
    assert_eq!(link, None);
    assert_eq!(copy["schema"], 1);
    assert_eq!(copy["catalog_version"], Value::Null);
    assert_eq!(copy["filament"]["diameters"], json!([1.75]));
    assert_eq!(copy["size"]["weight"], 1000.0);
    assert_eq!(copy["color"]["transmission_distance"], 3.2);
}

#[tokio::test]
async fn a_custom_spool_from_one_of_yours_copies_its_values_with_its_edits() {
    let service = service().await;
    let first = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let (status, _) = patch(
        &service,
        first,
        json!({ "filament.bed": { "min": 50, "max": 60 } }),
    )
    .await;
    assert_eq!(status, 200);

    let number = service
        .add(custom(
            json!({ "spool": first }),
            json!({ "color.name": "Brick" }),
        ))
        .await;
    let (link, copy) = stored(&service, number).await;
    assert_eq!(link, None);
    assert_eq!(copy["filament"]["bed"], json!({ "min": 50.0, "max": 60.0 }));
    assert_eq!(copy["color"]["name"], "Brick");
    assert_eq!(copy["color"]["hex"], "#C12E1F");
    assert_eq!(
        copy["size"]["sku"], "10200",
        "the size it was is found again"
    );

    let (status, body) = service
        .post(
            "/api/filament/spools",
            custom(json!({ "spool": 999 }), json!({})),
        )
        .await;
    assert_eq!(
        (status, body["error"].clone()),
        (422, json!("That spool has no values to start from."))
    );
    let (status, _) = service
        .post(
            "/api/filament/spools",
            custom(json!({ "filament": "nothing" }), json!({})),
        )
        .await;
    assert_eq!(status, 422);
}

#[tokio::test]
async fn a_spool_without_a_link_is_never_stored_without_its_values() {
    let service = service().await;
    let neither = json!({ "starting_weight_grams": 1000, "bought_as": "spool" });
    let (status, body) = service.post("/api/filament/spools", neither).await;
    assert_eq!(status, 422);
    assert_eq!(
        body["error"],
        "Choose a color from the catalog, or add a custom spool."
    );
    let mut both = custom(
        json!({ "filament": "bambu-pla-basic" }),
        json!({ "color.name": "Gray" }),
    );
    both["color_id"] = json!(BASIC_RED);
    assert_eq!(service.post("/api/filament/spools", both).await.0, 422);
    let mut sizeless = custom(
        json!({ "filament": "bambu-pla-basic" }),
        json!({ "color.name": "Gray" }),
    );
    sizeless["size"] = Value::Null;
    assert_eq!(service.post("/api/filament/spools", sizeless).await.0, 422);

    let mut two = custom(
        json!({ "filament": "bambu-pla-basic" }),
        json!({ "color.name": "Gray" }),
    );
    two["count"] = json!(2);
    let (status, _) = service.post("/api/filament/spools", two).await;
    assert_eq!(status, 201);
    let bare: i64 = sqlx::query_scalar(
        "select count(*) from spools where catalog_id is null and details is null",
    )
    .fetch_one(&service.pool)
    .await
    .expect("count");
    let custom: i64 = sqlx::query_scalar("select count(*) from spools where catalog_id is null")
        .fetch_one(&service.pool)
        .await
        .expect("count");
    assert_eq!((bare, custom), (0, 2));
}

#[tokio::test]
async fn edit_details_sets_and_clears_a_spools_own_values() {
    let service = service().await;
    let number = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let path = format!("/api/filament/spools/{number}/details");
    let before = service.get(&path).await;
    assert_eq!(before["custom"], false);
    assert_eq!(before["yours"], json!([]));
    assert_eq!(before["values"], before["copy"]);

    let changes = json!({
        "filament.bed": { "min": 50, "max": 60 },
        "color.hex": "8a3b2b",
        "datasheet.tensile_strength.XY": { "value": 52, "unit": "MPa" },
    });
    let (status, spool) = patch(&service, number, changes).await;
    assert_eq!(status, 200);
    assert_eq!(spool["color"]["hex"], "#8A3B2B");
    assert_eq!(spool["datasheet"][0]["value"], 52.0);
    let after = service.get(&path).await;
    assert_eq!(
        after["yours"],
        json!(["color.hex", "datasheet.tensile_strength.XY", "filament.bed"])
    );
    assert_eq!(
        after["values"]["filament"]["bed"],
        json!({ "min": 50.0, "max": 60.0 })
    );
    assert_eq!(
        after["copy"]["filament"]["bed"],
        json!({ "min": 35.0, "max": 45.0 })
    );
    let history = &spool["history"];
    let edited = history
        .as_array()
        .and_then(|events| events.last())
        .expect("event");
    assert_eq!(edited["kind"], "edited");
    assert_eq!(
        edited["detail"]["details"]["color.hex"],
        json!({ "from": null, "to": "#8A3B2B" })
    );

    let (status, _) = patch(&service, number, json!({ "filament.bed": null })).await;
    assert_eq!(status, 200);
    let cleared = service.get(&path).await;
    assert_eq!(
        cleared["values"]["filament"]["bed"],
        cleared["copy"]["filament"]["bed"]
    );
    assert_eq!(
        cleared["yours"],
        json!(["color.hex", "datasheet.tensile_strength.XY"])
    );

    // Nothing that changes nothing is recorded.
    let events = kinds(&service.get(&format!("/api/filament/spools/{number}")).await).len();
    let (status, _) = patch(&service, number, json!({ "filament.bed": null })).await;
    assert_eq!(status, 200);
    let spool = service.get(&format!("/api/filament/spools/{number}")).await;
    assert_eq!(kinds(&spool).len(), events);
}

#[tokio::test]
async fn a_diameter_edited_shows_on_the_spool_and_in_the_lists() {
    let service = service().await;
    let number = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let (status, spool) = patch(&service, number, json!({ "size.diameter": 2.85 })).await;
    assert_eq!(status, 200);
    assert_eq!(spool["filament"]["diameters"], json!([2.85]));
    let page = service.get(&format!("/api/filament/spools/{number}")).await;
    assert_eq!(page["filament"]["diameters"], json!([2.85]));
    let shelf = service.get("/api/filament/spools").await;
    assert_eq!(shelf["groups"][0]["filament"]["diameters"], json!([2.85]));
    let details = service
        .get(&format!("/api/filament/spools/{number}/details"))
        .await;
    assert_eq!(details["values"]["size"]["diameter"], 2.85);
}

#[tokio::test]
async fn another_like_a_linked_spool_keeps_its_own_values() {
    let service = service().await;
    let first = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let edits = json!({ "filament.bed": { "min": 50, "max": 60 }, "color.hex": "#8A3B2B" });
    assert_eq!(patch(&service, first, edits).await.0, 200);
    let like = json!({
        "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool", "like": first,
    });
    let number = service.add(like).await;
    let (_, copied) = stored(&service, number).await;
    let (_, original) = stored(&service, first).await;
    assert_eq!(copied, original);
    let details = service
        .get(&format!("/api/filament/spools/{number}/details"))
        .await;
    assert_eq!(details["yours"], json!(["color.hex", "filament.bed"]));
    let spool = service.get(&format!("/api/filament/spools/{number}")).await;
    assert_eq!(spool["color"]["hex"], "#8A3B2B");

    let missing = json!({
        "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool", "like": 999,
    });
    let (status, body) = service.post("/api/filament/spools", missing).await;
    assert_eq!(
        (status, &body["error"]),
        (422, &json!("That spool is not there to copy."))
    );
    let values = json!({ "brand": "Mine", "filament.name": "PLA", "filament.material": "PLA",
        "color.name": "Red" });
    let mut form = custom(json!(null), values);
    form["like"] = json!(first);
    let (status, _) = service.post("/api/filament/spools", form).await;
    assert_eq!(status, 422, "a custom spool starts from the spool instead");
}

#[tokio::test]
async fn edit_details_refuses_what_a_spool_cannot_hold() {
    let service = service().await;
    let number = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    for (changes, words) in [
        (
            json!({ "flow_ratio": 0.98 }),
            "A spool has no value called flow_ratio.",
        ),
        (json!({ "brand": " " }), "A spool needs a brand."),
        (
            json!({ "color.hex": "#12" }),
            "#12 is not a hex color. Type six digits, such as #4A4A4A.",
        ),
    ] {
        let (status, body) = patch(&service, number, changes).await;
        assert_eq!((status, body["error"].clone()), (422, json!(words)));
    }
    let (status, _) = patch(&service, number, json!({ "filament.bed": "warm" })).await;
    assert_eq!(status, 422);
    assert_eq!(
        service
            .get(&format!("/api/filament/spools/{number}/details"))
            .await["yours"],
        json!([])
    );

    // An edit stored before a schema change that no longer fits shows the copy, not a failure.
    sqlx::query("update spools set details_edited = '{\"flow_ratio\": 0.98}' where number = $1")
        .bind(number)
        .execute(&service.pool)
        .await
        .expect("stale edit");
    let stale = service
        .get(&format!("/api/filament/spools/{number}/details"))
        .await;
    assert_eq!(
        (stale["values"].clone(), stale["yours"].clone()),
        (stale["copy"].clone(), json!([]))
    );

    assert_eq!(patch(&service, 999, json!({})).await.0, 404);
    let (status, _) = service
        .send(Method::GET, "/api/filament/spools/999/details", None)
        .await;
    assert_eq!(status, 404);
    sqlx::query("update spools set details = null where number = $1")
        .bind(number)
        .execute(&service.pool)
        .await
        .expect("no copy");
    assert_eq!(
        patch(&service, number, json!({ "brand": "Acme" })).await.0,
        409
    );
    let (status, _) = service
        .send(
            Method::GET,
            &format!("/api/filament/spools/{number}/details"),
            None,
        )
        .await;
    assert_eq!(status, 409);
}
