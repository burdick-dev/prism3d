//! A release can prepare the existing workshop schema without starting any app.

use std::process::Output;
use std::time::Duration;

use test_support::Postgres;
use tokio::process::Command;

async fn migrate(db: Option<&Postgres>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_prism3d"));
    command
        .arg("migrate")
        .env_remove("DATABASE_URL")
        .env("PRISM3D_SESSION_KEY", "not a session key")
        .env("PRISM3D_BIND", "not a listener")
        .env(
            "PRISM3D_SETTINGS_KEY_FILE",
            "/missing-workshop-schema-test-key",
        )
        .kill_on_drop(true);
    if let Some(db) = db {
        command.env("DATABASE_URL", &db.url);
    }
    tokio::time::timeout(Duration::from_secs(15), command.output())
        .await
        .expect("one-shot bootstrap exits without listening")
        .expect("start workshop schema command")
}

#[tokio::test]
async fn the_bootstrap_command_requires_only_its_database() {
    assert_eq!(migrate(None).await.status.code(), Some(1));
    let db = test_support::postgres().await;
    for _ in 0..2 {
        let completed = migrate(Some(&db)).await;
        assert!(
            completed.status.success(),
            "bootstrap failed: {}",
            String::from_utf8_lossy(&completed.stderr)
        );
    }
    let spools: bool = sqlx::query_scalar("select to_regclass('spools') is not null")
        .fetch_one(&db.pool)
        .await
        .expect("spool schema initialized");
    let setup_codes: i64 =
        sqlx::query_scalar("select count(*) from join_codes where kind = 'setup'")
            .fetch_one(&db.pool)
            .await
            .expect("read setup codes");
    assert!(spools);
    assert_eq!(setup_codes, 0);
}
