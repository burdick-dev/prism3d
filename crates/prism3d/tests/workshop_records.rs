use std::future::Future;
use std::sync::OnceLock;

use rust_decimal::Decimal;
use sqlx::PgPool;
use testcontainers::{
    ContainerAsync, GenericImage, ImageExt,
    core::{IntoContainerPort, WaitFor},
    runners::AsyncRunner,
};
use tokio::sync::OnceCell;
use uuid::Uuid;

struct Database {
    _container: ContainerAsync<GenericImage>,
    pool: PgPool,
}

fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("test runtime")
    })
}

fn block<F>(future: F)
where
    F: Future<Output = ()> + Send,
{
    runtime().block_on(future);
}

async fn pool() -> &'static PgPool {
    static DATABASE: OnceCell<Database> = OnceCell::const_new();
    &DATABASE
        .get_or_init(|| async {
            let container = GenericImage::new("postgres", "17-alpine")
                .with_exposed_port(5432.tcp())
                .with_wait_for(WaitFor::message_on_stderr(
                    "database system is ready to accept connections",
                ))
                .with_env_var("POSTGRES_USER", "postgres")
                .with_env_var("POSTGRES_PASSWORD", "postgres")
                .with_env_var("POSTGRES_DB", "postgres")
                .start()
                .await
                .expect("start disposable postgres");
            let port = container
                .get_host_port_ipv4(5432)
                .await
                .expect("postgres port");
            let url = format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres");
            let pool = connect_when_ready(&url).await;
            prism3d::migrate(&pool).await.expect("migrate");
            prism3d::migrate(&pool).await.expect("migrate again");
            Database {
                _container: container,
                pool,
            }
        })
        .await
        .pool
}

async fn connect_when_ready(url: &str) -> PgPool {
    let mut last_error = None;
    for _ in 0..20 {
        match PgPool::connect(url).await {
            Ok(pool) => return pool,
            Err(error) => {
                last_error = Some(error);
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
        }
    }
    panic!("postgres did not accept connections: {last_error:?}");
}

async fn tx() -> sqlx::Transaction<'static, sqlx::Postgres> {
    pool().await.begin().await.expect("begin")
}

#[test]
fn moving_a_spool_does_not_record_drying() {
    block(async {
        let mut tx = tx().await;
        let shelf = insert_place(&mut tx, "shelf", "Shelf").await;
        let dryer = insert_place(&mut tx, "dryer", "Sunlu").await;
        let spool = insert_spool(&mut tx, shelf).await;

        sqlx::query("update spools set place_id = $1 where id = $2")
            .bind(dryer)
            .bind(spool)
            .execute(&mut *tx)
            .await
            .expect("move spool");

        let drying: i64 = sqlx::query_scalar("select count(*) from drying_entries")
            .fetch_one(&mut *tx)
            .await
            .expect("count drying");
        assert_eq!(drying, 0);
        tx.rollback().await.expect("rollback");
    });
}

#[test]
fn drying_entry_names_the_spools_and_place() {
    block(async {
        let mut tx = tx().await;
        let dryer = insert_place(&mut tx, "dryer", "Sunlu").await;
        let spool = insert_spool(&mut tx, dryer).await;
        let entry = Uuid::new_v4();

        sqlx::query(
        "insert into drying_entries (id, place_id, started_at, temperature_celsius, duration_seconds)
         values ($1, $2, now(), 50, 14400)",
    )
    .bind(entry)
    .bind(dryer)
    .execute(&mut *tx)
    .await
    .expect("drying entry");

        sqlx::query("insert into drying_entry_spools (drying_entry_id, spool_id) values ($1, $2)")
            .bind(entry)
            .bind(spool)
            .execute(&mut *tx)
            .await
            .expect("drying spool");

        let count: i64 = sqlx::query_scalar(
            "select count(*) from drying_entry_spools where drying_entry_id = $1 and spool_id = $2",
        )
        .bind(entry)
        .bind(spool)
        .fetch_one(&mut *tx)
        .await
        .expect("count link");
        assert_eq!(count, 1);
        tx.rollback().await.expect("rollback");
    });
}

#[test]
fn job_events_keep_filament_use_separate_from_status() {
    block(async {
        let mut tx = tx().await;
        let place = insert_place(&mut tx, "printer", "Bench").await;
        let printer = Uuid::new_v4();
        sqlx::query("insert into printers (id, name, place_id) values ($1, $2, $3)")
            .bind(printer)
            .bind("Prusa")
            .bind(place)
            .execute(&mut *tx)
            .await
            .expect("printer");
        let job = Uuid::new_v4();
        sqlx::query("insert into jobs (id, printer_id) values ($1, $2)")
            .bind(job)
            .bind(printer)
            .execute(&mut *tx)
            .await
            .expect("job");

        for kind in ["started", "paused", "failed", "finished"] {
            sqlx::query(
                "insert into job_events (id, job_id, kind, occurred_at) values ($1, $2, $3, now())",
            )
            .bind(Uuid::new_v4())
            .bind(job)
            .bind(kind)
            .execute(&mut *tx)
            .await
            .unwrap_or_else(|_| panic!("insert {kind}"));
        }

        let spool = insert_spool(&mut tx, place).await;
        sqlx::query(
            "insert into job_events (id, job_id, kind, occurred_at, spool_id, weight_grams)
         values ($1, $2, 'filament_used', now(), $3, $4)",
        )
        .bind(Uuid::new_v4())
        .bind(job)
        .bind(spool)
        .bind(Decimal::new(12500, 3))
        .execute(&mut *tx)
        .await
        .expect("filament used");

        let rejected = sqlx::query(
        "insert into job_events (id, job_id, kind, occurred_at) values ($1, $2, 'filament_used', now())",
    )
    .bind(Uuid::new_v4())
    .bind(job)
    .execute(&mut *tx)
    .await;
        assert!(rejected.is_err());
        tx.rollback().await.expect("rollback");
    });
}

#[test]
fn place_kind_must_be_known() {
    block(async {
        let mut tx = tx().await;
        let rejected =
            sqlx::query("insert into places (id, kind, name) values ($1, 'closet', 'Closet')")
                .bind(Uuid::new_v4())
                .execute(&mut *tx)
                .await;
        assert!(rejected.is_err());
        tx.rollback().await.expect("rollback");
    });
}

#[test]
fn price_requires_a_currency() {
    block(async {
        let mut tx = tx().await;
        let place = insert_place(&mut tx, "shelf", "Shelf").await;
        let rejected = sqlx::query(
            "insert into spools (id, place_id, price, remaining_weight_grams)
             values ($1, $2, 19.99, 1000)",
        )
        .bind(Uuid::new_v4())
        .bind(place)
        .execute(&mut *tx)
        .await;
        assert!(rejected.is_err());
        tx.rollback().await.expect("rollback");
    });
}

async fn insert_place(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    kind: &str,
    name: &str,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("insert into places (id, kind, name) values ($1, $2, $3)")
        .bind(id)
        .bind(kind)
        .bind(name)
        .execute(&mut **tx)
        .await
        .expect("insert place");
    id
}

async fn insert_spool(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, place_id: Uuid) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into spools (id, place_id, seller, price, currency, remaining_weight_grams)
         values ($1, $2, 'Printed Solid', 19.99, 'USD', 1000)",
    )
    .bind(id)
    .bind(place_id)
    .execute(&mut **tx)
    .await
    .expect("insert spool");
    id
}
