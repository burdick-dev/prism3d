//! A release can prepare the existing workshop schema without starting any app.

use std::process::Output;
use std::time::Duration;

use test_support::Postgres;
use tokio::process::Command;

async fn migrate(
    phase: &str,
    workshop: Option<&Postgres>,
    filament: Option<&Postgres>,
    production: Option<&Postgres>,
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
    if let Some(db) = workshop {
        command.env("DATABASE_URL", &db.url);
    }
    if let Some(db) = filament {
        command.env("PRISM3D_FILAMENT_DATABASE_URL", &db.url);
    }
    if let Some(db) = production {
        command
            .env("WORKFLOW_PROFILE", "with_workflow")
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
        migrate("no database", None, None, None).await.status.code(),
        Some(1)
    );
    let (workshop, filament) = tokio::join!(test_support::postgres(), test_support::postgres());
    let production = test_support::postgres().await;
    for (phase, inventory, queue) in [
        ("workshop only", None, None),
        ("workshop with new inventory", Some(&filament), None),
        ("workshop with new queue", None, Some(&production)),
        ("all stores on restart", Some(&filament), Some(&production)),
    ] {
        let completed = migrate(phase, Some(&workshop), inventory, queue).await;
        assert!(
            completed.status.success(),
            "{phase}: bootstrap exited {}: {} {}",
            completed.status,
            String::from_utf8_lossy(&completed.stderr),
            String::from_utf8_lossy(&completed.stdout)
        );
    }
    for (pool, expected) in [
        (&workshop.pool, (true, false, false)),
        (&filament.pool, (false, true, false)),
        (&production.pool, (false, false, true)),
    ] {
        let tables: (bool, bool, bool) = sqlx::query_as(
            "select to_regclass('printers') is not null, to_regclass('spools') is not null,
                    to_regclass('plate_requests') is not null",
        )
        .fetch_one(pool)
        .await
        .expect("inspect owner schema");
        assert_eq!(tables, expected);
    }
    let setup_codes: i64 =
        sqlx::query_scalar("select count(*) from join_codes where kind = 'setup'")
            .fetch_one(&workshop.pool)
            .await
            .expect("read setup codes");
    assert_eq!(setup_codes, 0);
}
