use reqwest::{StatusCode, header};
use serde_json::{Value, json};

use super::{Workshop, common, fake};

#[tokio::test]
async fn disconnect_while_prusa_is_replying_discards_the_printer_list() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let saved = workshop.connect(ada, "Home", "home").await;
    workshop.prusa.offer_printers(json!({
        "structuredContent":{"items":[{"id":123,"name":"Private printer"}]}
    }));
    workshop.prusa.pause_next_listing();
    let listing = workshop.post(ada, "printers", saved.target());
    let disconnect = async {
        tokio::time::timeout(
            std::time::Duration::from_secs(4),
            workshop.prusa.waiting.notified(),
        )
        .await
        .expect("printer_list reached the fixture");
        workshop
            .action(ada, "disconnect", &saved, StatusCode::NO_CONTENT)
            .await;
        workshop.prusa.resume.notify_one();
    };
    let (reply, ()) = tokio::join!(listing, disconnect);
    assert_eq!(reply.status(), StatusCode::CONFLICT);
    assert!(!reply.text().await.unwrap().contains("Private printer")); // allow-text-assert: the list is absent
    assert!(workshop.status(ada).await.connections.is_empty());
}

#[tokio::test]
async fn discovery_reads_only_the_selected_grant_and_never_adds_a_printer() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let grace = common::add_profile(&db.host_pool, "Grace").await;
    workshop.prusa.offer_printers(json!({"structuredContent":{
        "items":[
            {"id":"first","name":"Desk","model":"XL","online":true,"state":"IDLE","serial_number":fake::PRIVATE,
             "firmware":fake::PRIVATE,"bed_temperature_c":21.5,"progress_percent":42},
            {"id":7,"name":"Lab","organization_id":42,"online":false,"job":{"name":fake::PRIVATE}}
        ],
        "total":3, "owner":fake::PRIVATE
    }}));
    workshop.connect(ada, "Home", "home").await;
    let lab = workshop.connect(ada, "Lab", "lab").await;
    let other = workshop.connect(grace, "Lab", "lab.grace").await;
    assert!(workshop.prusa.calls().listed.is_empty());
    workshop
        .action(grace, "printers", &lab, StatusCode::CONFLICT)
        .await;
    let mut forged = lab.target();
    forged["organization_id"] = json!(42);
    assert_eq!(
        workshop.post(ada, "printers", forged).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let response = workshop.post(ada, "printers", lab.target()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({
            "printers":[
                {"id":"first","organization_id":null,"name":"Desk","model":"XL","online":true,"state":"IDLE"},
                {"id":"7","organization_id":"42","name":"Lab","model":null,"online":false,"state":null}
            ],"truncated":true
        })
    );
    assert_eq!(
        workshop.prusa.calls().listed,
        [format!("Bearer {}lab", fake::PRIVATE)]
    );
    assert_eq!(workshop.only_account(grace).await, other);
    let count: i64 = machines_query!(
        &db.pool,
        query_scalar,
        fetch_one,
        "select count(*) from printers"
    )
    .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn the_wrong_identity_never_reads_printers_or_inherits_the_previous_connection() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let saved = workshop.connect(ada, "Home", "home").await;
    workshop
        .prusa
        .offer_printers(json!({"structuredContent":{"items":[]}}));
    workshop.prusa.change_identity("someone-else");
    workshop
        .action(ada, "printers", &saved, StatusCode::CONFLICT)
        .await;
    assert!(workshop.prusa.calls().listed.is_empty());
    assert_eq!(workshop.only_account(ada).await.status, "expired");
}

#[tokio::test]
async fn a_listing_that_is_not_the_json_it_claims_to_be_fails_and_keeps_the_account() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let saved = workshop.connect(ada, "Home", "home").await;
    workshop
        .prusa
        .offer_printers(json!({"structuredContent":{"items":[]}}));
    workshop.prusa.garble_next_listing();
    workshop
        .action(ada, "printers", &saved, StatusCode::BAD_GATEWAY)
        .await;
    assert_eq!(workshop.only_account(ada).await, saved);
    // The next listing is read, so the failure was the garbled answer.
    workshop
        .action(ada, "printers", &saved, StatusCode::OK)
        .await;
}

#[tokio::test]
async fn a_missing_tool_or_failed_discovery_does_not_disconnect_the_account() {
    let db = common::database().await;
    let workshop = Workshop::new(&db).await;
    let ada = common::add_profile(&db.host_pool, "Ada").await;
    let saved = workshop.connect(ada, "Home", "home").await;
    workshop
        .action(ada, "printers", &saved, StatusCode::BAD_GATEWAY)
        .await;
    assert!(workshop.prusa.calls().listed.is_empty());
    for payload in [
        json!({"isError":true,"content":[{"type":"text","text":fake::PRIVATE}]}),
        json!({"structuredContent":{"items":[{"name":"no identifier"}]}}),
        json!({"structuredContent":{"items":false}}),
    ] {
        workshop.prusa.offer_printers(payload);
        workshop
            .action(ada, "printers", &saved, StatusCode::BAD_GATEWAY)
            .await;
        assert_eq!(workshop.only_account(ada).await, saved);
    }
    workshop
        .prusa
        .offer_printers(json!({"content":[{"type":"text","text":"{\"items\":[]}"}]}));
    for (status, expected) in [
        (StatusCode::UNAUTHORIZED, StatusCode::BAD_GATEWAY),
        (StatusCode::TOO_MANY_REQUESTS, StatusCode::TOO_MANY_REQUESTS),
    ] {
        workshop.prusa.reject_listing(status);
        workshop.action(ada, "printers", &saved, expected).await;
        assert_eq!(workshop.only_account(ada).await, saved);
    }
    let response = workshop.post(ada, "printers", saved.target()).await;
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"printers":[],"truncated":false})
    );
    workshop
        .action(ada, "test", &saved, StatusCode::NO_CONTENT)
        .await;
}
