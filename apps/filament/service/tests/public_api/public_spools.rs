//! Spools through the public API (#123 step 6, ADR 0021): only a client with `spools:read` reads
//! them; a spool answers in the contract's shape, in the units asked for, with an `ETag` that
//! names its version; and a list is filtered and paged as asked.

use crate::support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::public;
use support::public::PREFIX;
use support::service;

const LIST: &str = "/spools";
const ONE: &str = "/spools/{code}";

/// Adds a shelf and answers its code.
async fn shelf(service: &Service, name: &str) -> String {
    let (status, body) = service
        .post(
            "/api/filament/places",
            json!({ "name": name, "kind": "shelf", "columns": 3, "rows": 2 }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    let code = body["code"].as_str().unwrap_or_default();
    assert_eq!(code.len(), 3, "{body}");
    code.to_string()
}

/// A spool of Bambu Lab PLA Basic in Red, bought with a price and a tag, at column 2, row 1 of
/// `place`.
async fn red(service: &Service, place: &str) -> String {
    let code = service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "spool",
            "empty_spool_weight_grams": 250,
            "remaining_weight_grams": 812.4,
            "price": 24.99,
            "currency": "EUR",
            "seller": "Bambu Lab store",
            "bought_on": "2026-11-30",
            "nfc_tag": "04:A2:19:B2:5C:61:80",
        }))
        .await;
    let (status, body) = service
        .send(
            Method::PUT,
            &format!("/api/filament/spools/{code}/place"),
            Some(json!({ "place": place, "column": 2, "row": 1 })),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    code
}

/// The spool's `ETag` with `token`, for a request in `units`.
async fn etag(service: &Service, token: &str, code: &str, units: &str) -> String {
    let response = reqwest::Client::new()
        .get(service.url(&format!("{PREFIX}/spools/{code}?units={units}")))
        .bearer_auth(token)
        .send()
        .await;
    assert!(
        response
            .as_ref()
            .is_ok_and(|response| response.status().as_u16() == 200),
        "{response:?}"
    );
    let etag = response
        .ok()
        .and_then(|response| response.headers().get("etag").cloned())
        .and_then(|value| value.to_str().ok().map(str::to_string))
        .unwrap_or_default();
    assert!(etag.starts_with('"') && etag.ends_with('"'), "{etag:?}");
    etag
}

#[tokio::test]
async fn only_a_token_with_spools_read_reads_spools() {
    let service = service().await;
    let other = public::client(&service, &["places:read", "catalog:read"]).await;

    let (status, problem) = public::get(&service, None, LIST, LIST).await;
    assert_eq!(status, 401, "{problem}");
    let (status, problem) = public::get(&service, Some(&other.token), LIST, LIST).await;
    assert_eq!(status, 403, "{problem}");
    assert_eq!(problem["type"], "urn:prism3d:problem:scope");
    let (status, _) = public::get(&service, Some(&other.token), ONE, "/spools/K7Q2M").await;
    assert_eq!(status, 403);
}

#[tokio::test]
async fn a_spool_reads_as_the_contract_gives_it_in_the_units_asked_for() {
    let service = service().await;
    let reader = public::client(&service, &["spools:read"]).await;
    let rack = shelf(&service, "Shelf A").await;
    let code = red(&service, &rack).await;

    let path = format!("/spools/{}", code.to_lowercase());
    let (status, spool) = public::get(&service, Some(&reader.token), ONE, &path).await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["code"], code);
    assert_eq!(spool["state"], "in_stock");
    assert_eq!(spool["removed_at"], Value::Null);
    let filament = &spool["filament"];
    assert_eq!(filament["color_id"], BASIC_RED);
    assert_eq!(filament["brand"], "Bambu Lab");
    assert_eq!(filament["name"], "PLA Basic");
    assert_eq!(filament["material"], "PLA");
    assert_eq!(
        filament["color"],
        json!({ "name": "Red", "hex": ["#C12E1F"] })
    );
    assert_eq!(filament["diameter"], json!({ "value": 1.75, "unit": "mm" }));
    assert_eq!(
        filament["density"],
        json!({ "value": 1.26, "unit": "g/cm3" })
    );
    assert_eq!(
        filament["nozzle_temperature"],
        json!({ "min": { "value": 190.0, "unit": "C" }, "max": { "value": 230.0, "unit": "C" } })
    );
    assert_eq!(filament["edited"], json!([]));
    assert_eq!(
        spool["amount"],
        json!({
            "starting": { "value": 1000.0, "unit": "g" },
            "remaining": { "value": 812.4, "unit": "g" },
            "empty_spool": { "value": 250.0, "unit": "g" },
        })
    );
    let on_shelf = json!({
        "code": rack,
        "name": "Shelf A",
        "spot": { "column": 2, "row": 1, "position": null },
    });
    assert_eq!(spool["place"], on_shelf);
    assert_eq!(spool["home"], on_shelf);
    assert_eq!(
        spool["purchase"],
        json!({
            "price": { "amount": "24.99", "currency": "EUR" },
            "seller": "Bambu Lab store",
            "order_number": null,
            "purchase_date": "2026-11-30",
            "lot": null,
            "purchased_as": "spool",
        })
    );
    assert_eq!(spool["tags"][0]["kind"], "nfc");
    assert_eq!(spool["tags"][0]["value"], "04:A2:19:B2:5C:61:80");
    assert_eq!(spool["last_drying"], Value::Null);

    let in_kg = format!("{path}?units=weight:kg,temperature:F");
    let (status, spool) = public::get(&service, Some(&reader.token), ONE, &in_kg).await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(
        spool["amount"]["starting"],
        json!({ "value": 1.0, "unit": "kg" })
    );
    assert_eq!(
        spool["filament"]["nozzle_temperature"]["max"],
        json!({ "value": 446.0, "unit": "F" })
    );

    let (status, problem) = public::get(&service, Some(&reader.token), ONE, "/spools/ZZZZZ").await;
    assert_eq!(status, 404, "{problem}");
    let wrong = format!("{path}?units=weight:stone");
    let (status, problem) = public::get(&service, Some(&reader.token), ONE, &wrong).await;
    assert_eq!(status, 422, "{problem}");
    assert_eq!(problem["errors"][0]["pointer"], "#/units", "{problem}");
}

#[tokio::test]
async fn a_spools_etag_is_its_version_whatever_the_units() {
    let service = service().await;
    let reader = public::client(&service, &["spools:read"]).await;
    let rack = shelf(&service, "Shelf A").await;
    let other = shelf(&service, "Shelf B").await;
    let code = red(&service, &rack).await;

    let first = etag(&service, &reader.token, &code, "weight:g").await;
    assert_eq!(
        etag(&service, &reader.token, &code, "weight:oz").await,
        first
    );
    let (status, body) = service
        .send(
            Method::PUT,
            &format!("/api/filament/spools/{code}/place"),
            Some(json!({ "place": other })),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    assert_ne!(
        etag(&service, &reader.token, &code, "weight:g").await,
        first
    );
}

#[tokio::test]
async fn a_used_up_and_dried_spool_reads_its_state_and_last_drying() {
    let service = service().await;
    let reader = public::client(&service, &["spools:read"]).await;
    let (status, dryer) = service
        .post(
            "/api/filament/places",
            json!({ "name": "Sunlu S4", "kind": "dryer" }),
        )
        .await;
    assert_eq!(status, 201, "{dryer}");
    let rack = shelf(&service, "Shelf A").await;
    let code = red(&service, &rack).await;
    for started in ["2026-12-01T20:00:00Z", "2026-12-10T20:00:00Z"] {
        let (status, body) = service
            .post(
                "/api/filament/drying",
                json!({
                    "spools": [code],
                    "place": dryer["code"],
                    "temperature_celsius": 50,
                    "hours": 4,
                    "started_at": started,
                }),
            )
            .await;
        assert_eq!(status, 201, "{body}");
    }
    let (status, body) = service
        .post(&format!("/api/filament/spools/{code}/used-up"), json!({}))
        .await;
    assert_eq!(status, 200, "{body}");

    let path = format!("/spools/{code}");
    let (status, spool) = public::get(&service, Some(&reader.token), ONE, &path).await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["state"], "used_up");
    assert_eq!(
        spool["amount"]["remaining"],
        json!({ "value": 0.0, "unit": "g" })
    );
    let dried = &spool["last_drying"];
    assert_eq!(dried["started_at"], "2026-12-10T20:00:00Z");
    assert_eq!(dried["duration"], json!({ "value": 240.0, "unit": "min" }));
    assert_eq!(dried["temperature"], json!({ "value": 50.0, "unit": "C" }));
    assert_eq!(dried["place"]["code"], dryer["code"]);
    assert_eq!(dried["place"]["name"], "Sunlu S4");
}

/// The codes of a page of spools.
fn codes(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|spool| spool["code"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Three spools, oldest first: one tagged on a shelf, a refill in no place, and one used up.
struct Three {
    rack: String,
    tagged: String,
    loose: String,
    finished: String,
}

async fn three(service: &Service) -> Three {
    let rack = shelf(service, "Shelf A").await;
    let tagged = red(service, &rack).await;
    let mut more = Vec::new();
    for bought_as in ["refill", "spool"] {
        more.push(
            service
                .add(json!({
                    "color_id": BASIC_RED,
                    "starting_weight_grams": 1000,
                    "bought_as": bought_as,
                }))
                .await,
        );
    }
    let finished = more.pop().unwrap_or_default();
    let loose = more.pop().unwrap_or_default();
    let (status, body) = service
        .post(
            &format!("/api/filament/spools/{finished}/used-up"),
            json!({}),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    Three {
        rack,
        tagged,
        loose,
        finished,
    }
}

/// The codes of the page `query` asks for, which must be answered.
async fn listed(service: &Service, token: &str, query: &str) -> (Vec<String>, Value) {
    let (status, page) = public::get(service, Some(token), LIST, &format!("{LIST}{query}")).await;
    assert_eq!(status, 200, "{query} → {page}");
    (codes(&page), page["next"].clone())
}

#[tokio::test]
async fn a_list_is_newest_first_and_filtered_as_asked() {
    let service = service().await;
    let token = public::client(&service, &["spools:read"]).await.token;
    let Three {
        rack,
        tagged,
        loose,
        finished,
    } = three(&service).await;
    let read = |query: String| {
        let service = &service;
        let token = token.clone();
        async move { listed(service, &token, &query).await.0 }
    };

    let (all, next) = listed(&service, &token, "").await;
    assert_eq!(all, [finished.as_str(), loose.as_str(), tagged.as_str()]);
    assert_eq!(next, Value::Null);
    assert_eq!(read("?state=used_up".into()).await, [finished.as_str()]);
    assert_eq!(
        read("?state=in_stock".into()).await,
        [loose.as_str(), tagged.as_str()]
    );
    let on_rack = format!("?place={}", rack.to_lowercase());
    assert_eq!(read(on_rack).await, [tagged.as_str()]);
    assert_eq!(read(format!("?color_id={BASIC_RED}")).await.len(), 3);
    assert_eq!(read("?tag=04a219b25c6180".into()).await, [tagged.as_str()]);
    assert_eq!(
        read("?place=&material=%20".into()).await.len(),
        3,
        "blank is left out"
    );

    let path = format!("/api/filament/spools/{loose}/details");
    let edit = json!({ "filament.material": "PLA-CF" });
    let (status, body) = service.send(Method::PATCH, &path, Some(edit)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        read("?material=pla".into()).await,
        [finished.as_str(), tagged.as_str()]
    );
    assert_eq!(read("?material=pla-cf".into()).await, [loose.as_str()]);
    assert!(read("?material=PETG".into()).await.is_empty());

    let used = uuid::Uuid::new_v4();
    crate::owner_sql!(&service.pool, |pool| {
        let mut change = pool.begin().await.expect("begin");
        sqlx::query(
            "insert into places (id, code, kind, name) values ($1, 'UZD', 'used', 'Used up')",
        )
        .bind(used)
        .execute(&mut *change)
        .await
        .expect("used-up place");
        sqlx::query("update spools set place_id = $1 where code = $2")
            .bind(used)
            .bind(&finished)
            .execute(&mut *change)
            .await
            .expect("place the finished spool");
        change.commit().await.expect("commit");
    });
    assert!(
        read("?place=UZD".into()).await.is_empty(),
        "the used-up place is not a place"
    );
}

#[tokio::test]
async fn a_list_pages_with_its_cursor_and_names_each_wrong_parameter() {
    let service = service().await;
    let token = public::client(&service, &["spools:read"]).await.token;
    let Three {
        tagged,
        loose,
        finished,
        ..
    } = three(&service).await;

    let (first, next) = listed(&service, &token, "?limit=2").await;
    assert_eq!(first, [finished.as_str(), loose.as_str()]);
    let cursor = next.as_str().unwrap_or_default().to_string();
    let (second, next) = listed(&service, &token, &format!("?limit=2&cursor={cursor}")).await;
    assert_eq!(second, [tagged.as_str()]);
    assert_eq!(next, Value::Null);
    let (paged, next) = listed(&service, &token, "?material=PLA&limit=1").await;
    assert_eq!(paged, [finished.as_str()]);
    assert!(next.is_string(), "{next}");

    let wrong = format!("{LIST}?state=gone&limit=0&removed=maybe&tag=::");
    let (status, problem) = public::get(&service, Some(&token), LIST, &wrong).await;
    assert_eq!(status, 422, "{problem}");
    let mut named: Vec<&str> = problem["errors"]
        .as_array()
        .map(|errors| {
            errors
                .iter()
                .filter_map(|error| error["pointer"].as_str())
                .collect()
        })
        .unwrap_or_default();
    named.sort_unstable();
    assert_eq!(
        named,
        ["#/limit", "#/removed", "#/state", "#/tag"],
        "{problem}"
    );
}

#[tokio::test]
async fn a_spool_without_a_copy_of_its_color_reads_what_is_known() {
    let service = service().await;
    let reader = public::client(&service, &["spools:read"]).await;
    let rack = shelf(&service, "Shelf A").await;
    let code = red(&service, &rack).await;
    crate::owner_sql!(
        &service.pool,
        sqlx::query("update spools set details = null where code = $1").bind(&code),
        execute
    )
    .expect("clear the copied details");

    let path = format!("/spools/{code}");
    let (status, spool) = public::get(&service, Some(&reader.token), ONE, &path).await;
    assert_eq!(status, 200, "{spool}");
    let filament = &spool["filament"];
    assert_eq!(filament["color_id"], BASIC_RED);
    assert_eq!(filament["brand"], Value::Null);
    assert_eq!(filament["color"], json!({ "name": null, "hex": [] }));
    assert_eq!(filament["diameter"], Value::Null);
    assert_eq!(
        filament["nozzle_temperature"],
        json!({ "min": null, "max": null })
    );
    assert_eq!(
        spool["amount"]["remaining"],
        json!({ "value": 812.4, "unit": "g" })
    );
}
