use prism3d_contracts::snapshots_v1::{
    History, Module, OwnerAction, OwnerCapture, RegisteredOwner, SnapshotKey,
};
use prism3d_snapshots::Config;
use sha2::{Digest, Sha256};

use super::*;
use crate::database::{Pool, query_pool};
use crate::printers::timelapses::{fixtures, managed::store};
use crate::test_database::Database;

const LINEAGE: Uuid = Uuid::from_u128(11);
const OBJECT: Uuid = Uuid::from_u128(21);

async fn capture(pool: &Pool, lineage: Option<Uuid>) -> Result<OwnerCapture, SnapshotError> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let directory = builder.tempdir().unwrap();
    let participant = pool.snapshot(
        Config {
            namespace: Uuid::from_u128(1).into(),
            directory: directory.path().canonicalize().unwrap(),
            requirements: Vec::new(),
        },
        lineage,
    );
    let key = SnapshotKey {
        history: History {
            installation: Uuid::from_u128(2).into(),
            timeline: Uuid::from_u128(3).into(),
        },
        id: Uuid::new_v4().into(),
    };
    let grant = participant.grant(key, OwnerAction::Capture);
    participant.port.capture(&grant, key).await
}

async fn bound() -> Database {
    let db = Database::new().await;
    store::bind(&db.pool, Some(LINEAGE)).await.unwrap();
    db
}

// A journal entry alone is not a clip link, even when it has an object ID.
async fn journal(pool: &Pool, object: Option<Uuid>, retirement: i16) -> Uuid {
    let (clip, revision) = fixtures::clip(pool, b"abc").await;
    let insert = Query::insert()
        .into_table(MEDIA)
        .columns([
            "write_id",
            "source_clip",
            "source_revision",
            "operation_id",
            "purpose",
            "location_id",
            "bytes",
            "sha256",
            "object_id",
            "retirement",
        ])
        .values_panic([
            Uuid::new_v4().into(),
            clip.into(),
            revision.into(),
            revision.into(),
            "migrate".into(),
            Uuid::from_u128(12).into(),
            3_i32.into(),
            Sha256::digest(b"abc").to_vec().into(),
            object.into(),
            retirement.into(),
        ])
        .take();
    query_pool!(pool, insert, query_with, execute).unwrap();
    clip
}

async fn link(pool: &Pool, object: Uuid) {
    let clip = journal(pool, Some(object), 0).await;
    let update = Query::update()
        .table("timelapses")
        .value("media_id", object)
        .value("video", None::<Vec<u8>>)
        .and_where(Expr::col("id").eq(clip))
        .take();
    assert_eq!(
        query_pool!(pool, update, query_with, execute)
            .unwrap()
            .rows_affected(),
        1
    );
}

#[tokio::test]
async fn only_committed_links_are_reported_and_equal_payloads_keep_distinct_ids() {
    let db = bound().await;
    let pool = &db.pool;
    let other = Uuid::from_u128(22);
    link(pool, OBJECT).await;
    link(pool, other).await;
    journal(pool, None, 0).await;
    journal(pool, Some(Uuid::from_u128(23)), 0).await;
    journal(pool, Some(Uuid::from_u128(24)), 1).await;
    journal(pool, Some(Uuid::from_u128(25)), 2).await;

    let mut report = capture(pool, Some(LINEAGE)).await.unwrap();
    assert_eq!(
        report.image.owner,
        RegisteredOwner {
            module: Module::Machines,
            namespace: Uuid::from_u128(0x9eb4a214_7070_4fa8_85a2_d71d92d9c7ef).into(),
        }
    );
    report.objects.sort_by_key(|r| Uuid::from(r.object));
    assert_eq!(
        report.objects,
        [OBJECT, other].map(|id| ObjectRef {
            object: id.into(),
            content: Content {
                bytes: 3,
                sha256: Sha256::digest(b"abc").into(),
            },
        })
    );
}

#[tokio::test]
async fn inline_only_images_do_not_require_or_adopt_storage() {
    let db = Database::new().await;
    fixtures::clip(&db.pool, b"inline").await;
    assert_eq!(
        capture(&db.pool, Some(LINEAGE)).await,
        Err(SnapshotError::Conflict)
    );
    assert_eq!(capture(&db.pool, None).await.unwrap().objects, vec![]);
}

#[tokio::test]
async fn bound_images_require_the_trusted_lineage_even_before_the_first_link() {
    let db = bound().await;
    for lineage in [None, Some(Uuid::from_u128(99))] {
        assert_eq!(
            capture(&db.pool, lineage).await,
            Err(SnapshotError::Conflict)
        );
    }
    assert_eq!(
        capture(&db.pool, Some(LINEAGE)).await.unwrap().objects,
        vec![]
    );
}

#[tokio::test]
async fn an_unknown_storage_contract_cannot_interpret_a_link() {
    let db = bound().await;
    link(&db.pool, OBJECT).await;
    let update = Query::update()
        .table(HISTORY)
        .value("contract_version", 99_i32)
        .take();
    query_pool!(&db.pool, update, query_with, execute).unwrap();
    assert_eq!(
        capture(&db.pool, Some(LINEAGE)).await,
        Err(SnapshotError::Conflict)
    );
}

#[tokio::test]
async fn a_retired_link_invalidates_the_whole_report() {
    let db = bound().await;
    link(&db.pool, OBJECT).await;
    link(&db.pool, Uuid::from_u128(22)).await;
    for retirement in [1_i16, 2] {
        let update = Query::update()
            .table(MEDIA)
            .value("retirement", retirement)
            .and_where(Expr::col("object_id").eq(OBJECT))
            .take();
        query_pool!(&db.pool, update, query_with, execute).unwrap();
        assert_eq!(
            capture(&db.pool, Some(LINEAGE)).await,
            Err(SnapshotError::Unverified)
        );
    }
}

// Simulate a damaged restore in the disposable database. Never return a
// connection with disabled constraints to the pool.
async fn damage(pool: &Pool, postgres: &'static str, sqlite: &'static str) {
    match pool {
        Pool::Postgres(pool) => {
            sqlx::raw_sql(postgres).execute(pool).await.unwrap();
        }
        Pool::Sqlite(pool) => {
            let mut connection = pool.acquire().await.unwrap();
            connection.close_on_drop();
            sqlx::raw_sql(sqlite)
                .execute(&mut *connection)
                .await
                .unwrap();
        }
    }
}

#[tokio::test]
async fn a_dangling_clip_is_not_an_empty_inventory() {
    let db = bound().await;
    link(&db.pool, OBJECT).await;
    damage(
        &db.pool,
        "alter table timelapses drop constraint timelapses_media_id_fkey;
         delete from timelapse_media",
        "pragma foreign_keys = off; delete from timelapse_media",
    )
    .await;
    assert_eq!(
        capture(&db.pool, Some(LINEAGE)).await,
        Err(SnapshotError::Unverified)
    );
}

#[tokio::test]
async fn a_link_without_a_binding_cannot_pass_as_inline_only() {
    let db = bound().await;
    link(&db.pool, OBJECT).await;
    damage(
        &db.pool,
        "alter table timelapse_media drop constraint timelapse_media_storage_id_fkey;
         delete from timelapse_storage",
        "pragma foreign_keys = off; delete from timelapse_storage",
    )
    .await;
    assert_eq!(
        capture(&db.pool, None).await,
        Err(SnapshotError::Unverified)
    );
}

#[tokio::test]
async fn a_malformed_publication_digest_cannot_be_pinned() {
    let db = bound().await;
    link(&db.pool, OBJECT).await;
    damage(
        &db.pool,
        "alter table timelapse_media drop constraint timelapse_media_sha256_check;
         update timelapse_media set sha256 = decode('ff', 'hex')",
        "pragma ignore_check_constraints = on; update timelapse_media set sha256 = x'ff'",
    )
    .await;
    assert_eq!(
        capture(&db.pool, Some(LINEAGE)).await,
        Err(SnapshotError::Unverified)
    );
}

#[tokio::test]
async fn an_empty_managed_video_cannot_be_pinned() {
    let db = bound().await;
    link(&db.pool, OBJECT).await;
    damage(
        &db.pool,
        "alter table timelapse_media drop constraint timelapse_media_bytes_check;
         update timelapse_media set bytes = 0",
        "pragma ignore_check_constraints = on; update timelapse_media set bytes = 0",
    )
    .await;
    assert_eq!(
        capture(&db.pool, Some(LINEAGE)).await,
        Err(SnapshotError::Unverified)
    );
}
