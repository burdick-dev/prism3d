//! The Workshop migrates each registered owner without starting any app.

use std::process::Output;
use std::time::Duration;

use test_support::Postgres;
use tokio::process::Command;

async fn migrate(
    phase: &str,
    host: Option<&Postgres>,
    machines: Option<&Postgres>,
    filament: Option<&Postgres>,
    production: Option<(&Postgres, bool)>,
) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_prism3d"));
    command
        .env_clear()
        .arg("migrate")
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
    if let Some(db) = host {
        command.env("DATABASE_URL", &db.url);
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
    assert_eq!(
        migrate("no Host", None, None, None, None)
            .await
            .status
            .code(),
        Some(1)
    );
    let (host, machines, filament, production) = tokio::join!(
        test_support::postgres(),
        test_support::postgres(),
        test_support::postgres(),
        test_support::postgres(),
    );
    assert_eq!(
        migrate("no Machines", Some(&host), None, None, None)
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
            Some(&host),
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
async fn a_database_selected_for_two_owners_cannot_gain_the_second_schema() {
    let (host, repaired_machines) =
        tokio::join!(test_support::postgres(), test_support::postgres());
    assert_eq!(
        migrate("duplicate database", Some(&host), Some(&host), None, None)
            .await
            .status
            .code(),
        Some(1)
    );
    assert_schema(&host, [true, false, false, false]).await;
    assert!(
        migrate(
            "corrected database",
            Some(&host),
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
