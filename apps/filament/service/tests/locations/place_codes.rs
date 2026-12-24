//! Place codes (ADR 0021: three characters that name a place in every request and answer, on its
//! label and in its address): each new place gets its own, a place is read by its code in any
//! case, its id never leaves the service, and a deleted place's code is never another's.

use crate::support;

use serde_json::Value;
use serde_json::json;
use support::Service;
use support::service;

/// Three capital letters and digits, without 0, O, 1, I and L.
fn is_code(code: &str) -> bool {
    code.len() == 3
        && code
            .chars()
            .all(|c| "ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(c))
}

/// Adds a dryer named `name` and answers its code.
async fn dryer(service: &Service, name: &str) -> String {
    let (status, body) = service
        .post(
            "/api/filament/places",
            json!({ "name": name, "kind": "dryer" }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    assert!(body.get("id").is_none(), "{body}");
    let code = body["code"].as_str().unwrap_or_default();
    assert_eq!(code.len(), 3, "{body}");
    code.to_string()
}

#[tokio::test]
async fn each_new_place_gets_its_own_code_of_the_codes_alphabet() {
    let service = service().await;
    let mut codes = Vec::new();
    for n in 0..50 {
        codes.push(dryer(&service, &format!("Dryer {n}")).await);
    }
    assert!(codes.iter().all(|code| is_code(code)), "{codes:?}");
    let mut distinct = codes.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), codes.len(), "no two places share a code");

    let taken = crate::owner_sql!(
        &service.pool,
        sqlx::query("update places set code = $1 where code = $2")
            .bind(&codes[0])
            .bind(&codes[1]),
        execute
    );
    assert!(taken.is_err(), "a code is one place's");
    let misshapen = crate::owner_sql!(
        &service.pool,
        sqlx::query("update places set code = 'R0K' where code = $1").bind(&codes[0]),
        execute
    );
    assert!(misshapen.is_err(), "0 is not in a code's alphabet");
}

#[tokio::test]
async fn a_place_is_named_by_its_code_and_read_by_it_in_any_case() {
    let service = service().await;
    let code = dryer(&service, "Sunlu S4").await;

    let places = service.get("/api/filament/places").await;
    let card = places["places"]
        .as_array()
        .expect("places")
        .iter()
        .find(|place| place["code"] == code.as_str())
        .expect("the dryer");
    assert!(card.get("id").is_none(), "{card}");

    for key in [code.clone(), code.to_lowercase()] {
        let (status, one) = service
            .send(
                reqwest::Method::GET,
                &format!("/api/filament/places/{key}"),
                None,
            )
            .await;
        assert_eq!(status, 200, "{key}: {one}");
        assert_eq!(one["place"]["code"], code.as_str());
        assert!(one["place"].get("id").is_none(), "{one}");
    }
    let id: uuid::Uuid = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select id from places where code = $1").bind(&code),
        fetch_one
    )
    .expect("id");
    let (status, _) = service
        .send(
            reqwest::Method::GET,
            &format!("/api/filament/places/{id}"),
            None,
        )
        .await;
    assert_eq!(status, 404, "the id is not an address");
}

#[tokio::test]
async fn a_deleted_places_code_is_never_another_places() {
    let service = service().await;
    let deleted = dryer(&service, "Old dryer").await;
    let kept = dryer(&service, "Sunlu S4").await;
    let (status, body): (u16, Value) = service
        .send(
            reqwest::Method::DELETE,
            &format!("/api/filament/places/{deleted}"),
            None,
        )
        .await;
    assert_eq!(status, 204, "{body}");

    let reused = crate::owner_sql!(
        &service.pool,
        sqlx::query("update places set code = $1 where code = $2")
            .bind(&deleted)
            .bind(&kept),
        execute
    );

    assert!(reused.is_err(), "{deleted} was a deleted place's");
    let retired: Vec<String> = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select code from retired_place_codes"),
        fetch_all
    )
    .expect("retired");
    assert_eq!(retired, vec![deleted.clone()]);
    let (status, _) = service
        .send(
            reqwest::Method::GET,
            &format!("/api/filament/places/{deleted}"),
            None,
        )
        .await;
    assert_eq!(status, 404, "an old label of a deleted place opens nothing");
}
