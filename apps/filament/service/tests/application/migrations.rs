//! The fresh inventory baseline is independent of a release's Host and Machines.

use filament_service::Database;
use sqlx::migrate::MigrateError;
use uuid::Uuid;

use crate::{owner_sql, support::OwnerDatabase};

pub(super) async fn relation_exists(db: &Database, name: &str) -> bool {
    match db {
        Database::Postgres(pool) => sqlx::query_scalar("select to_regclass($1) is not null")
            .bind(name)
            .fetch_one(pool)
            .await,
        Database::Sqlite(pool) => sqlx::query_scalar(
            "select exists(select 1 from sqlite_schema where name = $1 and type in ('table', 'view'))",
        )
        .bind(name)
        .fetch_one(pool)
        .await,
    }
    .expect("look up Filament schema")
}

async fn history(db: &Database) -> Vec<(i64, Vec<u8>, bool)> {
    owner_sql!(
        db,
        sqlx::query_as("select version, checksum, success from _sqlx_migrations order by version"),
        fetch_all
    )
    .expect("Filament history")
}

#[tokio::test]
async fn the_inventory_baseline_creates_one_history_without_registering_peer_tables() {
    let inventory = OwnerDatabase::fresh().await;
    let pool = &inventory.pool;
    pool.migrate().await.unwrap();
    let rows = history(pool).await;
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].0, rows[0].2), (1, true));
    for name in [
        "places",
        "filament_places",
        "spools",
        "spool_tags",
        "spool_prints",
        "api_clients",
        "drying_entries",
        "dryer_sessions",
        "place_sensor_observations",
        "filament_occupancy_evidence",
        "filament_ledger_receipts",
    ] {
        assert!(relation_exists(pool, name).await, "{name}");
    }
    for name in [
        "_filament_migrations",
        "profiles",
        "sign_in_policy",
        "ai_providers",
        "home_assistant_connection",
        "home_assistant_source",
        "printers",
        "jobs",
    ] {
        assert!(!relation_exists(pool, name).await, "{name}");
    }
}

async fn seed_inventory(pool: &Database) -> sqlx::Result<()> {
    let place = Uuid::from_u128(1);
    let spool = Uuid::from_u128(2);
    let entry = Uuid::from_u128(3);
    owner_sql!(
        pool,
        sqlx::query(
            "insert into places (id, kind, name, code) values ($1, 'dryer', 'Dry box', 'DRY')"
        )
        .bind(place),
        execute
    )?;
    owner_sql!(
        pool,
        sqlx::query("insert into spools (id, place_id, remaining_weight_grams, starting_weight_grams, bought_as, code)
                    values ($1, $2, 750, 1000, 'spool', 'K7Q2M')")
            .bind(spool)
            .bind(place),
        execute
    )?;
    owner_sql!(
        pool,
        sqlx::query(
            "insert into spool_tags (id, spool_id, kind, value) values ($1, $2, 'nfc', 'ABCD')"
        )
        .bind(Uuid::from_u128(4))
        .bind(spool),
        execute
    )?;
    owner_sql!(
        pool,
        sqlx::query(
            "insert into drying_entries (id, place_id, started_at, duration_seconds)
                    values ($1, $2, '2026-01-01T00:00:00.000000Z', 3600)"
        )
        .bind(entry)
        .bind(place),
        execute
    )?;
    owner_sql!(
        pool,
        sqlx::query("insert into drying_entry_spools (drying_entry_id, spool_id) values ($1, $2)")
            .bind(entry)
            .bind(spool),
        execute
    )?;
    Ok(())
}

#[tokio::test]
async fn a_second_start_preserves_inventory_codes_tags_and_drying_history() {
    let inventory = OwnerDatabase::fresh().await;
    let pool = &inventory.pool;
    pool.migrate().await.unwrap();
    let baseline = history(pool).await;
    seed_inventory(pool).await.unwrap();

    let settings = crate::support::settings(&inventory, "/nonexistent/catalog".into());
    let (listener, router) = filament_service::start(&settings).await.unwrap();
    drop((listener, router));
    let restart = Database::connect(
        inventory
            .setting("PRISM3D_FILAMENT_DATABASE_URL")
            .as_deref(),
        &settings.sqlite_path,
    )
    .await
    .unwrap();
    assert_eq!(restart.engine(), pool.engine());
    assert_eq!(history(&restart).await, baseline);
    let records: Vec<(String, i64, i32, String, String)> = owner_sql!(
        &restart,
        sqlx::query_as(
            "select p.name, d.duration_seconds, cast(s.remaining_weight_grams as integer), s.code, p.code
             from drying_entries d join filament_places p on p.id = d.place_id
             join drying_entry_spools ds on ds.drying_entry_id = d.id
             join spools s on s.id = ds.spool_id
             join spool_tags t on t.spool_id = s.id where t.value = 'ABCD'",
        ),
        fetch_all
    )
    .unwrap();
    assert_eq!(
        records,
        [("Dry box".into(), 3600, 750, "K7Q2M".into(), "DRY".into())]
    );
}

#[tokio::test]
async fn an_incompatible_checksum_refuses_start_without_leaving_the_database_locked() {
    let inventory = OwnerDatabase::fresh().await;
    let pool = &inventory.pool;
    pool.migrate().await.unwrap();
    let (_, checksum, _) = history(pool).await.remove(0);
    const SET_CHECKSUM: &str = "update _sqlx_migrations set checksum = $1 where version = 1";
    owner_sql!(pool, sqlx::query(SET_CHECKSUM).bind(&[] as &[u8]), execute).unwrap();
    assert!(matches!(
        pool.migrate().await,
        Err(MigrateError::VersionMismatch(1))
    ));
    owner_sql!(pool, sqlx::query(SET_CHECKSUM).bind(&checksum), execute).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), pool.migrate())
        .await
        .expect("the original failure did not keep the migration lock")
        .unwrap();
    assert_eq!(history(pool).await, [(1, checksum, true)]);
}
