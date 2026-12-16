use std::str::FromStr;

use sqlx::PgPool;
use sqlx::postgres::PgConnectOptions;
use test_support::Postgres;
use test_support::postgres;
use tokio::sync::oneshot;

#[tokio::test]
async fn fixtures_on_different_runtimes_share_a_server_not_a_database() {
    let (ready, started) = oneshot::channel();
    let (release, finished) = oneshot::channel();
    let owner = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("create first test runtime")
            .block_on(async {
                let first = postgres().await;
                seed(&first.pool, "first").await;
                ready.send(port(&first)).expect("send first fixture port");
                let _ = finished.await;
                assert_eq!(value(&first.pool).await, "first");
            });
    });

    let first_port = started.await.expect("first fixture ready");
    let second = postgres().await;
    seed(&second.pool, "second").await;
    release.send(()).expect("release first fixture");
    owner.join().expect("first test runtime exited");

    assert_eq!(
        port(&second),
        first_port,
        "overlapping fixtures share Postgres"
    );
    assert_eq!(value(&second.pool).await, "second");
    let fresh = postgres().await;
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

async fn seed(pool: &PgPool, value: &str) {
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
        .expect("read fixture row")
}
