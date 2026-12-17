//! Adding, editing, removing, restoring and deleting a spool through the public API (#123 step 6,
//! ADR 0021). Each needs its scope, sends and answers what the contract describes, and is refused
//! in the API's own format.

// The public spool tests need only part of the shared service helper.
#[allow(dead_code)]
mod support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::contract;
use support::public;
use support::public::Answer;
use support::public::Call;
use support::service;
use uuid::Uuid;

const SPOOLS: &str = "/spools";
const SPOOL: &str = "/spools/{code}";
const USED_UP: &str = "/spools/{code}/used-up";
const REMOVED: &str = "/spools/{code}/removed";
const RESTORED: &str = "/spools/{code}/restored";

/// A full spool of Basic Red in no place, added in the app.
async fn spool(service: &Service) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "spool",
            "empty_spool_weight_grams": 250,
        }))
        .await
}

/// `method` of the operation at `template` for spool `code`.
fn on<'a>(method: Method, template: &'a str, code: &str) -> Call<'a> {
    let path = template.replace("{code}", code);
    Call::new(method, template, &path)
}

/// The JSON Pointers a 422 names.
fn pointers(problem: &Value) -> Vec<String> {
    problem["errors"]
        .as_array()
        .map(|errors| {
            errors
                .iter()
                .filter_map(|error| error["pointer"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The codes in a page of spools.
fn codes(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|spool| spool["code"].as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn a_spool_is_added_from_the_catalog_into_a_spot() {
    let service = service().await;
    let reader = public::client(&service, &["spools:read"]).await;
    let writer = public::client(&service, &["spools:write"]).await;
    let (status, shelf) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Shelf A", "kind": "shelf", "columns": 3, "rows": 2 }),
        )
        .await;
    assert_eq!(status, 201, "{shelf}");
    let mut form = contract::example("NewSpoolRequest");
    form["color_id"] = json!(BASIC_RED);
    form["place"]["code"] = shelf["code"].clone();

    let denied = public::call(
        &service,
        &reader.token,
        Call::new(Method::POST, SPOOLS, SPOOLS).body(form.clone()),
    )
    .await;
    assert_eq!(denied.status, 403, "{}", denied.body);
    let added = public::call(
        &service,
        &writer.token,
        Call::new(Method::POST, SPOOLS, SPOOLS).body(form),
    )
    .await;
    assert_eq!(added.status, 201, "{}", added.body);
    let code = added.body["code"].as_str().expect("code");
    assert_eq!(
        added.header("location"),
        format!("/api/filament/v1/spools/{code}")
    );
    assert!(added.header("etag").starts_with('"'));
    assert_eq!(
        added.body["amount"]["starting"],
        json!({ "value": 1000.0, "unit": "g" })
    );
    assert_eq!(
        added.body["purchase"]["price"],
        json!({ "amount": "24.99", "currency": "EUR" })
    );
    assert_eq!(
        added.body["place"]["spot"],
        json!({ "column": 2, "row": 1, "position": null })
    );
    assert_eq!(added.body["home"]["code"], shelf["code"]);
}

#[tokio::test]
async fn a_spool_is_added_with_values_of_its_own_and_each_wrong_value_is_named() {
    let service = service().await;
    let writer = public::client(&service, &["spools:write"]).await;
    let own = json!({
        "filament": {
            "brand": "Mine",
            "name": "Galaxy",
            "material": "PETG",
            "color": { "name": "Night", "hex": ["#112233"] },
            "diameter": { "value": 1.75, "unit": "mm" },
            "nozzle_temperature": { "min": { "value": 230, "unit": "C" }, "max": { "value": 250, "unit": "C" } }
        },
        "starting": { "value": 1, "unit": "kg" },
        "remaining": { "value": 600, "unit": "g" },
        "purchased_as": "refill",
        "notes": "From the club swap"
    });
    let added = public::call(
        &service,
        &writer.token,
        Call::new(Method::POST, SPOOLS, SPOOLS).body(own),
    )
    .await;
    assert_eq!(added.status, 201, "{}", added.body);
    let filament = &added.body["filament"];
    assert_eq!(
        (filament["brand"].clone(), filament["material"].clone()),
        (json!("Mine"), json!("PETG"))
    );
    assert_eq!(filament["color_id"], Value::Null);
    assert_eq!(
        filament["color"],
        json!({ "name": "Night", "hex": ["#112233"] })
    );
    assert_eq!(added.body["notes"], "From the club swap");
    assert_eq!(
        added.body["amount"]["remaining"],
        json!({ "value": 600.0, "unit": "g" })
    );

    let wrong = json!({ "color_id": "nope", "starting": { "value": 1, "unit": "stone" }, "purchased_as": "box" });
    let refused = public::call(
        &service,
        &writer.token,
        Call::new(Method::POST, SPOOLS, SPOOLS).wrong_body(wrong),
    )
    .await;
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert_eq!(
        pointers(&refused.body),
        ["#/starting", "#/purchased_as", "#/color_id"]
    );
}

#[tokio::test]
async fn an_edit_is_a_merge_patch_refused_once_the_spool_changed_since_it_was_read() {
    let service = service().await;
    let code = spool(&service).await;
    let client = public::client(&service, &["spools:read", "spools:write"]).await;
    let token = client.token.as_str();
    let read = public::call(&service, token, on(Method::GET, SPOOL, &code)).await;
    let first = read.header("etag").to_string();

    let patch = contract::example("SpoolPatchRequest");
    let edited = public::call(
        &service,
        token,
        on(Method::PATCH, SPOOL, &code)
            .body(patch.clone())
            .if_match(&first),
    )
    .await;
    assert_eq!(edited.status, 200, "{}", edited.body);
    assert_eq!(
        edited.body["purchase"]["price"],
        json!({ "amount": "22.49", "currency": "EUR" })
    );
    assert_eq!(
        edited.body["filament"]["nozzle_temperature"]["min"],
        json!({ "value": 210.0, "unit": "C" })
    );
    assert_eq!(
        edited.body["filament"]["edited"],
        json!(["nozzle_temperature"])
    );
    assert_ne!(edited.header("etag"), first, "a change is a new version");

    let stale = public::call(
        &service,
        token,
        on(Method::PATCH, SPOOL, &code).body(patch).if_match(&first),
    )
    .await;
    assert_eq!(stale.status, 412, "{}", stale.body);
    assert_eq!(stale.body["type"], "urn:prism3d:problem:changed");

    let back = json!({ "filament": { "nozzle_temperature": null }, "amount": { "empty_spool": { "value": 0.5, "unit": "lb" } } });
    let undone = public::call(&service, token, on(Method::PATCH, SPOOL, &code).body(back)).await;
    assert_eq!(
        undone.status, 200,
        "without If-Match it is not checked: {}",
        undone.body
    );
    assert_eq!(undone.body["filament"]["edited"], json!([]));
    assert_eq!(
        undone.body["amount"]["empty_spool"],
        json!({ "value": 226.796, "unit": "g" })
    );

    let wrong = json!({ "amount": { "remaining": { "value": 1, "unit": "g" } }, "purchase": { "purchase_date": "soon" } });
    let refused = public::call(
        &service,
        token,
        on(Method::PATCH, SPOOL, &code).wrong_body(wrong),
    )
    .await;
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert_eq!(
        pointers(&refused.body),
        ["#/amount/remaining", "#/purchase/purchase_date"]
    );
    let missing = public::call(
        &service,
        token,
        on(Method::PATCH, SPOOL, "ZZZZZ").body(json!({ "notes": "x" })),
    )
    .await;
    assert_eq!(missing.status, 404);
}

#[tokio::test]
async fn an_edit_of_only_the_notes_or_only_the_filament_changes_just_that() {
    let service = service().await;
    let code = spool(&service).await;
    let client = public::client(&service, &["spools:read", "spools:write"]).await;
    let token = client.token.as_str();

    let notes = json!({ "notes": "In the dry box" });
    let noted = public::call(&service, token, on(Method::PATCH, SPOOL, &code).body(notes)).await;
    assert_eq!(noted.status, 200, "{}", noted.body);
    assert_eq!(noted.body["notes"], "In the dry box");
    assert_eq!(noted.body["filament"]["edited"], json!([]));

    let brand = json!({ "filament": { "brand": "Mine" } });
    let branded = public::call(&service, token, on(Method::PATCH, SPOOL, &code).body(brand)).await;
    assert_eq!(branded.status, 200, "{}", branded.body);
    assert_eq!(branded.body["filament"]["brand"], "Mine");
    assert_eq!(branded.body["filament"]["edited"], json!(["brand"]));
    assert_eq!(branded.body["notes"], "In the dry box");
}

#[tokio::test]
async fn a_used_up_spool_is_removed_left_out_of_lists_and_restored() {
    let service = service().await;
    let code = spool(&service).await;
    let client = public::client(&service, &["spools:read", "spools:write"]).await;
    let token = client.token.as_str();

    let refused = public::call(&service, token, on(Method::POST, REMOVED, &code)).await;
    assert_eq!(refused.status, 409, "a spool in stock: {}", refused.body);
    let used = public::call(&service, token, on(Method::POST, USED_UP, &code)).await;
    assert_eq!(used.status, 200);
    let removed = public::call(&service, token, on(Method::POST, REMOVED, &code)).await;
    assert_eq!(removed.status, 200, "{}", removed.body);
    assert!(removed.body["removed_at"].is_string());
    assert_eq!(removed.body["state"], "used_up");

    let (_, listed) = public::get(&service, Some(token), SPOOLS, SPOOLS).await;
    assert!(!codes(&listed).contains(&code), "{listed}");
    let (_, all) = public::get(&service, Some(token), SPOOLS, "/spools?removed=true").await;
    assert!(codes(&all).contains(&code), "{all}");
    let (status, one) = public::get(&service, Some(token), SPOOL, &format!("/spools/{code}")).await;
    assert_eq!(status, 200, "a removed spool opens by its code: {one}");

    let restored = public::call(&service, token, on(Method::POST, RESTORED, &code)).await;
    assert_eq!(restored.status, 200, "{}", restored.body);
    assert!(restored.body["removed_at"].is_null());
    assert_eq!(restored.body["state"], "used_up");
    let again = public::call(&service, token, on(Method::POST, RESTORED, &code)).await;
    assert_eq!(again.status, 409);
}

#[tokio::test]
async fn a_used_spool_is_deleted_only_by_naming_a_replacement() {
    let service = service().await;
    let printed = spool(&service).await;
    let replacement = spool(&service).await;
    sqlx::query(
        "insert into spool_prints (job_id, holder, position, spool_id, grams, taken, settled) \
         select $1, 'ams:0', 1, id, 140, 140, true from spools where code = $2",
    )
    .bind(Uuid::new_v4())
    .bind(&printed)
    .execute(&service.pool)
    .await
    .expect("print");
    let writer = public::client(&service, &["spools:read", "spools:write"]).await;
    let keeper = public::client(
        &service,
        &["spools:read", "spools:write", "condition:write"],
    )
    .await;
    let delete = |then: &str| {
        let path = format!("/spools/{printed}{then}");
        Call::new(Method::DELETE, SPOOL, &path)
    };

    let refused: Answer = public::call(&service, &writer.token, delete("")).await;
    assert_eq!(refused.status, 409, "{}", refused.body);
    let named = format!("?replacement={replacement}");
    let denied = public::call(&service, &writer.token, delete(&named)).await;
    assert_eq!(
        denied.status, 403,
        "a replacement needs condition:write: {}",
        denied.body
    );
    let wrong = public::call(
        &service,
        &keeper.token,
        delete("?replacement=ZZZZZ&take_usage=maybe"),
    )
    .await;
    assert_eq!(wrong.status, 422, "{}", wrong.body);
    assert_eq!(pointers(&wrong.body), ["#/take_usage"]);
    let unknown = public::call(&service, &keeper.token, delete("?replacement=ZZZZZ")).await;
    assert_eq!(pointers(&unknown.body), ["#/replacement"]);

    let deleted = public::call(&service, &keeper.token, delete(&named)).await;
    assert_eq!(deleted.status, 204, "{}", deleted.body);
    let (status, _) = public::get(
        &service,
        Some(&keeper.token),
        SPOOL,
        &format!("/spools/{printed}"),
    )
    .await;
    assert_eq!(status, 404);
    let (_, kept) = public::get(
        &service,
        Some(&keeper.token),
        SPOOL,
        &format!("/spools/{replacement}"),
    )
    .await;
    assert_eq!(
        kept["amount"]["remaining"],
        json!({ "value": 860.0, "unit": "g" })
    );

    let mistake = spool(&service).await;
    let gone = public::call(
        &service,
        &writer.token,
        Call::new(Method::DELETE, SPOOL, &format!("/spools/{mistake}")),
    )
    .await;
    assert_eq!(
        gone.status, 204,
        "a spool with nothing recorded needs no replacement"
    );
}
