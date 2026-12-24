//! The Workshop migrates each registered owner without starting any app.

#[path = "workshop_schema/production.rs"]
mod production;

use std::process::Output;
use std::time::Duration;

use test_support::Postgres;
use tokio::process::Command;

async fn migrate(
    phase: &str,
    host_url: &str,
    machines: Option<&Postgres>,
    filament: Option<&Postgres>,
    production: Option<(&Postgres, bool)>,
) -> Output {
    let folder = tempfile::tempdir().expect("disposable working directory");
    let mut command = Command::new(env!("CARGO_BIN_EXE_prism3d"));
    command
        .current_dir(folder.path())
        .env_clear()
        .arg("migrate")
        .env("DATABASE_URL", host_url)
        .env("PRISM3D_SESSION_KEY", "not a session key")
        .env("PRISM3D_BIND", "not a listener")
        .env(
            "PRISM3D_SETTINGS_KEY_FILE",
            "/missing-workshop-schema-test-key",
        )
        .kill_on_drop(true);
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    if let Some(db) = machines {
        command.env("PRISM3D_MACHINES_DATABASE_URL", &db.url);
    }
    command.env(
        "PRISM3D_FILAMENT_DATABASE_URL",
        filament.map_or("", |db| db.url.as_str()),
    );
    if let Some((db, installed)) = production {
        command
            .env(
                "WORKFLOW_PROFILE",
                if installed {
                    "with_workflow"
                } else {
                    "without_workflow"
                },
            )
            .env("PRISM3D_PRODUCTION_DATABASE_URL", &db.url)
            .env(
                "PRISM3D_HOST_GRANT_HISTORY",
                "ea80f581-86b5-404f-91a9-f2910c560534",
            );
    }
    // Fresh stores may need several seconds of PostgreSQL WAL writes.
    // The invalid bind and session settings still prove that no app started.
    tokio::time::timeout(Duration::from_secs(60), command.output())
        .await
        .unwrap_or_else(|_| panic!("{phase}: migration command did not exit within 60 seconds"))
        .expect("start workshop schema command")
}

#[tokio::test]
async fn the_migration_command_provisions_each_configured_store_without_starting_apps() {
    let (host, machines, filament, production) = tokio::join!(
        test_support::postgres(),
        test_support::postgres(),
        test_support::postgres(),
        test_support::postgres(),
    );
    assert_eq!(
        migrate("blank Host URL", "", Some(&machines), None, None)
            .await
            .status
            .code(),
        Some(1)
    );
    assert_eq!(
        migrate("no Machines", &host.url, None, None, None)
            .await
            .status
            .code(),
        Some(1)
    );
    for (phase, inventory, queue) in [
        ("workshop only", None, false),
        ("workshop with new inventory", Some(&filament), false),
        ("workshop with new queue", None, true),
        ("all stores on restart", Some(&filament), true),
    ] {
        let completed = migrate(
            phase,
            &host.url,
            Some(&machines),
            inventory,
            Some((&production, queue)),
        )
        .await;
        assert!(
            completed.status.success(),
            "{phase}: bootstrap exited {}: {} {}",
            completed.status,
            String::from_utf8_lossy(&completed.stderr),
            String::from_utf8_lossy(&completed.stdout)
        );
        assert_schema(&host, [true, false, false, false]).await;
        assert_schema(&machines, [false, true, false, false]).await;
        assert_schema(&production, [false, false, false, queue]).await;
        if phase == "workshop only" {
            assert_schema(&filament, [false; 4]).await;
        } else {
            assert_schema(&filament, [false, false, true, false]).await;
        }
    }
    let setup_codes: i64 =
        sqlx::query_scalar("select count(*) from join_codes where kind = 'setup'")
            .fetch_one(&host.pool)
            .await
            .expect("read setup codes");
    assert_eq!(setup_codes, 0);
}

async fn assert_schema(db: &Postgres, owners: [bool; 4]) {
    let (present, histories, old_column): (Vec<bool>, Vec<String>, bool) = sqlx::query_as(
        "select array(select to_regclass('public.' || name) is not null
                      from unnest(array['profiles','printers','spools','plate_requests',
                                        'production_submissions','production_requests','production_jobs',
                                        'production_bed_reviews','production_start_authorizations',
                                        'projects']) name),
                array(select tablename::text from pg_tables
                      where schemaname = 'public' and tablename like '%migrations'),
                exists (select from information_schema.columns
                        where table_schema = 'public' and table_name = 'jobs'
                          and column_name = 'dispatch_review_id')",
    )
    .fetch_one(&db.pool)
    .await
    .expect("inspect owner schema");
    assert_eq!(present[..4], owners);
    assert_eq!(present[4..], [false; 6]);
    assert!(!old_column);
    if owners.into_iter().any(|installed| installed) {
        assert_eq!(histories, ["_sqlx_migrations"]);
        let versions: Vec<i64> =
            sqlx::query_scalar("select version from _sqlx_migrations order by version")
                .fetch_all(&db.pool)
                .await
                .unwrap();
        assert_eq!(versions, [1]);
    } else {
        assert!(histories.is_empty());
    }
}

#[tokio::test]
async fn migrate_provisions_a_fresh_sqlite_host_without_preparing_sign_in() {
    let folder = tempfile::tempdir().unwrap();
    let machines = test_support::postgres().await;
    let path = folder.path().join("host.sqlite3");
    let mut command = Command::new(env!("CARGO_BIN_EXE_prism3d"));
    command
        .current_dir(folder.path())
        .env_clear()
        .arg("migrate")
        .env("PRISM3D_MACHINES_DATABASE_URL", &machines.url)
        .env("PRISM3D_FILAMENT_DATABASE_URL", "")
        .kill_on_drop(true);
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    let output = tokio::time::timeout(Duration::from_secs(60), command.output())
        .await
        .unwrap()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_schema(&machines, [false, true, false, false]).await;

    let host = prism3d_host::HostPool::connect_existing(None, &path)
        .await
        .unwrap();
    assert!(prism3d_host::validate_local_database(&host).await.unwrap());
    let host = host.sqlite().expect("native SQLite Host");
    let (profiles, codes, keys): (i64, i64, i64) = sqlx::query_as(
        "select (select count(*) from profiles), (select count(*) from join_codes),
                (select count(*) from ai_settings_key_check)",
    )
    .fetch_one(host)
    .await
    .unwrap();
    assert_eq!((profiles, codes, keys), (0, 0, 0));
}

#[tokio::test]
async fn migrate_a_bad_host_does_not_initialize_peer_databases() {
    let (wrong_owner, machines, filament) = tokio::join!(
        test_support::machines_database(),
        test_support::postgres(),
        test_support::postgres(),
    );
    // A malformed PostgreSQL connection and a healthy database with the wrong
    // migration history must both stop the one-shot before it migrates peers.
    for (phase, url) in [
        ("unopenable Host", "postgres://["),
        ("wrong owner for Host", wrong_owner.url.as_str()),
    ] {
        let refused = migrate(phase, url, Some(&machines), Some(&filament), None).await;
        assert_eq!(refused.status.code(), Some(1), "{phase}");
        assert_schema(&machines, [false; 4]).await;
        assert_schema(&filament, [false; 4]).await;
        assert_schema(&wrong_owner, [false, true, false, false]).await;
    }
}

#[tokio::test]
async fn a_database_selected_for_two_owners_cannot_gain_the_second_schema() {
    let (host, repaired_machines) =
        tokio::join!(test_support::postgres(), test_support::postgres());
    assert_eq!(
        migrate("duplicate database", &host.url, Some(&host), None, None)
            .await
            .status
            .code(),
        Some(1)
    );
    assert_schema(&host, [true, false, false, false]).await;
    assert!(
        migrate(
            "corrected database",
            &host.url,
            Some(&repaired_machines),
            None,
            None
        )
        .await
        .status
        .success()
    );
    assert_schema(&repaired_machines, [false, true, false, false]).await;
}
