use prism3d_contracts::snapshots_v1::{Header, History, Product, Release, ReleaseBuild};
use test_support::HostDatabase;

use super::*;
use crate::snapshots::record::Phase;

fn header() -> Header {
    Header {
        key: SnapshotKey {
            history: History {
                installation: Uuid::new_v4().into(),
                timeline: Uuid::new_v4().into(),
            },
            id: Uuid::new_v4().into(),
        },
        release: Release {
            product: Product::Workshop,
            build: ReleaseBuild([3; 32]),
        },
    }
}

#[tokio::test]
async fn a_stale_capture_cannot_overwrite_a_committed_release_fence() {
    let db = HostDatabase::start().await;
    let header = header();
    let mut stale = Entry::accept(&db.pool, Record::new(header, &[]))
        .await
        .unwrap();
    let mut release = Entry::load(&db.pool, header.key).await.unwrap().unwrap();
    release.record.phase = Phase::Releasing;
    release.save(&db.pool).await.unwrap();
    stale.record.pin_started = true;
    assert_eq!(stale.save(&db.pool).await, Err(SnapshotError::Uncertain));
    let current = Entry::load(&db.pool, header.key).await.unwrap().unwrap();
    assert!(matches!(current.record.phase, Phase::Releasing));
    assert!(!current.record.pin_started);
}

#[tokio::test]
async fn invalid_or_damaged_records_never_authorize_a_new_request() {
    let db = HostDatabase::start().await;
    let header = header();
    Entry::accept(&db.pool, Record::new(header, &[]))
        .await
        .unwrap();
    let malformed = "{}";
    for (digest, expected) in [
        (vec![0; 32], SnapshotError::Unverified),
        (Sha256::digest(malformed).to_vec(), SnapshotError::Uncertain),
    ] {
        let statement = Query::update()
            .table(TABLE)
            .value("record", malformed)
            .value("digest", digest)
            .take();
        query_pool!(&db.pool, statement, query_with, execute).unwrap();
        assert_eq!(
            Entry::load(&db.pool, header.key).await.err(),
            Some(expected)
        );
    }
}

#[tokio::test]
async fn an_offline_journal_is_not_a_missing_key() {
    let db = HostDatabase::start().await;
    match &db.pool {
        Pool::Sqlite(pool) => pool.close().await,
        Pool::Postgres(pool) => pool.close().await,
    }
    assert_eq!(
        Entry::load(&db.pool, header().key).await.err(),
        Some(SnapshotError::Uncertain)
    );
}
