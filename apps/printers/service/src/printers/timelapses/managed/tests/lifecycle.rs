use prism3d_contracts::storage::objects_v1::ReleaseRequest;

use super::*;
use crate::database::query_tx;

const RANGE: ByteRange = ByteRange {
    offset: 0,
    length: 1,
};

async fn editing(pool: &Pool) -> Selection {
    let (clip, revision) = fixtures::clip(pool, b"retained").await;
    let id = fixtures::render(pool, clip, "running", 50, None).await;
    Selection {
        clip,
        revision,
        purpose: Purpose::Replace(id),
    }
}

async fn cancel(pool: &Pool, selection: Selection) {
    let delete = Query::delete()
        .from_table("timelapse_renders")
        .and_where(Expr::col("id").eq(selection.operation().1))
        .take();
    assert_eq!(
        query_pool!(pool, delete, query_with, execute)
            .unwrap()
            .rows_affected(),
        1
    );
}

async fn decision(pool: &Pool, request: WriteRequest) -> i16 {
    let query = Query::select()
        .column("retirement")
        .from("timelapse_media")
        .and_where(Expr::col("write_id").eq(Uuid::from(request.id)))
        .take();
    query_pool!(pool, query, query_scalar_with, fetch_one).unwrap()
}

#[tokio::test]
async fn cancellation_after_publication_fences_link_and_replays_the_release_after_restart() {
    let db = Database::new().await;
    let pool = &db.pool;
    let disk = Registry::new();
    let storage = disk.bind(pool, 4096).await;
    let selection = editing(pool).await;
    let (publication, _) = storage
        .put(pool, selection, b"edit".to_vec())
        .await
        .unwrap();
    let request = publication.request;
    let reference = publication.reference;
    assert_eq!(storage.replay(pool, None).await.unwrap(), None);
    cancel(pool, selection).await;
    assert_eq!(decision(pool, request).await, 1);
    let mut tx = pool.begin().await.unwrap();
    assert!(matches!(
        publication.link(&mut tx).await,
        Err(sqlx::Error::RowNotFound)
    ));
    tx.rollback().await.unwrap();
    drop(storage);

    let storage = disk.bind(pool, 4096).await;
    assert_eq!(
        storage.replay(pool, None).await.unwrap(),
        Some(request.id.into())
    );
    assert_eq!(decision(pool, request).await, 2);
    assert!(matches!(
        storage.open(reference, RANGE).await,
        Err(StorageError::Missing)
    ));
    assert_eq!(read(pool, &storage, selection.clip).await, b"retained");
    assert_eq!(storage.replay(pool, None).await.unwrap(), None);
}

#[tokio::test]
async fn only_a_committed_job_cascade_can_release_and_a_lost_ack_replays_the_exact_request() {
    let db = Database::new().await;
    let pool = &db.pool;
    let disk = Registry::new();
    let storage = disk.bind(pool, 4096).await;
    let (clip, revision) = fixtures::clip(pool, b"movie").await;
    let selection = Selection {
        clip,
        revision,
        purpose: Purpose::Migrate,
    };
    let (publication, bytes) = storage
        .put(pool, selection, b"movie".to_vec())
        .await
        .unwrap();
    let request = publication.request;
    let reference = publication.reference;
    store::switch_inline(pool, publication, bytes)
        .await
        .unwrap();
    let delete = Query::delete().from_table("jobs").take();
    let mut tx = pool.begin().await.unwrap();
    query_tx!(&mut tx, delete, query_with, execute).unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(decision(pool, request).await, 0);
    assert_eq!(read(pool, &storage, clip).await, b"movie");
    let mut reader = storage.open(reference, RANGE).await.unwrap();
    query_pool!(pool, delete, query_with, execute).unwrap();
    assert_eq!(decision(pool, request).await, 1);
    let release = ReleaseRequest {
        id: Uuid::from(request.id).into(),
        reference,
    };
    storage.port.release(&storage.grant, release).await.unwrap();
    let mut byte = [0];
    assert_eq!(reader.read(&mut byte).await.unwrap(), 1);
    assert_eq!(&byte, b"m");
    drop(reader);
    drop(storage);
    let storage = disk.bind(pool, 4096).await;
    let worker = storage.retirements(pool);
    let check = async {
        while decision(pool, request).await != 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(matches!(
            storage.open(reference, RANGE).await,
            Err(StorageError::Missing)
        ));
        pool.close().await;
    };
    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(worker, check)
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn an_unavailable_journal_delays_release_until_the_worker_can_verify_the_decision() {
    let db = Database::start(crate::database::Engine::Sqlite).await;
    let pool = &db.pool;
    let disk = Registry::new();
    let storage = disk.bind(pool, 4096).await;
    let selection = editing(pool).await;
    let (publication, _) = storage
        .put(pool, selection, b"output".to_vec())
        .await
        .unwrap();
    cancel(pool, selection).await;
    let sqlite = pool.sqlite().unwrap();
    sqlx::query("alter table timelapse_media rename to unavailable")
        .execute(sqlite)
        .await
        .unwrap();

    // Wait for the failed read to return its connection before restoring
    // the journal, rather than guessing when the worker started.
    let read = Arc::new(tokio::sync::Notify::new());
    let signal = read.clone();
    let reader = SqlitePoolOptions::new()
        .after_release(move |_, _| {
            signal.notify_one();
            Box::pin(async { Ok(true) })
        })
        .connect_lazy_with((*sqlite.connect_options()).clone());
    let reader = Pool::Sqlite(reader);
    let restore = async {
        read.notified().await;
        assert!(storage.open(publication.reference, RANGE).await.is_ok());
        sqlx::query("alter table unavailable rename to timelapse_media")
            .execute(sqlite)
            .await
            .unwrap();
        while decision(pool, publication.request).await != 2 {
            read.notified().await;
        }
        assert!(matches!(
            storage.open(publication.reference, RANGE).await,
            Err(StorageError::Missing)
        ));
        reader.close().await;
    };
    tokio::time::timeout(Duration::from_secs(25), async {
        tokio::join!(storage.retirements(&reader), restore)
    })
    .await
    .expect("the same worker retries after journal recovery");
}

#[tokio::test]
async fn contradictory_receipts_never_abandon_or_release_a_different_target() {
    let db = Database::new().await;
    let pool = &db.pool;
    let disk = Registry::new();
    let storage = disk.bind(pool, 8192).await;
    let selection = editing(pool).await;
    let (published, _) = storage
        .put(pool, selection, b"edit".to_vec())
        .await
        .unwrap();
    let other = editing(pool).await;
    let reserved = store::claim(pool, other, storage.location, published.request.content)
        .await
        .unwrap();
    storage
        .port
        .reserve(&storage.grant, reserved)
        .await
        .unwrap();
    cancel(pool, selection).await;
    cancel(pool, other).await;
    // Simulate a mismatched Machines restore: the journal claims different
    // publications, including one for a write still reserved in Storage.
    for request in [published.request, reserved] {
        let update = Query::update()
            .table("timelapse_media")
            .value("object_id", Uuid::new_v4())
            .and_where(Expr::col("write_id").eq(Uuid::from(request.id)))
            .take();
        query_pool!(pool, update, query_with, execute).unwrap();
    }
    storage.replay(pool, None).await.unwrap();
    assert_eq!(decision(pool, published.request).await, 1);
    assert_eq!(decision(pool, reserved).await, 1);
    assert_eq!(
        storage.port.write_status(&storage.grant, reserved.id).await,
        Ok(WriteStatus::Reserved)
    );
    assert!(storage.open(published.reference, RANGE).await.is_ok());
}

#[tokio::test]
async fn failed_render_abandons_staging_but_unknown_intents_are_not_allocated_or_forgotten() {
    let db = Database::new().await;
    let pool = &db.pool;
    let disk = Registry::new();
    let storage = disk.bind(pool, 4096).await;
    let content = Content {
        bytes: 3,
        sha256: Sha256::digest(b"abc").into(),
    };
    let missing = editing(pool).await;
    let unknown = store::claim(pool, missing, storage.location, content)
        .await
        .unwrap();
    cancel(pool, missing).await;
    let render = editing(pool).await;
    let request = store::claim(pool, render, storage.location, content)
        .await
        .unwrap();
    let grant = &storage.grant;
    storage.port.reserve(grant, request).await.unwrap();
    storage
        .port
        .stage(grant, request.id, &mut Bytes(b"abc"))
        .await
        .unwrap();
    let fail = Query::update()
        .table("timelapse_renders")
        .value("state", "failed")
        .take();
    query_pool!(pool, fail, query_with, execute).unwrap();
    let cursor = storage.replay(pool, None).await.unwrap();
    assert_eq!(storage.replay(pool, cursor).await.unwrap(), None);
    assert_eq!(decision(pool, request).await, 2);
    assert_eq!(
        storage.port.write_status(grant, request.id).await,
        Ok(WriteStatus::Abandoned)
    );
    assert_eq!(decision(pool, unknown).await, 1);
    assert_eq!(
        storage.port.write_status(grant, unknown.id).await,
        Err(StorageError::Missing)
    );
    assert_eq!(read(pool, &storage, render.clip).await, b"retained");
}
