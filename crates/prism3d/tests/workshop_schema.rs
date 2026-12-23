//! A release can prepare the existing workshop schema without starting any app.

use std::process::Output;
use std::time::Duration;

use test_support::Postgres;
use tokio::process::Command;

async fn migrate(workshop: Option<&Postgres>, filament: Option<&Postgres>) -> Output {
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
    // Two fresh stores may need several seconds of PostgreSQL WAL writes.
    // The invalid bind and session settings still prove that no app started.
    tokio::time::timeout(Duration::from_secs(60), command.output())
        .await
        .expect("one-shot bootstrap exits without listening")
        .expect("start workshop schema command")
}

#[tokio::test]
async fn the_migration_command_provisions_each_configured_store_without_starting_apps() {
    assert_eq!(migrate(None, None).await.status.code(), Some(1));
    let (workshop, filament) = tokio::join!(test_support::postgres(), test_support::postgres());
    assert!(migrate(Some(&workshop), None).await.status.success());
    for _ in 0..2 {
        let completed = migrate(Some(&workshop), Some(&filament)).await;
        assert!(
            completed.status.success(),
            "bootstrap failed: {}",
            String::from_utf8_lossy(&completed.stderr)
        );
    }
    for (pool, expected) in [
        (&workshop.pool, (true, false)),
        (&filament.pool, (false, true)),
    ] {
        let tables: (bool, bool) = sqlx::query_as(
            "select to_regclass('printers') is not null, to_regclass('spools') is not null",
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
