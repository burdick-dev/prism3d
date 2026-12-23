//! Inventory migrations are shared. Each host provisions its own identities and connections.

use std::collections::BTreeSet;

use filament_service::{
    MIGRATION_HISTORY, bundled_migrator, migrate, migrate_home_assistant, migrate_standalone,
};
use sqlx::PgPool;
use sqlx::migrate::MigrateError;
use uuid::Uuid;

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

const INVENTORY_TABLES: &[&str] = &[
    "places",
    "spools",
    "drying_entries",
    "drying_entry_spools",
    "filament_places",
    "spool_prints",
];

const HOST_TABLES: &[&str] = &[
    "login_attempts",
    "sign_in_policy",
    "profiles",
    "profile_sign_ins",
    "passkeys",
    "join_codes",
    "workshop_admin_bootstrap",
    "ai_providers",
    "ai_model_choices",
    "ai_settings_key_check",
    "ai_chatgpt_sign_ins",
    "ai_chatgpt_host",
    "home_assistant_connection",
];

async fn definitions(pool: &PgPool) -> Vec<(String, String)> {
    sqlx::query_as(
        "with original as (
            select oid, relname::text as name from pg_class
            where relnamespace = 'public'::regnamespace and relname::text = any($1)
         )
         select t.name, concat_ws(' ', attname, format_type(atttypid, atttypmod), attnotnull,
                                  pg_get_expr(adbin, adrelid))
         from original t join pg_attribute a on a.attrelid = t.oid
         left join pg_attrdef on adrelid = a.attrelid and adnum = a.attnum
         where attnum > 0 and not attisdropped
         union all
         select t.name, pg_get_constraintdef(c.oid)
         from original t join pg_constraint c on c.conrelid = t.oid
         union all
         select t.name, pg_get_indexdef(i.indexrelid)
         from original t join pg_index i on i.indrelid = t.oid
         order by 1, 2",
    )
    .bind(INVENTORY_TABLES)
    .fetch_all(pool)
    .await
    .expect("columns, constraints and indexes")
}

async fn assert_empty_ai_settings(pool: &PgPool) {
    let rows: i64 = sqlx::query_scalar(
        "select (select count(*) from ai_providers) + (select count(*) from ai_model_choices)
              + (select count(*) from ai_settings_key_check) + (select count(*) from ai_chatgpt_host)
              + (select count(*) from ai_chatgpt_sign_ins)",
    )
    .fetch_one(pool)
    .await
    .expect("read local AI settings");
    assert_eq!(rows, 0);
}

#[tokio::test]
async fn standalone_matches_bundled_inventory_without_bundled_host_tables() {
    let bundled = test_support::postgres().await;
    migrate(&bundled.pool).await.expect("bundled");
    let standalone = test_support::postgres().await;
    migrate_standalone(&standalone.pool)
        .await
        .expect("standalone");
    let bundled_tables = tables(&bundled.pool).await;
    let mut standalone_tables = tables(&standalone.pool).await;
    for &table in HOST_TABLES {
        assert!(standalone_tables.remove(table), "{table}");
    }
    assert_eq!(standalone_tables, bundled_tables);
    for peer in [
        "_sqlx_migrations",
        "printers",
        "printer_positions",
        "jobs",
        "job_usage",
    ] {
        assert!(!bundled_tables.contains(peer), "{peer}");
    }
    assert_eq!(
        definitions(&standalone.pool).await,
        definitions(&bundled.pool).await
    );
    assert_empty_ai_settings(&standalone.pool).await;

    let mut standalone_history = history(&standalone.pool).await;
    let mut bundled_history = history(&bundled.pool).await;
    assert_ne!(standalone_history.remove(0).1, bundled_history.remove(0).1);
    standalone_history.retain(|(version, _)| !matches!(version, 33 | 34 | 36));
    bundled_history.retain(|(version, _)| *version != 43);
    assert_eq!(standalone_history, bundled_history);
}

#[tokio::test]
async fn home_assistant_shares_inventory_and_ai_but_not_local_sign_in() {
    let local = test_support::postgres().await;
    migrate_standalone(&local.pool).await.unwrap();
    let app = test_support::postgres().await;
    migrate_home_assistant(&app.pool).await.unwrap();
    let mut expected = tables(&local.pool).await;
    for table in [
        "login_attempts",
        "sign_in_policy",
        "profile_sign_ins",
        "passkeys",
        "join_codes",
        "workshop_admin_bootstrap",
    ] {
        assert!(expected.remove(table));
    }
    assert_eq!(tables(&app.pool).await, expected);
    assert_empty_ai_settings(&app.pool).await;

    let mut local_history = history(&local.pool).await;
    let mut app_history = history(&app.pool).await;
    let (version, checksum) = app_history.remove(0);
    assert_eq!(version, 0);
    assert_ne!(checksum, local_history.remove(0).1);
    assert!(app_history.iter().any(|(version, _)| *version == 37));
    app_history.retain(|(version, _)| *version != 37);
    local_history.retain(|(version, _)| !matches!(version, 33 | 36));
    assert_eq!(app_history, local_history);
}

#[tokio::test]
async fn home_assistant_seeds_a_stable_source_without_a_credential() -> sqlx::Result<()> {
    let app = test_support::postgres().await;
    let pool = &app.pool;
    migrate_home_assistant(pool).await.unwrap();
    let columns: Vec<String> = sqlx::query_scalar(
        "select column_name::text from information_schema.columns
         where table_schema='public' and table_name='home_assistant_connection'
         order by column_name",
    )
    .fetch_all(pool)
    .await?;
    assert_eq!(columns, ["revision", "singleton", "source_id", "url"]);
    let (url, source_id, revision): (String, Uuid, Uuid) =
        sqlx::query_as("select url, source_id, revision from home_assistant_connection")
            .fetch_one(pool)
            .await?;
    assert_eq!(url, "supervisor");
    for forbidden in [
        "insert into home_assistant_connection default values",
        "update home_assistant_connection set url = 'https://other.example'",
    ] {
        assert!(sqlx::query(forbidden).execute(pool).await.is_err());
    }
    migrate_home_assistant(pool).await.expect("restart App");
    let sources: Vec<(String, Uuid)> =
        sqlx::query_as("select url, source_id from home_assistant_source for share")
            .fetch_all(pool)
            .await?;
    assert_eq!(sources, [(url, source_id)]);
    let current: Uuid = sqlx::query_scalar(
        "select source_id from home_assistant_connection where revision = $1 for share",
    )
    .bind(revision)
    .fetch_one(pool)
    .await?;
    assert_eq!(current, source_id);
    Ok(())
}

#[tokio::test]
async fn upgrading_tailnet_read_failures_preserves_the_previous_explanation() -> sqlx::Result<()> {
    let db = test_support::postgres().await;
    let pool = &db.pool;
    bundled_migrator()
        .run_to(39, pool)
        .await
        .expect("old schema");
    sqlx::query("insert into tailscale_connection (secret, read_failure) values ($1, $2)")
        .bind("fixture-credential")
        .bind("The previous read failed.")
        .execute(pool)
        .await?;

    migrate(pool).await.expect("upgrade workshop");
    let failure: (String, Option<String>) =
        sqlx::query_as("select read_failure, read_failure_code from tailscale_connection")
            .fetch_one(pool)
            .await?;
    assert_eq!(failure, ("The previous read failed.".into(), None));
    Ok(())
}

#[tokio::test]
async fn upgrading_retains_climate_bindings_and_accepts_a_second_device() -> sqlx::Result<()> {
    let db = test_support::postgres().await;
    let pool = &db.pool;
    bundled_migrator().run_to(31, pool).await.unwrap();
    let place: Uuid = sqlx::query_scalar(
        "insert into places (id, kind, name, column_count, row_count)
         values (gen_random_uuid(), 'shelf', 'Old shelf', 1, 1) returning id",
    )
    .fetch_one(pool)
    .await?;
    let (revision, source): (Uuid, Uuid) = sqlx::query_as(
        "insert into place_climate_bindings
         (place_id, revision, device_id, device_name, source, source_id, humidity)
         values ($1, gen_random_uuid(), 'old', 'Humidity', 'https://ha.example',
                 gen_random_uuid(), 'sensor.humidity') returning revision, source_id",
    )
    .bind(place)
    .fetch_one(pool)
    .await?;
    migrate(pool).await.expect("upgrade inventory");
    sqlx::query(
        "insert into place_climate_bindings
         (place_id, revision, device_id, device_name, source, source_id, temperature)
         values ($1, gen_random_uuid(), 'new', 'Temperature', 'https://ha.example', $2, 'sensor.temp')",
    )
    .bind(place)
    .bind(source)
    .execute(pool)
    .await?;
    let preserved: Uuid = sqlx::query_scalar(
        "select revision from place_climate_bindings where place_id = $1 and device_id = 'old'
         and device_name = 'Humidity' and source = 'https://ha.example' and source_id = $2
         and humidity = 'sensor.humidity' and temperature is null and power is null and energy is null",
    )
    .bind(place)
    .bind(source)
    .fetch_one(pool)
    .await?;
    assert_eq!(preserved, revision);
    Ok(())
}

#[tokio::test]
async fn home_assistant_profiles_hold_only_the_ingress_id_for_personal_ai() -> sqlx::Result<()> {
    let app = test_support::postgres().await;
    let pool = &app.pool;
    migrate_home_assistant(pool).await.unwrap();
    let columns: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "select column_name::text, data_type::text, column_default
         from information_schema.columns where table_schema='public' and table_name='profiles'",
    )
    .fetch_all(pool)
    .await?;
    assert_eq!(columns, [("id".into(), "uuid".into(), None)]);
    let user = Uuid::new_v4();
    let provider = || {
        sqlx::query(
            "insert into ai_providers (id, owner_id, kind, sealed_key)
             values (gen_random_uuid(), $1, 'openai', 'fixture')",
        )
        .bind(user)
        .execute(pool)
    };
    let error = provider().await.unwrap_err();
    assert!(
        error
            .as_database_error()
            .unwrap()
            .is_foreign_key_violation()
    );
    for _ in 0..2 {
        sqlx::query("insert into profiles(id) values($1) on conflict do nothing")
            .bind(user)
            .execute(pool)
            .await?;
    }
    provider().await?;
    let before = history(pool).await;
    migrate_home_assistant(pool).await.unwrap();
    assert_eq!(history(pool).await, before);
    let owners: Vec<Uuid> = sqlx::query_scalar("select owner_id from ai_providers")
        .fetch_all(pool)
        .await?;
    assert_eq!(owners, [user]);
    Ok(())
}

#[tokio::test]
async fn standalone_ai_upgrade_rejects_foreign_settings_then_resumes() -> sqlx::Result<()> {
    let db = test_support::postgres().await;
    let pool = &db.pool;
    let mut baseline = sqlx::migrate!("./migrations/standalone");
    baseline.dangerous_set_table_name(MIGRATION_HISTORY);
    baseline.run_to(0, pool).await.unwrap();
    // A foreign table must stop the upgrade, leaving the previous release's schema intact.
    sqlx::query("create table ai_chatgpt_host (host_id uuid)")
        .execute(pool)
        .await?;
    assert!(matches!(
        migrate_standalone(pool).await,
        Err(MigrateError::ExecuteMigration(_, 34))
    ));
    let before = history(pool).await;
    // A later shared migration must not run ahead of a pending local migration.
    assert_eq!(before.last().unwrap().0, 33);
    sqlx::raw_sql(
        "alter table ai_chatgpt_host rename to unrelated_host;
         insert into profiles (id, name) values (gen_random_uuid(), 'Ada');
         insert into spools (id, remaining_weight_grams, starting_weight_grams, bought_as)
            values (gen_random_uuid(), 720, 1000, 'spool')",
    )
    .execute(pool)
    .await?;

    migrate_standalone(pool).await.expect("upgrade from 0033");
    assert!(history(pool).await.starts_with(&before));
    let saved: (String, i32) =
        sqlx::query_as("select name, remaining_weight_grams::int from profiles cross join spools")
            .fetch_one(pool)
            .await?;
    assert_eq!(saved, ("Ada".into(), 720));
    assert_empty_ai_settings(pool).await;
    Ok(())
}

#[test]
fn every_filament_migration_has_a_unique_version_across_all_folders() {
    let shared = sqlx::migrate!("./migrations");
    let standalone = sqlx::migrate!("./migrations/standalone");
    let app = sqlx::migrate!("./migrations/home-assistant");
    let bundle = sqlx::migrate!("./migrations/bundled");
    let mut versions = BTreeSet::new();
    for migration in shared
        .iter()
        .chain(standalone.iter())
        .chain(app.iter())
        .chain(bundle.iter())
    {
        assert!(
            versions.insert(migration.version),
            "duplicate migration {}",
            migration.version
        );
    }
}

#[tokio::test]
async fn local_and_bundled_databases_cannot_switch_hosts() {
    let standalone = test_support::postgres().await;
    migrate_standalone(&standalone.pool)
        .await
        .expect("standalone");
    let before = history(&standalone.pool).await;
    assert!(matches!(
        migrate(&standalone.pool).await,
        Err(MigrateError::VersionMissing(_))
    ));
    assert!(matches!(
        migrate_home_assistant(&standalone.pool).await,
        Err(MigrateError::VersionMissing(33))
    ));
    assert_eq!(history(&standalone.pool).await, before);

    let bundled = test_support::postgres().await;
    let pool = &bundled.pool;
    bundled_migrator()
        .run_to(11, pool)
        .await
        .expect("older inventory");
    let before = history(pool).await;
    let error = migrate_standalone(pool).await.expect_err("not empty");
    assert!(matches!(error, MigrateError::VersionMismatch(0)));
    let error = migrate_home_assistant(pool).await.expect_err("not empty");
    assert!(matches!(error, MigrateError::VersionMismatch(0)));
    assert_eq!(history(pool).await, before);
    migrate(pool).await.expect("upgrade bundled");
    assert!(history(pool).await.starts_with(&before));
    assert!(matches!(
        migrate_standalone(pool).await,
        Err(MigrateError::VersionMissing(43))
    ));
    assert!(matches!(
        migrate_home_assistant(pool).await,
        Err(MigrateError::VersionMissing(43))
    ));
    migrate(pool).await.expect("restart bundled");
}

#[tokio::test]
async fn home_assistant_rejects_other_hosts_and_local_recovery() {
    let app = test_support::postgres().await;
    let pool = &app.pool;
    migrate_home_assistant(pool).await.unwrap();
    let before = history(pool).await;
    assert!(matches!(
        migrate(pool).await,
        Err(MigrateError::VersionMissing(_))
    ));
    assert!(matches!(
        migrate_standalone(pool).await,
        Err(MigrateError::VersionMissing(37))
    ));
    for action in ["list", "recover-admin"] {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_filament-service"))
            .args(["permissions", action])
            .env("DATABASE_URL", &app.url)
            .env("FILAMENT_MODE", "standalone")
            .env_remove("RUST_LOG")
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1), "{action}");
        let logs = String::from_utf8_lossy(&result.stdout);
        let codes: Vec<_> = logs
            .lines()
            .filter_map(|line| line.rsplit_once(" code=").map(|(_, code)| code))
            .collect();
        assert_eq!(codes, ["not_standalone_database"], "{action}: {logs}");
    }
    assert_eq!(history(pool).await, before);
    migrate_home_assistant(pool).await.expect("restart App");
}

#[tokio::test]
async fn standalone_resumes_after_the_baseline() {
    let postgres = test_support::postgres().await;
    let pool = &postgres.pool;
    let mut baseline = sqlx::migrate!("./migrations/standalone");
    baseline.dangerous_set_table_name(MIGRATION_HISTORY);
    baseline.run_to(0, pool).await.expect("baseline only");
    // Even an inventory that predates local sign-in belongs to the local host.
    assert!(matches!(
        migrate_home_assistant(pool).await,
        Err(MigrateError::VersionMismatch(0))
    ));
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

#[tokio::test]
async fn standalone_keeps_an_already_applied_view_checksum() {
    use sqlx::{
        SqlSafeStr,
        migrate::{Migration, MigrationType, Migrator},
    };

    let instance = test_support::postgres().await;
    let baseline = sqlx::migrate!("./migrations/standalone");
    let shared = sqlx::migrate!("./migrations");
    let legacy = Migration::new(
        32,
        "Filament places".into(),
        MigrationType::Simple,
        include_str!("../../migration-history/0032_filament_places.sql").into_sql_str(),
        false,
    );
    let mut old = Migrator::with_migrations(
        baseline
            .iter()
            .chain(shared.iter())
            .cloned()
            .chain([legacy])
            .collect(),
    );
    old.dangerous_set_table_name(MIGRATION_HISTORY);
    old.run_to(39, &instance.pool).await.unwrap();
    let before = history(&instance.pool).await;
    migrate_standalone(&instance.pool).await.unwrap();
    assert!(history(&instance.pool).await.starts_with(&before));
    let name: String = sqlx::query_scalar(
        "insert into places (id, kind, name, column_count, row_count)
         values (gen_random_uuid(), 'shelf', 'Original', 1, 1)
         returning name",
    )
    .fetch_one(&instance.pool)
    .await
    .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, String>("select name from filament_places")
            .fetch_one(&instance.pool)
            .await
            .unwrap(),
        name,
    );
}

async fn corrupt_checksum(pool: &PgPool, version: i64) {
    sqlx::query("update _filament_migrations set checksum = '' where version = $1")
        .bind(version)
        .execute(pool)
        .await
        .expect("corrupt checksum");
}

#[tokio::test]
async fn all_hosts_reject_changed_migrations_including_the_host_specific_ones() {
    let bundled = test_support::postgres().await;
    migrate(&bundled.pool).await.expect("bundled");
    corrupt_checksum(&bundled.pool, 43).await;
    assert!(matches!(
        migrate(&bundled.pool).await,
        Err(MigrateError::VersionMismatch(43))
    ));

    let standalone = test_support::postgres().await;
    let pool = &standalone.pool;
    migrate_standalone(pool).await.expect("standalone");
    for version in [36, 35, 34, 33, 13, 0] {
        corrupt_checksum(pool, version).await;
        assert!(matches!(
            migrate_standalone(pool).await,
            Err(MigrateError::VersionMismatch(v)) if v == version
        ));
    }

    let app = test_support::postgres().await;
    migrate_home_assistant(&app.pool).await.unwrap();
    for version in [37, 35, 34, 0] {
        corrupt_checksum(&app.pool, version).await;
        assert!(matches!(
            migrate_home_assistant(&app.pool).await,
            Err(MigrateError::VersionMismatch(v)) if v == version
        ));
    }
}
