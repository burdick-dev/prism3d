//! Place codes (ADR 0021: three characters on a place's label and in its address): every place
//! already here gets one when the service upgrades, each new place gets its own, a deleted place's
//! code is never another's, and the addresses printed with a place's id still open it.

// These tests need only part of the shared service helper.
#[allow(dead_code)]
mod support;

use filament_service::MIGRATION_HISTORY;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;
use support::Service;
use support::service;
use support::service_on;

/// Three capital letters and digits, without 0, O, 1, I and L.
fn is_code(code: &str) -> bool {
    code.len() == 3
        && code
            .chars()
            .all(|c| "ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(c))
}

async fn codes(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar("select code from places order by id")
        .fetch_all(pool)
        .await
        .expect("codes")
}

/// Adds a dryer named `name` and answers its id.
async fn dryer(service: &Service, name: &str) -> String {
    let (status, body) = service
        .post(
            "/api/filament/places",
            json!({ "name": name, "kind": "dryer" }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    body["id"].as_str().expect("id").to_string()
}

async fn code_of(service: &Service, id: &str) -> String {
    sqlx::query_scalar("select code from places where id = $1::uuid")
        .bind(id)
        .fetch_one(&service.pool)
        .await
        .expect("code")
}

#[tokio::test]
async fn every_place_already_here_gets_its_own_code_and_so_does_each_new_one() {
    let postgres = test_support::migrated_by_prism3d().await;
    let mut before = sqlx::migrate!("./migrations");
    before.dangerous_set_table_name(MIGRATION_HISTORY);
    before
        .run_to(21, &postgres.pool)
        .await
        .expect("migrations to 0021");
    sqlx::query(
        "insert into places (id, kind, name) \
         select gen_random_uuid(), 'dryer', 'Dryer ' || n from generate_series(1, 300) n",
    )
    .execute(&postgres.pool)
    .await
    .expect("places");
    let service = service_on(postgres).await;

    let before = codes(&service.pool).await;
    assert_eq!(before.len(), 300);
    assert!(before.iter().all(|code| is_code(code)), "{before:?}");
    let mut distinct = before.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), 300, "no two places share a code");

    let added = code_of(&service, &dryer(&service, "Sunlu S4").await).await;
    assert!(is_code(&added), "{added}");
    assert!(!before.contains(&added), "{added} is already a place's");
    let taken = sqlx::query("update places set code = $1 where code = $2")
        .bind(&before[0])
        .bind(&added)
        .execute(&service.pool)
        .await;
    assert!(taken.is_err(), "a code is one place's");
    let misshapen = sqlx::query("update places set code = 'R0K' where code = $1")
        .bind(&added)
        .execute(&service.pool)
        .await;
    assert!(misshapen.is_err(), "0 is not in a code's alphabet");
}

#[tokio::test]
async fn a_place_is_read_by_its_code_in_any_case_or_by_its_id() {
    let service = service().await;
    let id = dryer(&service, "Sunlu S4").await;
    let code = code_of(&service, &id).await;

    let places = service.get("/api/filament/places").await;
    let card = places["places"]
        .as_array()
        .expect("places")
        .iter()
        .find(|place| place["id"] == id.as_str())
        .expect("the dryer");
    assert_eq!(card["code"], code.as_str());

    for key in [code.clone(), code.to_lowercase(), id.clone()] {
        let (status, one) = service
            .send(
                reqwest::Method::GET,
                &format!("/api/filament/places/{key}"),
                None,
            )
            .await;
        assert_eq!(status, 200, "{key}: {one}");
        assert_eq!(one["place"]["id"], id.as_str());
        assert_eq!(one["place"]["code"], code.as_str());
    }
    let (status, _) = service
        .send(reqwest::Method::GET, "/api/filament/places/ZZZ", None)
        .await;
    assert_eq!(status, 404, "a code no place has");
}

#[tokio::test]
async fn a_place_address_with_its_id_opens_it_by_its_code() {
    let service = service().await;
    let id = dryer(&service, "Sunlu S4").await;
    let code = code_of(&service, &id).await;

    // A place label printed with the id, and a page saved with one, keep working.
    assert_eq!(
        service.visit(&format!("/filament/places/{id}")).await,
        (307, Some(format!("/filament/places/{code}")))
    );
    assert_eq!(
        service
            .visit(&format!("/filament/places/{id}?material=PLA"))
            .await,
        (307, Some(format!("/filament/places/{code}?material=PLA")))
    );
    // A code is the app's page, and so is an id no place has; without a build, that is 404.
    assert_eq!(
        service.visit(&format!("/filament/places/{code}")).await,
        (404, None)
    );
    let nobody = uuid::Uuid::new_v4();
    assert_eq!(
        service.visit(&format!("/filament/places/{nobody}")).await,
        (404, None)
    );
}

#[tokio::test]
async fn a_deleted_places_code_is_never_another_places() {
    let service = service().await;
    let deleted = dryer(&service, "Old dryer").await;
    let deleted_code = code_of(&service, &deleted).await;
    let kept = dryer(&service, "Sunlu S4").await;
    let (status, body): (u16, Value) = service
        .send(
            reqwest::Method::DELETE,
            &format!("/api/filament/places/{deleted}"),
            None,
        )
        .await;
    assert_eq!(status, 204, "{body}");

    let reused = sqlx::query("update places set code = $1 where id = $2::uuid")
        .bind(&deleted_code)
        .bind(&kept)
        .execute(&service.pool)
        .await;

    assert!(reused.is_err(), "{deleted_code} was a deleted place's");
    let retired: Vec<String> = sqlx::query_scalar("select code from retired_place_codes")
        .fetch_all(&service.pool)
        .await
        .expect("retired");
    assert_eq!(retired, vec![deleted_code.clone()]);
    let (status, _) = service
        .send(
            reqwest::Method::GET,
            &format!("/api/filament/places/{deleted_code}"),
            None,
        )
        .await;
    assert_eq!(status, 404, "an old label of a deleted place opens nothing");
}
