use std::{collections::BTreeSet, time::Duration};

use futures_util::StreamExt;
use sqlx::{Executor, Sqlite, SqlitePool, sqlite::SqlitePoolOptions};
use tokio::sync::broadcast;
use tokio::time::{Instant, timeout};
use uuid::Uuid;

use super::{
    Changed, Changes, MOST_IDS, Message, drain_notices, messages, queue_places, start, watch,
};
use crate::database::Pool;

#[tokio::test]
async fn a_stream_past_its_end_sends_nothing_more_though_messages_wait() {
    let (sender, receiver) = broadcast::channel(4);
    sender.send(Message::Reset).expect("send");
    let sent: Vec<Message> = messages(receiver, Instant::now()).collect().await;
    assert_eq!(sent.len(), 0);
}

fn changed(notices: &[&str]) -> Changed {
    let mut changed = Changed::default();
    for notice in notices {
        changed.add(notice);
    }
    changed
}

#[test]
fn notices_of_a_kind_are_gathered_into_one_list_of_ids() {
    let gathered = changed(&["spools:K7Q2M", "places:a", "spools:B3XR9", "spools:K7Q2M"]);
    let spools = gathered.0["spools"].as_ref().expect("ids");
    assert_eq!(spools.iter().collect::<Vec<_>>(), ["B3XR9", "K7Q2M"]);
    assert_eq!(gathered.0.len(), 2);
}

#[test]
fn a_notice_without_an_id_means_any_of_its_kind() {
    let gathered = changed(&["spools:K7Q2M", "spools:", "spools:B3XR9"]);
    assert_eq!(gathered.0["spools"], None);
}

#[test]
fn too_many_ids_name_only_the_kind() {
    let notices: Vec<String> = (0..=MOST_IDS).map(|n| format!("spools:S{n}")).collect();
    let gathered = changed(&notices.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(gathered.0["spools"], None);
}

#[test]
fn a_notice_without_a_kind_is_skipped() {
    assert_eq!(changed(&["nonsense"]), Changed::default());
}

const WAIT_FOR_NOTICE: Duration = Duration::from_secs(10);

async fn sqlite_pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("open in-memory SQLite");
    crate::migrations::migrate_sqlite(&pool)
        .await
        .expect("migrate SQLite");
    pool
}

async fn insert_shelf(db: impl Executor<'_, Database = Sqlite>, id: u128, code: &str) {
    sqlx::query(
        "insert into places (id, code, name, kind, column_count, row_count)
         values (?, ?, 'Fixture shelf', 'shelf', 1, 1)",
    )
    .bind(Uuid::from_u128(id))
    .bind(code)
    .execute(db)
    .await
    .expect("insert shelf");
}

fn assert_shelf_notice(message: Option<Message>, code: &str) {
    let Some(Message::Changed(changed)) = message else {
        panic!("expected a shelf notice for {code}, got {message:?}");
    };
    let expected = BTreeSet::from([code.to_string()]);
    assert_eq!(changed.of("places"), Some(Some(&expected)));
}

async fn insert_backlog(pool: &SqlitePool, amount: i64) {
    sqlx::query(
        "with recursive backlog(n) as (
             values (1) union all select n + 1 from backlog where n < ?
         )
         insert into filament_notices (notice) select 'spools:' || n from backlog",
    )
    .bind(amount)
    .execute(pool)
    .await
    .expect("queue distinct notices");
}

#[tokio::test]
async fn sqlite_accepts_a_full_batch_but_resets_and_discards_an_oversized_backlog() {
    let sqlite = sqlite_pool().await;
    let pool = Pool::Sqlite(sqlite.clone());
    insert_backlog(&sqlite, 1024).await;
    let full = drain_notices(&pool).await.expect("drain full batch");
    let Some(Message::Changed(full)) = full else {
        panic!("a full batch should still announce the affected kind, got {full:?}");
    };
    assert_eq!(full.of("spools"), Some(None));

    // One over triggers a reset; two over also leaves a tail the relay must discard unread.
    for size in [1025, 1026] {
        insert_backlog(&sqlite, size).await;
        let oversized = drain_notices(&pool).await.expect("drain oversized batch");
        assert!(
            matches!(oversized, Some(Message::Reset)),
            "{size} notices: {oversized:?}"
        );
        let next = drain_notices(&pool).await.expect("drain again");
        assert!(next.is_none(), "stale notices followed the reset: {next:?}");
    }
}

#[tokio::test]
async fn sqlite_relays_a_committed_shelf_but_not_a_rolled_back_shelf() {
    let pool = sqlite_pool().await;
    let mut tx = pool.begin().await.expect("begin shelf change");
    insert_shelf(&mut *tx, 1, "AAA").await;
    tx.rollback().await.expect("roll back shelf change");

    insert_shelf(&pool, 2, "AAB").await;
    let notice = drain_notices(&Pool::Sqlite(pool))
        .await
        .expect("drain committed notices");
    assert_shelf_notice(notice, "AAB");
}

#[tokio::test]
async fn the_relay_starts_at_current_state_and_stops_when_its_owner_closes() {
    let db = test_support::postgres().await;
    let pg = Pool::Postgres(db.pool.clone());
    pg.migrate().await.unwrap();
    for pool in [pg, Pool::Sqlite(sqlite_pool().await)] {
        let mut before = pool.begin().await.unwrap();
        queue_places(&mut before, Some("AAA")).await.unwrap();
        before.commit().await.unwrap();
        let changes = Changes::default();
        let mut notices = changes.subscribe();
        let relay = start(&pool, changes).await.unwrap();
        let mut after = pool.begin().await.unwrap();
        queue_places(&mut after, Some("AAB")).await.unwrap();
        after.commit().await.unwrap();
        let first = timeout(WAIT_FOR_NOTICE, notices.recv())
            .await
            .unwrap()
            .unwrap();
        assert_shelf_notice(Some(first), "AAB");
        match pool {
            Pool::Postgres(pool) => pool.close().await,
            Pool::Sqlite(pool) => pool.close().await,
        }
        timeout(WAIT_FOR_NOTICE, relay).await.unwrap().unwrap();
        assert!(matches!(
            notices.recv().await,
            Err(broadcast::error::RecvError::Closed)
        ));
    }
}

#[tokio::test]
async fn missing_notice_storage_refuses_startup_and_explicit_place_writes() {
    let db = test_support::postgres().await;
    let pool = Pool::Postgres(db.pool.clone());
    pool.migrate().await.unwrap();
    sqlx::query("drop table filament_notices")
        .execute(&db.pool)
        .await
        .unwrap();

    let missing_table = |error: sqlx::Error| {
        let sqlx::Error::Database(db) = error else {
            panic!("expected a database error, got {error:?}");
        };
        assert_eq!(db.code().as_deref(), Some("42P01"));
    };
    missing_table(start(&pool, Changes::default()).await.unwrap_err());
    let mut tx = pool.begin().await.unwrap();
    missing_table(queue_places(&mut tx, None).await.unwrap_err());
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn a_refused_sqlite_delete_leaves_the_committed_notice_for_the_next_drain() {
    let sqlite = sqlite_pool().await;
    let pool = Pool::Sqlite(sqlite.clone());
    insert_shelf(&sqlite, 1, "AAA").await;
    sqlx::query(
        "create trigger refuse_drain before delete on filament_notices
         begin select raise(abort, 'drain refused'); end",
    )
    .execute(&sqlite)
    .await
    .unwrap();
    assert!(matches!(
        drain_notices(&pool).await,
        Err(sqlx::Error::Database(_))
    ));
    sqlx::query("drop trigger refuse_drain")
        .execute(&sqlite)
        .await
        .unwrap();
    assert_shelf_notice(drain_notices(&pool).await.unwrap(), "AAA");
    assert!(drain_notices(&pool).await.unwrap().is_none());
}

#[tokio::test]
async fn a_postgres_writer_committing_after_the_drain_still_announces_the_same_place() {
    let db = test_support::postgres().await;
    let pool = Pool::Postgres(db.pool.clone());
    pool.migrate().await.unwrap();
    let mut earlier = pool.begin().await.unwrap();
    queue_places(&mut earlier, Some("AAA")).await.unwrap();
    queue_places(&mut earlier, Some("AAB")).await.unwrap();
    // The second writer must not wait for the first or steal its pending changes.
    timeout(WAIT_FOR_NOTICE, async {
        let mut later = pool.begin().await.unwrap();
        queue_places(&mut later, Some("AAA")).await.unwrap();
        later.commit().await.unwrap();
        assert_shelf_notice(drain_notices(&pool).await.unwrap(), "AAA");
    })
    .await
    .expect("independent writer and drain");
    earlier.commit().await.unwrap();
    let Some(Message::Changed(batch)) = drain_notices(&pool).await.unwrap() else {
        panic!("missing late commit");
    };
    assert_eq!(batch, changed(&["places:AAA", "places:AAB"]));
    assert!(drain_notices(&pool).await.unwrap().is_none());
}

#[tokio::test]
async fn postgres_counts_distinct_notices_and_discards_the_entire_oversized_batch() {
    let db = test_support::postgres().await;
    let pool = Pool::Postgres(db.pool.clone());
    pool.migrate().await.unwrap();
    for size in [1024, 1026] {
        sqlx::query(
            "select notify_filament_change('spools', n::text)
             from generate_series(1, $1::integer) n cross join generate_series(1, 2)",
        )
        .bind(size)
        .execute(&db.pool)
        .await
        .unwrap();
        let message = drain_notices(&pool).await.unwrap();
        match message {
            Some(Message::Changed(batch)) if size == 1024 => {
                assert_eq!(batch.of("spools"), Some(None))
            }
            Some(Message::Reset) if size == 1026 => {}
            other => panic!("unexpected batch for {size} distinct notices: {other:?}"),
        }
        assert!(drain_notices(&pool).await.unwrap().is_none());
    }
}

async fn reject_next_commit(pool: &SqlitePool) {
    let mut connection = pool.acquire().await.expect("acquire SQLite connection");
    let mut handle = connection.lock_handle().await.expect("lock SQLite handle");
    let mut reject_once = true;
    handle.set_commit_hook(move || !std::mem::take(&mut reject_once));
}

#[tokio::test]
async fn sqlite_relay_resets_after_a_failed_drain_and_then_delivers_new_changes() {
    let pool = sqlite_pool().await;
    insert_shelf(&pool, 1, "AAA").await;
    // SQLite rolls back the relay's DELETE on the first COMMIT; the retry can drain it.
    reject_next_commit(&pool).await;
    let changes = Changes::default();
    let mut notices = changes.subscribe();

    tokio::select! {
        () = watch(Pool::Sqlite(pool.clone()), changes) => panic!("SQLite relay stopped"),
        () = async {
            for phase in ["failed commit", "recovery"] {
                let notice = timeout(WAIT_FOR_NOTICE, notices.recv()).await
                    .expect("reset in time").expect("relay still open");
                assert!(matches!(notice, Message::Reset), "{phase}: {notice:?}");
            }

            insert_shelf(&pool, 2, "AAB").await;
            let next = timeout(WAIT_FOR_NOTICE, notices.recv()).await
                .expect("new shelf notice").expect("relay still open");
            assert_shelf_notice(Some(next), "AAB");
        } => {}
    }
}

#[tokio::test]
async fn a_lagged_sqlite_stream_resets_then_reads_the_latest_notice_until_the_relay_closes() {
    let pool = sqlite_pool().await;
    let changes = Changes {
        sender: broadcast::channel(1).0,
    };
    let mut current = changes.subscribe();
    let mut lagged = std::pin::pin!(messages(
        changes.subscribe(),
        Instant::now() + WAIT_FOR_NOTICE
    ));
    let relay = start(&Pool::Sqlite(pool.clone()), changes)
        .await
        .expect("start SQLite relay");

    for (id, code) in [(1, "AAA"), (2, "AAB")] {
        insert_shelf(&pool, id, code).await;
        let notice = timeout(WAIT_FOR_NOTICE, current.recv())
            .await
            .expect("current subscriber's notice")
            .expect("relay still open");
        assert_shelf_notice(Some(notice), code);
    }

    let first = lagged.next().await;
    assert!(matches!(first, Some(Message::Reset)), "{first:?}");
    assert_shelf_notice(lagged.next().await, "AAB");
    relay.abort();
    assert!(relay.await.expect_err("relay cancelled").is_cancelled());
    assert!(matches!(
        futures_util::poll!(lagged.next()),
        std::task::Poll::Ready(None)
    ));
}
