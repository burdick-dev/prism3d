//! Inventory migrations are shared. Each host provisions its own local identities.

use std::collections::BTreeSet;

use filament_service::{MIGRATION_HISTORY, migrate, migrate_standalone};
use sqlx::PgPool;
use sqlx::migrate::MigrateError;

async fn history(pool: &PgPool) -> Vec<(i64, Vec<u8>)> {
    sqlx::query_as("select version, checksum from _filament_migrations order by version")
        .fetch_all(pool)
        .await
        .expect("Filament history")
}

#[tokio::test]
async fn standalone_keeps_inventory_and_drying_records_across_restarts() {
    let postgres = test_support::postgres().await;
    let pool = &postgres.pool;
    migrate_standalone(pool).await.expect("empty database");
    let before = history(pool).await;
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
    .expect("record a tagged spool in a dryer");

    let restart = PgPool::connect(&postgres.url).await.expect("reconnect");
    migrate_standalone(&restart).await.expect("restart");
    assert_eq!(history(&restart).await, before);
    let records: Vec<(String, i64, i32)> = sqlx::query_as(
        "select p.name, d.duration_seconds, s.remaining_weight_grams::int
         from drying_entries d join filament_places p on p.id = d.place_id
         join drying_entry_spools ds on ds.drying_entry_id = d.id
         join spools s on s.id = ds.spool_id
         join spool_tags t on t.spool_id = s.id
         where t.value = 'ABCD' and length(s.code) = 5 and length(p.code) = 3",
    )
    .fetch_all(&restart)
    .await
    .expect("read back the drying history");
    assert_eq!(records, [("Dry box".into(), 3600, 750)]);
}

async fn tables(pool: &PgPool) -> BTreeSet<String> {
    sqlx::query_scalar::<_, String>("select tablename from pg_tables where schemaname = 'public'")
        .fetch_all(pool)
        .await
        .expect("list tables")
        .into_iter()
        .collect()
}

// Compare the tables with independent baselines. Other inventory tables come
// from identical migrations. The workshop adds fleet preferences to profiles.
async fn definitions(pool: &PgPool) -> Vec<(String, String)> {
    sqlx::query_as(
        "with original as (
            select oid, relname::text as name from pg_class
            where relnamespace = 'public'::regnamespace
              and relname in ('places', 'spools', 'drying_entries', 'drying_entry_spools',
                              'login_attempts', 'sign_in_policy', 'profiles', 'profile_sign_ins',
                              'passkeys', 'join_codes', 'workshop_admin_bootstrap')
         )
         select t.name, concat_ws(' ', attname, format_type(atttypid, atttypmod), attnotnull,
                                  pg_get_expr(adbin, adrelid))
         from original t join pg_attribute a on a.attrelid = t.oid
         left join pg_attrdef on adrelid = a.attrelid and adnum = a.attnum
         where attnum > 0 and not attisdropped
           and not (t.name = 'profiles' and attname ~ '^(fleet_|camera_)')
         union all
         select t.name, pg_get_constraintdef(c.oid)
         from original t join pg_constraint c on c.conrelid = t.oid
         where not (t.name = 'profiles' and conname ~ '^profiles_(fleet_|camera_)')
         union all
         select t.name, pg_get_indexdef(i.indexrelid)
         from original t join pg_index i on i.indrelid = t.oid
         order by 1, 2",
    )
    .fetch_all(pool)
    .await
    .expect("columns, constraints and indexes")
}

#[tokio::test]
async fn standalone_has_only_inventory_and_local_identity_with_the_same_shared_checksums() {
    let bundled = test_support::migrated_by_prism3d().await;
    let mut workshop = tables(&bundled.pool).await;
    for table in ["places", "spools", "drying_entries", "drying_entry_spools"] {
        assert!(workshop.remove(table));
    }
    migrate(&bundled.pool).await.expect("bundled");
    let standalone = test_support::postgres().await;
    migrate_standalone(&standalone.pool)
        .await
        .expect("standalone");
    // In particular, no _sqlx_migrations, printers, jobs or job_usage.
    let mut expected = &tables(&bundled.pool).await - &workshop;
    expected.extend(
        [
            "login_attempts",
            "sign_in_policy",
            "profiles",
            "profile_sign_ins",
            "passkeys",
            "join_codes",
            "workshop_admin_bootstrap",
        ]
        .map(String::from),
    );
    assert_eq!(tables(&standalone.pool).await, expected);
    assert_eq!(
        definitions(&standalone.pool).await,
        definitions(&bundled.pool).await
    );

    let mut standalone_history = history(&standalone.pool).await;
    assert_eq!(standalone_history.remove(0).0, 0);
    assert!(standalone_history.iter().any(|(version, _)| *version == 33));
    standalone_history.retain(|(version, _)| *version != 33);
    let mut bundled_history = history(&bundled.pool).await;
    assert!(bundled_history.iter().any(|(version, _)| *version == 12));
    bundled_history.retain(|(version, _)| *version != 12);
    assert_eq!(standalone_history, bundled_history);
}

#[test]
fn every_filament_migration_has_a_unique_version_across_both_folders() {
    let shared = sqlx::migrate!("./migrations");
    let standalone = sqlx::migrate!("./migrations/standalone");
    let mut versions = BTreeSet::new();
    for migration in shared.iter().chain(standalone.iter()) {
        assert!(
            versions.insert(migration.version),
            "duplicate migration {}",
            migration.version
        );
    }
}

#[tokio::test]
async fn neither_migrator_can_switch_products() {
    let standalone = test_support::postgres().await;
    migrate_standalone(&standalone.pool)
        .await
        .expect("standalone");
    assert!(matches!(
        migrate(&standalone.pool).await,
        Err(MigrateError::VersionMissing(0))
    ));

    let bundled = test_support::migrated_by_prism3d().await;
    let pool = &bundled.pool;
    let mut old = sqlx::migrate!("./migrations");
    old.dangerous_set_table_name(MIGRATION_HISTORY);
    old.run_to(11, pool).await.expect("older workshop");
    let before = history(pool).await;
    let error = migrate_standalone(pool).await.expect_err("not empty");
    assert!(error.to_string().contains("requires an empty schema"));
    assert_eq!(history(pool).await, before);
    migrate(pool).await.expect("upgrade bundled through 0012");
    assert!(history(pool).await.starts_with(&before));
    assert!(matches!(
        migrate_standalone(pool).await,
        Err(MigrateError::VersionMissing(12))
    ));
    migrate(pool).await.expect("restart bundled");
}

#[tokio::test]
async fn standalone_resumes_after_the_baseline() {
    let postgres = test_support::postgres().await;
    let pool = &postgres.pool;
    let mut baseline = sqlx::migrate!("./migrations/standalone");
    baseline.dangerous_set_table_name(MIGRATION_HISTORY);
    baseline.run_to(0, pool).await.expect("baseline only");
    sqlx::query("insert into spools (id, remaining_weight_grams) values (gen_random_uuid(), 400)")
        .execute(pool)
        .await
        .expect("old spool");
    migrate_standalone(pool).await.expect("pending migrations");
    let grams: i32 = sqlx::query_scalar("select starting_weight_grams::int from spools")
        .fetch_one(pool)
        .await
        .expect("backfill from 0001_spools");
    assert_eq!(grams, 400);
}

async fn corrupt_checksum(pool: &PgPool, version: i64) {
    sqlx::query("update _filament_migrations set checksum = '' where version = $1")
        .bind(version)
        .execute(pool)
        .await
        .expect("corrupt checksum");
}

#[tokio::test]
async fn both_paths_reject_changed_migrations_including_the_product_specific_ones() {
    let bundled = test_support::migrated_by_prism3d().await;
    migrate(&bundled.pool).await.expect("bundled");
    corrupt_checksum(&bundled.pool, 12).await;
    assert!(matches!(
        migrate(&bundled.pool).await,
        Err(MigrateError::VersionMismatch(12))
    ));

    let standalone = test_support::postgres().await;
    let pool = &standalone.pool;
    migrate_standalone(pool).await.expect("standalone");
    for version in [33, 13, 0] {
        corrupt_checksum(pool, version).await;
        assert!(matches!(
            migrate_standalone(pool).await,
            Err(MigrateError::VersionMismatch(v)) if v == version
        ));
    }
}
