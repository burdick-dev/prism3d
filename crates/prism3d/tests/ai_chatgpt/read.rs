//! A ChatGPT plan's model reads an invoice through the plan's own route, streamed, and says when
//! the plan's usage is used up.

use reqwest::Method;
use reqwest::StatusCode;
use serde_json::Value;
use serde_json::json;

use crate::common;

async fn read(workshop: &crate::Workshop, cookie: &str) -> (StatusCode, Value) {
    let response = common::client()
        .post(format!("{}/invoices/read?model=preferred", workshop.url))
        .header("cookie", cookie)
        .header("content-type", "application/octet-stream")
        .body(b"\x89PNG\r\n\x1a\n a receipt".to_vec())
        .send()
        .await
        .expect("send");
    (
        response.status(),
        response.json().await.unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn a_plans_model_reads_an_invoice_until_its_usage_is_used_up() {
    let (_db, workshop, ada) = crate::signed_in().await;
    let connected = workshop.connected(&ada, "plan").await;
    for (model, expected) in [
        ("gpt-5.5", StatusCode::OK),
        ("spent", StatusCode::BAD_GATEWAY),
    ] {
        let picks = json!({ "preferred": { "provider": connected["id"], "model": model } });
        let (status, _) = workshop
            .send(&ada, Method::PUT, "/models/invoice", Some(picks))
            .await;
        assert_eq!(status, StatusCode::OK);
        let (status, read) = read(&workshop, &ada).await;
        assert_eq!(status, expected, "{model}: {read}");
        if status == StatusCode::OK {
            assert_eq!(read["found"]["seller"], "Polymaker");
        } else {
            assert_eq!(read["code"], "usage_limit");
        }
    }
}
