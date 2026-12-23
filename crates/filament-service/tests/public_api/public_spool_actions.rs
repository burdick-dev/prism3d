//! What a client does to a spool through the public API (#123 step 6, ADR 0021): mark it used up
//! and bring it back, add and take off its NFC tags, move it and return it home. Each needs its
//! scope, sends and answers what the contract describes, and is refused in the API's own format.

use crate::support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::public;
use support::service;

const USED_UP: &str = "/spools/{code}/used-up";
const IN_STOCK: &str = "/spools/{code}/in-stock";
const TAGS: &str = "/spools/{code}/tags";
const TAG: &str = "/spools/{code}/tags/{tag_id}";
const MOVE: &str = "/spools/{code}/move";
const RETURN: &str = "/spools/{code}/return";

/// A full spool of Basic Red in no place.
async fn spool(service: &Service) -> String {
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "refill",
        }))
        .await
}

/// Adds a place of `kind` and answers its code.
async fn place(service: &Service, form: Value) -> String {
    let (status, body) = service.post("/api/filament/places", form).await;
    assert_eq!(status, 201, "{body}");
    body["code"].as_str().unwrap_or_default().to_string()
}

/// A `POST` of `body` to the operation at `template` for spool `code`, checked against the
/// contract both ways. An operation that takes no body is sent `null`, which sends none.
async fn post(
    service: &Service,
    token: &str,
    (template, code): (&str, &str),
    body: Value,
) -> (u16, Value) {
    let path = template.replace("{code}", code);
    let body = (!body.is_null()).then_some((body, true));
    public::send(service, token, Method::POST, (template, &path), body).await
}

/// The same, with a body the contract does not describe, sent to be refused.
async fn post_wrong(
    service: &Service,
    token: &str,
    (template, code): (&str, &str),
    body: Value,
) -> (u16, Value) {
    let path = template.replace("{code}", code);
    let call = public::Call::new(Method::POST, template, &path).wrong_body(body);
    let answer = public::call(service, token, call).await;
    (answer.status, answer.body)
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

#[tokio::test]
async fn each_action_needs_its_scope() {
    let service = service().await;
    let code = spool(&service).await;
    let reader = public::client(&service, &["spools:read", "places:read"]).await;
    let writer = public::client(&service, &["spools:write"]).await;
    let left = json!({ "remaining": { "value": 100, "unit": "g" } });

    for (template, body) in [
        (USED_UP, Value::Null),
        (TAGS, json!({ "kind": "nfc", "value": "04:FF" })),
        (MOVE, json!({ "place": null })),
    ] {
        let (status, problem) = post(&service, &reader.token, (template, &code), body).await;
        assert_eq!(status, 403, "{template}: {problem}");
    }
    let path = IN_STOCK.replace("{code}", &code);
    let restock = public::Call::new(Method::POST, IN_STOCK, &path).body(left);
    let refused = public::call(&service, &writer.token, restock).await;
    assert_eq!(refused.status, 403, "{}", refused.body);
    assert_eq!(refused.body["type"], "urn:prism3d:problem:scope");
    assert_eq!(
        refused.header("www-authenticate"),
        r#"Bearer error="insufficient_scope", scope="condition:write""#
    );
    let (status, problem) = post(&service, &writer.token, (RETURN, &code), Value::Null).await;
    assert_eq!(status, 403, "{problem}");
    let (status, _) = post(&service, &writer.token, (USED_UP, "ZZZZZ"), Value::Null).await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn a_spool_is_marked_used_up_and_brought_back_with_what_is_left() {
    let service = service().await;
    let code = spool(&service).await;
    let client = public::client(&service, &["spools:write", "condition:write"]).await;
    let token = client.token.as_str();

    let (status, used) = post(&service, token, (USED_UP, &code), Value::Null).await;
    assert_eq!(status, 200, "{used}");
    assert_eq!(used["state"], "used_up");
    assert_eq!(
        used["amount"]["remaining"],
        json!({ "value": 0.0, "unit": "g" })
    );
    let (status, problem) = post(&service, token, (USED_UP, &code), Value::Null).await;
    assert_eq!(status, 409, "{problem}");
    assert_eq!(problem["type"], "urn:prism3d:problem:state");

    let wrong = json!({ "remaining": { "value": 1, "unit": "m" } });
    let (status, problem) = post_wrong(&service, token, (IN_STOCK, &code), wrong).await;
    assert_eq!(status, 422, "{problem}");
    assert_eq!(pointers(&problem), ["#/remaining"]);
    let heavy = json!({ "remaining": { "value": 1e30, "unit": "g" } });
    let (status, problem) = post_wrong(&service, token, (IN_STOCK, &code), heavy).await;
    assert_eq!(status, 422, "{problem}");
    assert_eq!(pointers(&problem), ["#/remaining"]);
    let path = IN_STOCK.replace("{code}", &code) + "?units=weight:kg";
    let left = json!({ "remaining": { "value": 0.25, "unit": "kg" } });
    let (status, back) = public::send(
        &service,
        token,
        Method::POST,
        (IN_STOCK, &path),
        Some((left.clone(), true)),
    )
    .await;
    assert_eq!(status, 200, "{back}");
    assert_eq!(back["state"], "in_stock");
    assert_eq!(
        back["amount"]["remaining"],
        json!({ "value": 0.25, "unit": "kg" })
    );
    let (status, problem) = post(&service, token, (IN_STOCK, &code), left).await;
    assert_eq!(status, 409, "{problem}");
}

#[tokio::test]
async fn an_nfc_tag_is_added_once_and_taken_off() {
    let service = service().await;
    let code = spool(&service).await;
    let other = spool(&service).await;
    let client = public::client(&service, &["spools:write", "spools:read"]).await;
    let token = client.token.as_str();
    let tag = json!({ "kind": "nfc", "value": "04:A2:19:B2:5C:61:80" });

    let (status, added) = post(&service, token, (TAGS, &code), tag.clone()).await;
    assert_eq!(status, 201, "{added}");
    assert_eq!(added["kind"], "nfc");
    assert_eq!(added["value"], "04:A2:19:B2:5C:61:80");
    let (status, problem) = post(&service, token, (TAGS, &other), tag).await;
    assert_eq!(status, 409, "the same tag on another spool: {problem}");
    let rfid = json!({ "kind": "bambu_rfid", "value": "" });
    let (status, problem) = post_wrong(&service, token, (TAGS, &other), rfid).await;
    assert_eq!(status, 422, "{problem}");
    assert_eq!(pointers(&problem), ["#/kind", "#/value"]);

    let id = added["id"].as_str().unwrap_or_default();
    let path = TAG.replace("{code}", &code).replace("{tag_id}", id);
    let (status, body) = public::send(&service, token, Method::DELETE, (TAG, &path), None).await;
    assert_eq!(status, 204, "{body}");
    let (_, spool) = public::get(
        &service,
        Some(token),
        "/spools/{code}",
        &format!("/spools/{code}"),
    )
    .await;
    assert_eq!(spool["tags"], json!([]));
    let (status, _) = public::send(&service, token, Method::DELETE, (TAG, &path), None).await;
    assert_eq!(
        status, 404,
        "a tag taken off is not there to take off again"
    );
    let not_an_id = TAG.replace("{code}", &code).replace("{tag_id}", "nope");
    let (status, _) = public::send(&service, token, Method::DELETE, (TAG, &not_an_id), None).await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn a_spool_moves_to_a_spot_and_returns_home() {
    let service = service().await;
    let code = spool(&service).await;
    let client = public::client(&service, &["places:write"]).await;
    let token = client.token.as_str();
    let shelf = place(
        &service,
        json!({ "name": "Shelf A", "kind": "shelf", "columns": 3, "rows": 2 }),
    )
    .await;
    let dryer = place(&service, json!({ "name": "Sunlu S4", "kind": "dryer" })).await;

    let (status, problem) = post(&service, token, (RETURN, &code), Value::Null).await;
    assert_eq!(status, 409, "a spool with no home: {problem}");
    let to_shelf = json!({ "place": { "code": shelf.to_lowercase(), "column": 2, "row": 1 } });
    let (status, moved) = post_wrong(&service, token, (MOVE, &code), to_shelf).await;
    assert_eq!(status, 200, "a code is read in any case: {moved}");
    let spot = json!({ "column": 2, "row": 1, "position": null });
    assert_eq!(
        moved["place"],
        json!({ "code": shelf, "name": "Shelf A", "spot": spot })
    );
    assert_eq!(moved["home"]["code"], shelf);

    let (status, dried) = post(
        &service,
        token,
        (MOVE, &code),
        json!({ "place": { "code": dryer } }),
    )
    .await;
    assert_eq!(status, 200, "{dried}");
    assert_eq!(dried["place"]["code"], dryer);
    assert_eq!(dried["home"]["code"], shelf);
    let (status, home) = post(&service, token, (RETURN, &code), Value::Null).await;
    assert_eq!(status, 200, "{home}");
    assert_eq!(home["place"]["spot"], spot);
    let (status, out) = post(&service, token, (MOVE, &code), json!({ "place": null })).await;
    assert_eq!(status, 200, "{out}");
    assert_eq!(out["place"], Value::Null);

    let (status, problem) = post(
        &service,
        token,
        (MOVE, &code),
        json!({ "place": { "code": "ZZZ" } }),
    )
    .await;
    assert_eq!(status, 422, "{problem}");
    let wrong = json!({ "place": { "code": shelf, "column": 0 } });
    let (status, problem) = post_wrong(&service, token, (MOVE, &code), wrong).await;
    assert_eq!(status, 422, "{problem}");
    assert_eq!(pointers(&problem), ["#/place/column"]);
    let (status, problem) = post_wrong(&service, token, (MOVE, &code), json!({})).await;
    assert_eq!(status, 422, "{problem}");
    assert_eq!(pointers(&problem), ["#/place"]);
}
