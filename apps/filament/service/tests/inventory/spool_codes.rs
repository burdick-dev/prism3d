//! Spool codes (the five characters on a label and in a spool's address, in place of its
//! number): each spool gets its own code, and addresses printed with a number still open it.

use crate::support;

use filament_service::Database;
use serde_json::json;
use support::BASIC_RED;
use support::OwnerDatabase;
use support::service;
use support::service_on;
use uuid::Uuid;

/// Five capital letters and digits, without 0, O, 1, I and L.
fn is_code(code: &str) -> bool {
    code.len() == 5
        && code
            .chars()
            .all(|c| "ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(c))
}

async fn codes(pool: &Database) -> Vec<String> {
    crate::owner_sql!(
        pool,
        sqlx::query_scalar("select code from spools order by number"),
        fetch_all
    )
    .expect("codes")
}

#[tokio::test]
async fn stock_keeps_its_own_codes_and_new_spools_get_new_ones() {
    let database = OwnerDatabase::fresh().await;
    database.pool.migrate().await.expect("inventory baseline");
    let color = BASIC_RED.parse::<Uuid>().unwrap();
    // The service is not running yet; assign each pre-existing spool its engine's generated code.
    let seed = match &database.pool {
        Database::Postgres(_) => {
            "insert into spools (id, catalog_id, starting_weight_grams, remaining_weight_grams, \
             bought_as) values ($1, $2, 1000, 1000, 'spool')"
        }
        Database::Sqlite(_) => {
            "insert into spools (id, catalog_id, starting_weight_grams, remaining_weight_grams, \
             bought_as, code) values ($1, $2, 1000, 1000, 'spool', (select code from available_spool_code))"
        }
    };
    for _ in 0..200 {
        crate::owner_sql!(
            &database.pool,
            sqlx::query(seed).bind(Uuid::new_v4()).bind(color),
            execute
        )
        .expect("older spool");
    }
    let original = codes(&database.pool).await;
    let service = service_on(database).await;

    let before = codes(&service.pool).await;
    assert_eq!(before, original);
    assert_eq!(before.len(), 200);
    assert!(before.iter().all(|code| is_code(code)), "{before:?}");
    let mut distinct = before.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), 200, "no two spools share a code");

    let added = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    assert!(is_code(&added), "{added}");
    assert!(!before.contains(&added), "{added} is already a spool's");
    let taken = crate::owner_sql!(
        &service.pool,
        sqlx::query("update spools set code = $1 where code = $2")
            .bind(&before[0])
            .bind(&added),
        execute
    );
    assert!(taken.is_err(), "a code is one spool's");
}

#[tokio::test]
async fn an_address_with_a_spools_number_opens_it_by_its_code() {
    let service = service().await;
    let first = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let second = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;

    // A label printed with the number, and a page saved with one, keep working.
    assert_eq!(
        service.visit("/filament/s/2").await,
        (307, Some(format!("/filament/spools/{second}")))
    );
    assert_eq!(
        service.visit("/filament/spools/1?from=printers").await,
        (307, Some(format!("/filament/spools/{first}?from=printers")))
    );
    // A code is the app's page, and so is a number no spool has; without a build, that is 404.
    assert_eq!(
        service.visit(&format!("/filament/spools/{first}")).await,
        (404, None)
    );
    assert_eq!(service.visit("/filament/spools/3").await, (404, None));
}

#[tokio::test]
async fn no_code_is_only_digits_so_an_address_of_digits_is_always_a_number() {
    let service = service().await;
    let code = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;

    let digits = crate::owner_sql!(
        &service.pool,
        sqlx::query("update spools set code = '22222' where code = $1").bind(&code),
        execute
    );

    assert!(digits.is_err(), "a code of only digits is refused");
    // So the API never reads digits as a code: an old page's numbered request finds nothing.
    assert_eq!(service.visit("/api/filament/spools/1").await, (404, None));
}

#[tokio::test]
async fn a_deleted_spools_code_is_never_another_spools() {
    let service = service().await;
    let deleted = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let kept = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    crate::owner_sql!(
        &service.pool,
        sqlx::query("delete from spools where code = $1").bind(&deleted),
        execute
    )
    .expect("delete");

    let reused = crate::owner_sql!(
        &service.pool,
        sqlx::query("update spools set code = $1 where code = $2")
            .bind(&deleted)
            .bind(&kept),
        execute
    );

    assert!(reused.is_err(), "{deleted} was a deleted spool's");
    let retired: Vec<String> = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select code from retired_spool_codes"),
        fetch_all
    )
    .expect("retired");
    assert_eq!(retired, vec![deleted]);
}
