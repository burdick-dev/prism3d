//! Reviewing a purchase from its invoice or order email (ADR 0026):
//! the service reads the file, matches its lines, notes spools already added from the same order,
//! and stores nothing. The order email is invented, laid out as Bambu Lab's US store's.

use crate::support;

use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::Service;
use support::service;

const REVIEW: &str = "/api/filament/invoices/review";

const EMAIL: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../crates/filament/tests/fixtures/invoices/bambu-us-order.eml"
));

async fn send(service: &Service, file: &[u8], kind: &str) -> (u16, Value) {
    let response = support::workshop_client("member")
        .post(service.url(REVIEW))
        .header("content-type", kind)
        .body(file.to_vec())
        .send()
        .await
        .expect("request");
    let status = response.status().as_u16();
    (status, response.json().await.unwrap_or(Value::Null))
}

async fn review(service: &Service, file: &[u8]) -> (u16, Value) {
    send(service, file, "application/octet-stream").await
}

async fn spools(service: &Service) -> i64 {
    crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select count(*) from spools"),
        fetch_one
    )
    .expect("count")
}

#[tokio::test]
async fn an_order_email_is_reviewed_line_by_line_and_nothing_is_stored() {
    let service = service().await;
    let (status, body) = review(&service, EMAIL).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["order"],
        json!({
            "seller": "Bambu Lab",
            "order_number": "us000000000000000001",
            "bought_on": "2026-12-13",
            "currency": "USD",
        })
    );
    let lines = body["lines"].as_array().expect("lines");
    let kinds: Vec<&str> = lines
        .iter()
        .map(|line| line["match"]["kind"].as_str().expect("kind"))
        .collect();
    assert_eq!(kinds, ["matched", "unmatched", "not_filament", "unmatched"]);
    assert_eq!(lines[0]["match"]["color"]["id"], BASIC_RED);
    assert_eq!(
        (&lines[0]["spools"], &lines[0]["price_each"]),
        (&json!(3), &json!(13.32))
    );
    assert_eq!(
        lines[1]["price_each"],
        json!(20.8),
        "$41.59 for two rounds up"
    );
    assert_eq!(
        (&lines[3]["gift"], &lines[3]["price_each"]),
        (&json!(true), &json!(0.0))
    );
    assert_eq!(body["spools"], 6);
    assert_eq!(body["repeat"], Value::Null);
    assert_eq!(spools(&service).await, 0, "a review stores nothing");
}

#[tokio::test]
async fn an_order_already_added_is_noted_with_when_and_how_many() {
    let service = service().await;
    for _ in 0..2 {
        service
            .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "refill" }))
            .await;
    }
    let added_at = chrono::DateTime::parse_from_rfc3339("2026-12-13T12:00:00Z")
        .unwrap()
        .to_utc();
    crate::owner_sql!(
        &service.pool,
        |time| sqlx::query(
            "update spools set seller = 'bambu lab ', order_number = 'us000000000000000001', created_at = $1",
        )
        .bind(time(added_at)),
        execute
    )
    .expect("bought under the order");
    let (status, body) = review(&service, EMAIL).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["repeat"]["spools"], 2);
    assert_eq!(body["repeat"]["added_on"], "2026-12-13");
}

#[tokio::test]
async fn an_unreadable_order_history_does_not_look_like_a_first_purchase() {
    let service = service().await;
    service
        .add(json!({
            "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "refill",
            "seller": "Bambu Lab", "order_number": "us000000000000000001",
        }))
        .await;
    crate::owner_sql!(
        &service.pool,
        sqlx::query("alter table spools rename to unavailable_spools"),
        execute
    )
    .unwrap();
    let (status, body) = review(&service, EMAIL).await;
    assert_eq!(status, 500, "{body}");

    crate::owner_sql!(
        &service.pool,
        sqlx::query("alter table unavailable_spools rename to spools"),
        execute
    )
    .unwrap();
    let (status, body) = review(&service, EMAIL).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["repeat"]["spools"], 1);
    assert_eq!(spools(&service).await, 1, "a review stores nothing");
}

#[tokio::test]
async fn files_no_parser_reads_and_files_that_are_not_invoices_are_answered_with_a_code() {
    let service = service().await;
    let (status, body) = review(&service, b"\x89PNG\r\n\x1a\n a photo").await;
    assert_eq!(
        (status, &body["code"], &body["kind"]),
        (422, &json!("no_parser"), &json!("image"))
    );
    let other = b"From: Shop <orders@shop.example>\r\nSubject: Your order\r\n\r\nThanks";
    let (status, body) = review(&service, other).await;
    assert_eq!((status, &body["kind"]), (422, &json!("email")));
    let (status, body) = review(&service, b"name,color\nPLA,Red\n").await;
    assert_eq!((status, &body["code"]), (422, &json!("not_supported")));
    let (status, body) = review(&service, b"%PDF-1.7 broken").await;
    assert_eq!((status, &body["code"]), (422, &json!("unreadable")));
    for over in [1, 1024] {
        let large = vec![b'%'; filament::invoice::MAX_FILE + over];
        let (status, body) = review(&service, &large).await;
        assert_eq!((status, &body["code"]), (422, &json!("too_large")));
    }
}

#[tokio::test]
async fn a_file_sent_as_a_form_or_text_is_turned_away_and_one_sent_as_bytes_is_read() {
    let service = service().await;
    let (status, _) = send(&service, EMAIL, "text/plain").await;
    assert_eq!(status, 415);
    let (status, _) = send(&service, EMAIL, "Application/Octet-Stream").await;
    assert_eq!(status, 200, "a media type is the same in any case");
    let (status, _) = send(&service, EMAIL, "multipart/form-data; boundary=x").await;
    assert_eq!(status, 415);
}

async fn review_found(service: &Service, found: Value) -> (u16, Value) {
    let response = support::workshop_client("member")
        .post(service.url("/api/filament/invoices/review/found"))
        .json(&found)
        .send()
        .await
        .expect("request");
    let status = response.status().as_u16();
    (status, response.json().await.unwrap_or(Value::Null))
}

fn found(purchase: bool, lines: Value) -> Value {
    json!({ "purchase": purchase, "seller": "Bambu Lab Store", "order_number": "A-1",
            "order_date": null, "invoice_date": "2026-12-02", "currency": "usd", "lines": lines })
}

#[tokio::test]
async fn what_a_model_found_is_reviewed_as_a_parsed_invoice_is() {
    let service = service().await;
    let red = json!({ "name": "PLA Basic", "detail": "Red", "sku": null, "quantity": 2,
        "total": 39.98, "gift": false, "filament": { "brand": "Bambu Lab",
        "product": "PLA Basic", "color": "Red", "code": "10200", "bought_as": "spool",
        "net_grams": 1000, "pack": null, "bundle": false } });
    let (status, body) = review_found(&service, found(true, json!([red]))).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["vendor"], Value::Null);
    assert_eq!(
        body["order"],
        json!({ "seller": "Bambu Lab Store", "order_number": "A-1",
                "bought_on": "2026-12-02", "currency": "USD" })
    );
    assert_eq!(body["lines"][0]["match"]["color"]["id"], BASIC_RED);
    assert_eq!(body["lines"][0]["price_each"], json!(19.99));
    assert_eq!(body["spools"], 2);
    assert_eq!(spools(&service).await, 0, "a review stores nothing");
}

#[tokio::test]
async fn a_model_that_found_no_invoice_is_answered_with_a_code() {
    let service = service().await;
    let (status, body) = review_found(&service, found(false, json!([]))).await;
    assert_eq!((status, &body["code"]), (422, &json!("no_purchase")));
    let (status, body) = review_found(&service, found(true, json!([]))).await;
    assert_eq!((status, &body["code"]), (422, &json!("no_items")));
    let (status, _) = review_found(&service, json!({ "lines": "none" })).await;
    assert_eq!(status, 422);
}
