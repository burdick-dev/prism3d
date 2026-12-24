mod common;

use common::{MachinesDatabase, machines};
use printer_service::database::Pool;
use uuid::Uuid;

#[tokio::test]
async fn host_and_machines_migrations_can_run_again_without_changing_the_history() {
    let host = test_support::host_database().await;
    let machines = MachinesDatabase::new().await;
    let host_pool = Pool::Postgres(host.pool.clone());
    let host_history = migration_history(&host_pool).await;
    let machines_history = migration_history(&machines.pool).await;
    assert!(!host_history.is_empty(), "migrated Host");
    assert!(!machines_history.is_empty(), "migrated Machines");

    prism3d_host::migrate_postgres(&host.pool).await.unwrap();
    machines.pool.migrate().await.unwrap();
    assert_eq!(migration_history(&host_pool).await, host_history);
    assert_eq!(migration_history(&machines.pool).await, machines_history);
}

async fn migration_history(pool: &Pool) -> Vec<(i64, Vec<u8>)> {
    machines_sql!(
        pool,
        sqlx::query_as("select version, checksum from _sqlx_migrations order by version"),
        fetch_all
    )
    .expect("read migration history")
}

#[tokio::test]
async fn moving_a_spool_does_not_record_drying() {
    let db = filament_database().await;
    let mut tx = db.pool.begin().await.expect("begin");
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
}

#[tokio::test]
async fn drying_entry_names_the_spools_and_place() {
    let db = filament_database().await;
    let mut tx = db.pool.begin().await.expect("begin");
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
}

#[tokio::test]
async fn drying_entry_rejects_a_shelf() {
    let db = filament_database().await;
    let mut tx = db.pool.begin().await.expect("begin");
    let shelf = insert_place(&mut tx, "shelf", "Shelf").await;
    let rejected = sqlx::query(
        "insert into drying_entries (id, place_id, started_at, temperature_celsius, duration_seconds)
         values ($1, $2, now(), 50, 14400)",
    )
    .bind(Uuid::new_v4())
    .bind(shelf)
    .execute(&mut *tx)
    .await;
    assert!(rejected.is_err());
    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn job_events_keep_filament_use_separate_from_status() {
    let db = MachinesDatabase::new().await;
    let place = Uuid::new_v4();
    let printer = Uuid::new_v4();
    machines_sql!(
        &db.pool,
        sqlx::query("insert into printers (id, name, place_id) values ($1, $2, $3)")
            .bind(printer)
            .bind("Prusa")
            .bind(place),
        execute
    )
    .expect("printer");
    let job = Uuid::new_v4();
    machines_sql!(
        &db.pool,
        sqlx::query("insert into jobs (id, printer_id) values ($1, $2)")
            .bind(job)
            .bind(printer),
        execute
    )
    .expect("job");

    let at = chrono::DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
        .unwrap()
        .to_utc();
    for kind in ["started", "paused", "failed", "finished"] {
        machines_sql!(
            &db.pool,
            |timestamp| sqlx::query(
                "insert into job_events (id, job_id, kind, occurred_at) values ($1, $2, $3, $4)",
            )
            .bind(Uuid::new_v4())
            .bind(job)
            .bind(kind)
            .bind(timestamp(at)),
            execute
        )
        .unwrap_or_else(|_| panic!("insert {kind}"));
    }

    let spool = Uuid::new_v4();
    assert_eq!(save_filament_use(&db.pool, job, at, spool).await, 12_543);

    let rejected = machines_sql!(
        &db.pool,
        |timestamp| sqlx::query(
            "insert into job_events (id, job_id, kind, occurred_at)
             values ($1, $2, 'filament_used', $3)",
        )
        .bind(Uuid::new_v4())
        .bind(job)
        .bind(timestamp(at)),
        execute
    )
    .expect_err("filament use without a spool and weight is invalid");
    assert!(rejected.as_database_error().unwrap().is_check_violation());
}

async fn save_filament_use(
    pool: &printer_service::database::Pool,
    job: Uuid,
    at: chrono::DateTime<chrono::Utc>,
    spool: Uuid,
) -> i64 {
    machines_sql!(
        pool,
        |pg| sqlx::query_scalar(
            "insert into job_events (id, job_id, kind, occurred_at, spool_id, weight_grams)
             values ($1, $2, 'filament_used', $3, $4, 12.543)
             returning cast(weight_grams * 1000 as bigint)",
        )
        .bind(Uuid::new_v4())
        .bind(job)
        .bind(at)
        .bind(spool)
        .fetch_one(pg)
        .await,
        |local| sqlx::query_scalar(
            "insert into job_events (id, job_id, kind, occurred_at, spool_id, weight_milligrams)
             values ($1, $2, 'filament_used', $3, $4, 12543)
             returning weight_milligrams",
        )
        .bind(Uuid::new_v4())
        .bind(job)
        .bind(at.to_rfc3339_opts(chrono::SecondsFormat::Micros, true))
        .bind(spool)
        .fetch_one(local)
        .await
    )
    .expect("filament used")
}

#[tokio::test]
async fn place_kind_must_be_known() {
    let db = filament_database().await;
    let mut tx = db.pool.begin().await.expect("begin");
    let rejected =
        sqlx::query("insert into places (id, kind, name) values ($1, 'closet', 'Closet')")
            .bind(Uuid::new_v4())
            .execute(&mut *tx)
            .await;
    assert!(rejected.is_err());
    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn price_requires_a_currency() {
    let db = filament_database().await;
    let mut tx = db.pool.begin().await.expect("begin");
    let place = insert_place(&mut tx, "shelf", "Shelf").await;
    let rejected = sqlx::query(
        "insert into spools (id, place_id, price, remaining_weight_grams, starting_weight_grams, bought_as)
         values ($1, $2, 19.99, 1000, 1000, 'spool')",
    )
    .bind(Uuid::new_v4())
    .bind(place)
    .execute(&mut *tx)
    .await;
    assert!(rejected.is_err());
    tx.rollback().await.expect("rollback");
}

async fn insert_place(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    kind: &str,
    name: &str,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into places (id, kind, name, column_count, row_count)
         values ($1, $2, $3, case when $2 = 'shelf' then 1 end, case when $2 = 'shelf' then 1 end)",
    )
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
        "insert into spools (id, place_id, seller, price, currency, remaining_weight_grams,
                             starting_weight_grams, bought_as)
         values ($1, $2, 'Printed Solid', 19.99, 'USD', 1000, 1000, 'spool')",
    )
    .bind(id)
    .bind(place_id)
    .execute(&mut **tx)
    .await
    .expect("insert spool");
    id
}

async fn filament_database() -> test_support::Postgres {
    let db = test_support::postgres().await;
    filament_service::migrate(&db.pool)
        .await
        .expect("migrate Filament");
    db
}

#[tokio::test]
async fn separated_owners_have_no_peer_relations_even_after_restart() {
    let host = test_support::host_database().await;
    let machines = MachinesDatabase::new().await;
    let filament = filament_database().await;
    assert_owner_isolation(&host.pool, &machines.pool, &filament.pool).await;

    prism3d_host::migrate_postgres(&host.pool).await.unwrap();
    machines.pool.migrate().await.unwrap();
    filament_service::migrate(&filament.pool).await.unwrap();
    assert_owner_isolation(&host.pool, &machines.pool, &filament.pool).await;
}

async fn assert_owner_isolation(host: &sqlx::PgPool, machines: &Pool, filament: &sqlx::PgPool) {
    let host = &Pool::Postgres(host.clone());
    let filament = &Pool::Postgres(filament.clone());
    for (pool, peers) in [
        (
            host,
            &[
                "printers",
                "prusa_accounts",
                "machine_profile_preferences",
                "spools",
            ][..],
        ),
        (
            machines,
            &[
                "profiles",
                "profile_sign_ins",
                "sign_in_policy",
                "spools",
                "places",
                "drying_entries",
                "spool_prints",
            ],
        ),
        (
            filament,
            &[
                "profiles",
                "printers",
                "job_events",
                "printer_positions",
                "job_usage",
            ],
        ),
    ] {
        for name in peers {
            assert!(
                !machines::has_relation(pool, name).await,
                "{name} must not be accessible in the peer store"
            );
        }
    }
    for (pool, statement) in [
        (machines, "select id from spools"),
        (machines, "update spools set remaining_weight_grams = 0"),
        (filament, "select id from printers"),
        (filament, "update printers set name = 'peer write'"),
        (host, "select id from printers"),
        (host, "update printers set name = 'peer write'"),
        (machines, "select id from profiles"),
        (machines, "update profiles set name = 'peer write'"),
    ] {
        let error = machines_sql!(pool, sqlx::query(statement), execute)
            .expect_err("peer table is inaccessible");
        let expected = match pool.engine() {
            printer_service::database::Engine::Postgres => "42P01",
            // SQLITE_ERROR: querying a missing table is not a constraint failure.
            printer_service::database::Engine::Sqlite => "1",
        };
        assert_eq!(
            error
                .as_database_error()
                .and_then(|error| error.code())
                .as_deref(),
            Some(expected),
        );
    }
}
