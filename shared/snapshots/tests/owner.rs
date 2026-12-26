use std::fs;
use std::path::Path;
use std::sync::Arc;

use prism3d_contracts::snapshots_v1::*;
use prism3d_snapshots::{Config, Database, Inventory, Participant, Schema};
use sea_query::Query;
use sqlx::{SqlitePool, migrate::Migrator, sqlite::SqliteConnectOptions};
use tempfile::TempDir;
use tokio::sync::Notify;
use uuid::Uuid;

static MIGRATIONS: Migrator = sqlx::migrate!("tests/fixtures");

fn private() -> TempDir {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    builder.tempdir().unwrap()
}

async fn local(dir: &TempDir) -> SqlitePool {
    let pool = SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(dir.path().join("owner.db"))
            .create_if_missing(true),
    )
    .await
    .unwrap();
    MIGRATIONS.run(&pool).await.unwrap();
    pool
}

fn point() -> SnapshotKey {
    SnapshotKey {
        history: History {
            installation: Uuid::from_u128(1).into(),
            timeline: Uuid::from_u128(2).into(),
        },
        id: Uuid::from_u128(3).into(),
    }
}

fn participant(db: Database, directory: &Path, inventory: Option<Inventory>) -> Participant {
    db.participant(
        Config {
            namespace: Uuid::from_u128(4).into(),
            directory: directory.canonicalize().unwrap(),
            requirements: Vec::new(),
        },
        Schema {
            module: Module::Production,
            tables: &["_sqlx_migrations", "sample"],
            sequences: &[],
            inventory,
        },
    )
}

async fn capture(owner: &Participant) -> Result<OwnerCapture, SnapshotError> {
    let grant = owner.grant(point(), OwnerAction::Capture);
    owner.port.capture(&grant, point()).await
}

async fn open(
    owner: &Participant,
    image: OwnerImage,
) -> Result<Box<dyn SnapshotBytes>, SnapshotError> {
    let grant = owner.grant(point(), OwnerAction::Open(image));
    owner.port.open_image(&grant, point(), image).await
}

async fn release(owner: &Participant) {
    let grant = owner.grant(point(), OwnerAction::Release);
    owner.port.release(&grant, point()).await.unwrap();
}

async fn concurrent(db: Database, write: impl Future<Output = ()>) -> Vec<u8> {
    let root = private();
    let selected = Arc::new(Notify::new());
    let committed = Arc::new(Notify::new());
    let entered = selected.clone();
    let resume = committed.clone();
    let inventory: Inventory = Box::new(move |mut view| {
        let (entered, resume) = (entered.clone(), resume.clone());
        Box::pin(async move {
            let query = Query::select().column("version").from("sample").take();
            assert_eq!(view.all::<(i32,)>(query.clone()).await?, [(7,)]);
            entered.notify_one();
            resume.notified().await;
            assert_eq!(view.all::<(i32,)>(query).await?, [(7,)]);
            Ok(Vec::new())
        })
    });
    let owner = participant(db, root.path(), Some(inventory));
    let writer = async {
        selected.notified().await;
        write.await;
        committed.notify_one();
    };
    let request = capture(&owner);
    tokio::pin!(request);
    let report = tokio::select! {
        result = &mut request => panic!("capture ended before concurrent write: {result:?}"),
        () = writer => request.await.unwrap(),
    };
    let mut reader = open(&owner, report.image).await.unwrap();
    release(&owner).await;
    assert_eq!(reader.read(&mut []).await, Err(SnapshotError::Conflict));
    let mut bytes = Vec::new();
    let mut buffer = [0; 1024];
    loop {
        let n = reader.read(&mut buffer).await.unwrap();
        if n == 0 {
            return bytes;
        }
        bytes.extend_from_slice(&buffer[..n]);
    }
}

#[tokio::test]
async fn sqlite_inventory_reads_the_online_backup_not_new_live_commits() {
    let db = private();
    let pool = local(&db).await;
    let bytes = concurrent(Database::sqlite(&pool, &MIGRATIONS), async {
        sqlx::query("update sample set version = 8")
            .execute(&pool)
            .await
            .unwrap();
    })
    .await;
    let path = db.path().join("restored.db");
    fs::write(&path, bytes).unwrap();
    let image = rusqlite::Connection::open(path).unwrap();
    let value: i32 = image
        .query_row("select version from sample", [], |r| r.get(0))
        .unwrap();
    assert_eq!(value, 7);
    assert_eq!(
        sqlx::query_scalar::<_, i32>("select version from sample")
            .fetch_one(&pool)
            .await
            .unwrap(),
        8
    );
}

#[tokio::test]
async fn postgres_rows_and_inventory_keep_the_same_transaction_during_concurrent_writes() {
    let db = test_support::postgres().await;
    MIGRATIONS.run(&db.pool).await.unwrap();
    let bytes = concurrent(Database::postgres(&db.pool, &MIGRATIONS), async {
        sqlx::query("update sample set version = 8")
            .execute(&db.pool)
            .await
            .unwrap();
    })
    .await;
    let rows: Vec<(String, serde_json::Value)> = std::str::from_utf8(&bytes)
        .unwrap()
        .lines()
        .map(|row| serde_json::from_str(row).unwrap())
        .collect();
    assert_eq!(
        rows[1],
        ("sample".into(), serde_json::json!({"version": 7}))
    );
    assert_eq!(
        sqlx::query_scalar::<_, i32>("select version from sample")
            .fetch_one(&db.pool)
            .await
            .unwrap(),
        8
    );
}

#[tokio::test]
async fn a_new_table_or_unregistered_sequence_cannot_disappear_from_an_export() {
    let db = test_support::postgres().await;
    MIGRATIONS.run(&db.pool).await.unwrap();
    let root = private();
    let owner = participant(Database::postgres(&db.pool, &MIGRATIONS), root.path(), None);
    for statement in [
        "create table new_data (id int)",
        "drop table new_data; create sequence next_item",
        "drop sequence next_item; create schema other; create table other.data (id int)",
    ] {
        sqlx::raw_sql(statement).execute(&db.pool).await.unwrap();
        assert_eq!(capture(&owner).await, Err(SnapshotError::ExportFailed));
        release(&owner).await;
    }
}

#[tokio::test]
async fn a_foreign_table_prevents_sqlite_capture_and_release_removes_the_partial_file() {
    let db = private();
    let pool = local(&db).await;
    sqlx::query("create table unexpected (id int)")
        .execute(&pool)
        .await
        .unwrap();
    let root = private();
    let owner = participant(Database::sqlite(&pool, &MIGRATIONS), root.path(), None);
    assert_eq!(capture(&owner).await, Err(SnapshotError::ExportFailed));
    release(&owner).await;
    assert_eq!(root.path().read_dir().unwrap().count(), 0);
}

#[tokio::test]
async fn restart_rejects_stale_grants_and_never_overwrites_or_substitutes_images() {
    let db = private();
    let pool = local(&db).await;
    let root = private();
    let bind = || participant(Database::sqlite(&pool, &MIGRATIONS), root.path(), None);
    let original = bind();
    let report = capture(&original).await.unwrap();
    let image = report.image;
    let stale = original.grant(point(), OwnerAction::Open(image));
    drop(original);
    let owner = bind();
    assert_eq!(capture(&owner).await, Err(SnapshotError::ExportFailed));
    assert_eq!(
        owner.port.open_image(&stale, point(), image).await.err(),
        Some(SnapshotError::Forbidden)
    );
    let mut changed = image;
    changed.owner.module = Module::Filament;
    assert_eq!(
        open(&owner, changed).await.err(),
        Some(SnapshotError::Missing)
    );
    let mut changed = image;
    changed.image.id = Uuid::new_v4().into();
    assert_eq!(
        open(&owner, changed).await.err(),
        Some(SnapshotError::Unverified)
    );
    let mut changed = image;
    changed.image.content.bytes += 1;
    assert_eq!(
        open(&owner, changed).await.err(),
        Some(SnapshotError::Unverified)
    );
    let mut reader = open(&owner, image).await.unwrap();
    release(&owner).await;
    assert_eq!(reader.read(&mut [0; 24]).await, Ok(24));
    assert_eq!(
        open(&owner, image).await.err(),
        Some(SnapshotError::Unverified)
    );
}
