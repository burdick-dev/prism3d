use std::str::FromStr;

use sqlx::PgPool;
use sqlx::postgres::PgConnectOptions;
use test_support::Postgres;
use test_support::postgres;

#[tokio::test]
async fn overlapping_fixtures_keep_separate_databases() {
    let (first, second) = tokio::join!(postgres(), postgres());
    let sharing = std::env::var_os("PRISM3D_TEST_SHARE_POSTGRES").is_some();

    assert_eq!(port(&first) == port(&second), sharing);
    assert_ne!(first.url, second.url);
    seed_table(&first.pool, "first").await;
    seed_table(&second.pool, "second").await;
    assert_eq!(value(&first.pool).await, "first");

    drop(first);
    assert_eq!(value(&second.pool).await, "second");

    let fresh = postgres().await;
    assert_ne!(second.url, fresh.url);
    let table: Option<String> = sqlx::query_scalar("select to_regclass('sharing_probe')::text")
        .fetch_one(&fresh.pool)
        .await
        .expect("inspect fresh fixture");
    assert_eq!(table, None);
}

fn port(postgres: &Postgres) -> u16 {
    PgConnectOptions::from_str(&postgres.url)
        .expect("fixture URL")
        .get_port()
}

async fn seed_table(pool: &PgPool, value: &str) {
    sqlx::query("create table sharing_probe (id int primary key, value text not null)")
        .execute(pool)
        .await
        .expect("create table");
    sqlx::query("insert into sharing_probe (id, value) values (1, $1)")
        .bind(value)
        .execute(pool)
        .await
        .expect("seed row");
}

async fn value(pool: &PgPool) -> String {
    sqlx::query_scalar("select value from sharing_probe where id = 1")
        .fetch_one(pool)
        .await
        .expect("read fixture's row")
}
