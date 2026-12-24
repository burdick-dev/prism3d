use prism3d_host_db::{Pool, query_pool};
use sea_query::{Expr, Query};
use test_support::HostDatabase;
use uuid::Uuid;

use super::visible_people;
use crate::database::printer_ids_value;

const FIRST: Uuid = Uuid::from_u128(1);
const SECOND: Uuid = Uuid::from_u128(2);
const THIRD: Uuid = Uuid::from_u128(3);
const MACHINE: Uuid = Uuid::from_u128(4);

#[tokio::test]
async fn people_show_provider_names_in_link_order_and_no_phantom_provider() {
    let database = HostDatabase::start().await;
    save_profile(&database.pool, FIRST, None).await;
    save_profile(&database.pool, SECOND, None).await;
    save_sign_in(
        &database.pool,
        "Newer",
        "2030-02-01T00:00:00.000001Z",
        THIRD,
    )
    .await;
    save_sign_in(
        &database.pool,
        "Older",
        "2030-02-01T00:00:00.000000Z",
        MACHINE,
    )
    .await;

    let people = visible_people(&database.pool, None, true).await.unwrap();
    let names: Vec<_> = people
        .into_iter()
        .map(|person| (person.id, person.sign_ins.0))
        .collect();
    assert_eq!(
        names,
        [
            (FIRST, vec!["Older".to_owned(), "Newer".to_owned()]),
            (SECOND, Vec::new()),
        ]
    );
}

#[tokio::test]
async fn people_keep_all_no_and_explicit_printer_scopes_distinct() {
    let database = HostDatabase::start().await;
    save_profile(&database.pool, FIRST, None).await;
    save_profile(&database.pool, SECOND, Some(Vec::new())).await;
    save_profile(&database.pool, THIRD, Some(vec![MACHINE])).await;

    let people = visible_people(&database.pool, None, true).await.unwrap();
    let scopes: Vec<_> = people
        .into_iter()
        .map(|person| (person.id, person.printer_ids.map(|ids| ids.0)))
        .collect();
    assert_eq!(
        scopes,
        [
            (FIRST, None),
            (SECOND, Some(Vec::new())),
            (THIRD, Some(vec![MACHINE]))
        ]
    );
}

async fn save_profile(pool: &Pool, profile: Uuid, scope: Option<Vec<Uuid>>) {
    let created: chrono::DateTime<chrono::Utc> = "2030-02-01T00:00:00Z".parse().unwrap();
    let insert = Query::insert()
        .into_table("profiles")
        .columns(["id", "name", "printer_ids", "created_at"])
        .values_panic([
            Expr::val(profile),
            Expr::val("Fixture person"),
            printer_ids_value(pool.engine(), scope),
            Expr::val(created),
        ])
        .take();
    query_pool!(pool, insert, query_with, execute).unwrap();
}

async fn save_sign_in(pool: &Pool, name: &str, created: &str, link: Uuid) {
    let created: chrono::DateTime<chrono::Utc> = created.parse().unwrap();
    let insert = Query::insert()
        .into_table("profile_sign_ins")
        .columns([
            "issuer",
            "subject",
            "profile_id",
            "link_id",
            "provider_name",
            "created_at",
        ])
        .values_panic([
            Expr::val("https://issuer.example"),
            Expr::val(name),
            Expr::val(FIRST),
            Expr::val(link),
            Expr::val(name),
            Expr::val(created),
        ])
        .take();
    query_pool!(pool, insert, query_with, execute).unwrap();
}
