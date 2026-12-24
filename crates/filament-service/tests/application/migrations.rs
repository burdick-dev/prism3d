//! The fresh inventory baseline is independent of a release's Host and Machines.

use filament_service::migrate;
use sqlx::{PgPool, migrate::MigrateError};

async fn history(pool: &PgPool) -> Vec<(i64, Vec<u8>, bool)> {
    sqlx::query_as("select version, checksum, success from _sqlx_migrations order by version")
        .fetch_all(pool)
        .await
        .expect("Filament history")
}

#[tokio::test]
async fn the_inventory_baseline_creates_one_history_without_registering_peer_tables() {
    let inventory = test_support::postgres().await;
    let pool = &inventory.pool;
    migrate(pool).await.unwrap();
    let rows = history(pool).await;
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].0, rows[0].2), (1, true));
    let (inventory, peers): (i64, i64) = sqlx::query_as(
        "select count(*) filter (where relname in (
            'places', 'filament_places', 'spools', 'spool_tags', 'spool_prints', 'api_clients',
            'drying_entries', 'dryer_sessions', 'place_sensor_observations',
            'filament_occupancy_evidence', 'filament_ledger_receipts')),
         count(*) filter (where relname in (
            '_filament_migrations', 'profiles', 'sign_in_policy', 'ai_providers',
            'home_assistant_connection', 'home_assistant_source', 'printers', 'jobs'))
         from pg_class where relnamespace = 'public'::regnamespace",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!((inventory, peers), (11, 0));
}

#[tokio::test]
async fn a_second_start_preserves_inventory_codes_tags_and_drying_history() {
    let inventory = test_support::postgres().await;
    let pool = &inventory.pool;
    migrate(pool).await.unwrap();
    let baseline = history(pool).await;
    sqlx::raw_sql(
        "insert into places (id, kind, name) values (gen_random_uuid(), 'dryer', 'Dry box');
         insert into spools (id, place_id, remaining_weight_grams, starting_weight_grams, bought_as)
            select gen_random_uuid(), id, 750, 1000, 'spool' from places;
         insert into spool_tags (id, spool_id, kind, value)
            select gen_random_uuid(), id, 'nfc', 'ABCD' from spools;
         insert into drying_entries (id, place_id, started_at, duration_seconds)
            select gen_random_uuid(), id, now(), 3600 from places;
         insert into drying_entry_spools (drying_entry_id, spool_id)
            select d.id, s.id from drying_entries d cross join spools s;",
    )
    .execute(pool)
    .await
    .unwrap();
    let (spool_code, place_code): (String, String) =
        sqlx::query_as("select s.code, p.code from spools s join places p on p.id = s.place_id")
            .fetch_one(pool)
            .await
            .unwrap();

    let restart = PgPool::connect(&inventory.url).await.unwrap();
    migrate(&restart).await.unwrap();
    assert_eq!(history(&restart).await, baseline);
    let records: Vec<(String, i64, i32, String, String)> = sqlx::query_as(
        "select p.name, d.duration_seconds, s.remaining_weight_grams::int, s.code, p.code
         from drying_entries d join filament_places p on p.id = d.place_id
         join drying_entry_spools ds on ds.drying_entry_id = d.id
         join spools s on s.id = ds.spool_id
         join spool_tags t on t.spool_id = s.id where t.value = 'ABCD'",
    )
    .fetch_all(&restart)
    .await
    .unwrap();
    assert_eq!(
        records,
        [("Dry box".into(), 3600, 750, spool_code, place_code)]
    );
}

#[tokio::test]
async fn an_incompatible_checksum_refuses_start_without_leaving_the_database_locked() {
    let inventory = test_support::postgres().await;
    let pool = &inventory.pool;
    migrate(pool).await.unwrap();
    let (_, checksum, _) = history(pool).await.remove(0);
    sqlx::query("update _sqlx_migrations set checksum = ''::bytea where version = 1")
        .execute(pool)
        .await
        .unwrap();
    assert!(matches!(
        migrate(pool).await,
        Err(MigrateError::VersionMismatch(1))
    ));
    sqlx::query("update _sqlx_migrations set checksum = $1 where version = 1")
        .bind(&checksum)
        .execute(pool)
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), migrate(pool))
        .await
        .expect("the original failure did not keep the migration lock")
        .unwrap();
    assert_eq!(history(pool).await, [(1, checksum, true)]);
}
