//! Spool codes (the five characters on a label and in a spool's address, in place of its
//! number): every spool already here gets one when the service upgrades, each new spool gets
//! its own, and the addresses printed with a number still open the spool.

// These tests need only part of the shared service helper.
#[allow(dead_code)]
mod support;

use filament_service::MIGRATION_HISTORY;
use serde_json::json;
use sqlx::PgPool;
use support::BASIC_RED;
use support::service;
use support::service_on;

/// Five capital letters and digits, without 0, O, 1, I and L.
fn is_code(code: &str) -> bool {
    code.len() == 5
        && code
            .chars()
            .all(|c| "ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(c))
}

async fn codes(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar("select code from spools order by number")
        .fetch_all(pool)
        .await
        .expect("codes")
}

#[tokio::test]
async fn every_spool_already_here_gets_its_own_code_and_so_does_each_new_one() {
    let postgres = test_support::migrated_by_prism3d().await;
    let mut before = sqlx::migrate!("./migrations");
    before.dangerous_set_table_name(MIGRATION_HISTORY);
    before
        .run_to(16, &postgres.pool)
        .await
        .expect("migrations to 0016");
    sqlx::query(
        "insert into spools (id, catalog_id, starting_weight_grams, remaining_weight_grams, \
         bought_as) select gen_random_uuid(), $1::uuid, 1000, 1000, 'spool' \
         from generate_series(1, 200)",
    )
    .bind(BASIC_RED)
    .execute(&postgres.pool)
    .await
    .expect("spools");
    let service = service_on(postgres).await;

    let before = codes(&service.pool).await;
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
    let taken = sqlx::query("update spools set code = $1 where code = $2")
        .bind(&before[0])
        .bind(&added)
        .execute(&service.pool)
        .await;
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
async fn a_code_of_only_digits_is_the_spools_own_and_not_a_number() {
    let service = service().await;
    let digits = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    sqlx::query("update spools set code = '22222' where code = $1")
        .bind(&digits)
        .execute(&service.pool)
        .await
        .expect("code");
    sqlx::query(
        "insert into spools (id, number, catalog_id, starting_weight_grams, \
         remaining_weight_grams, bought_as) overriding system value \
         values (gen_random_uuid(), 22222, $1::uuid, 1000, 1000, 'spool')",
    )
    .bind(BASIC_RED)
    .execute(&service.pool)
    .await
    .expect("spool 22222");

    assert_eq!(service.visit("/filament/spools/22222").await, (404, None));
    let found = service.get("/api/filament/spools/22222").await;
    assert_eq!(found["code"], "22222");
}
