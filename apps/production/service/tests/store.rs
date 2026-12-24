mod support;

use production_service::{StartError, Store};
use uuid::Uuid;

use support::Database;

// Identical bound fixtures run against the selected concrete SQLx pool.
macro_rules! on_database {
    ($db:ident, $pool:ident, $operation:expr) => {
        match &$db {
            Database::Postgres(postgres) => {
                let $pool = &postgres.pool;
                $operation
            }
            Database::Sqlite { pool: $pool, .. } => $operation,
        }
    };
}

#[tokio::test]
async fn opening_another_owners_database_refuses_before_creating_tables() {
    let db = Database::fresh().await;
    on_database!(
        db,
        pool,
        sqlx::query("create table files(id text primary key)")
            .execute(pool)
            .await
            .unwrap()
            .rows_affected()
    );
    assert!(matches!(db.open().await, Err(StartError::NotDedicated)));
    let touched: bool = match &db {
        Database::Postgres(db) => {
            sqlx::query_scalar("select to_regclass('public._sqlx_migrations') is not null")
                .fetch_one(&db.pool)
                .await
                .unwrap()
        }
        Database::Sqlite { pool, .. } => sqlx::query_scalar(
            "select exists(select 1 from sqlite_schema where name='_sqlx_migrations')",
        )
        .fetch_one(pool)
        .await
        .unwrap(),
    };
    assert!(!touched);
}

#[tokio::test]
async fn only_one_reservation_can_hold_a_physical_machine_at_once() {
    let db = Database::fresh().await;
    let _store = db.open().await.unwrap();
    let submission = on_database!(db, pool, sqlx::query_scalar::<_, Uuid>(
        "insert into submissions(submitter,grant_revision,submission_key) values($1,$2,$3) returning id")
        .bind(Uuid::from_u128(1)).bind(Uuid::from_u128(2)).bind(Uuid::from_u128(3))
        .fetch_one(pool).await.unwrap());
    for id in [4, 5] {
        on_database!(
            db,
            pool,
            sqlx::query(
                "insert into plate_requests(id,submission_id,artifact_id,copies,requirements)
             values($1,$2,$3,1,'{\"format\":\"gcode\"}')"
            )
            .bind(Uuid::from_u128(id))
            .bind(submission)
            .bind(Uuid::from_u128(6))
            .execute(pool)
            .await
            .unwrap()
            .rows_affected()
        );
    }
    let database = &db;
    let reserve = |id, request| async move {
        on_database!(database, pool, sqlx::query(
            "insert into reservations(id,request_id,printer_id) values($1,$2,$3) on conflict do nothing")
            .bind(Uuid::from_u128(id)).bind(Uuid::from_u128(request)).bind(Uuid::from_u128(7))
            .execute(pool).await.unwrap().rows_affected())
    };
    let (a, b) = tokio::join!(reserve(8, 4), reserve(9, 5));
    assert_eq!(a + b, 1);
    assert_eq!(db.queue_counts().await, (2, 1));
}

#[tokio::test]
async fn explicit_postgres_urls_cannot_use_another_scheme_or_an_implicit_database() {
    for url in [
        "",
        "sqlite:///production.sqlite3",
        "postgres://[",
        "postgres://localhost",
        "postgres:production",
        "postgres://localhost/production?dbname=",
    ] {
        assert!(matches!(
            Store::connect(url).await,
            Err(StartError::PostgresUrl)
        ));
    }
}
