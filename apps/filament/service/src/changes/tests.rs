use std::{collections::BTreeSet, time::Duration};

use futures_util::StreamExt;
use sqlx::{Executor, Sqlite, SqlitePool, sqlite::SqlitePoolOptions};
use tokio::sync::broadcast;
use tokio::time::{Instant, timeout};
use uuid::Uuid;

use super::{Changed, Changes, MOST_IDS, Message, drain_notices, messages, start, watch_sqlite};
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
    let pool = sqlite_pool().await;
    insert_backlog(&pool, 1024).await;
    let full = drain_notices(&pool).await.expect("drain full batch");
    let Some(Message::Changed(full)) = full else {
        panic!("a full batch should still announce the affected kind, got {full:?}");
    };
    assert_eq!(full.of("spools"), Some(None));

    // One over triggers a reset; two over also leaves a tail the relay must discard unread.
    for size in [1025, 1026] {
        insert_backlog(&pool, size).await;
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
    let notice = drain_notices(&pool).await.expect("drain committed notices");
    assert_shelf_notice(notice, "AAB");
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
        () = watch_sqlite(pool.clone(), changes) => panic!("SQLite relay stopped"),
        () = async {
            let first = timeout(WAIT_FOR_NOTICE, notices.recv()).await
                .expect("notice after recovery").expect("relay still open");
            assert!(matches!(first, Message::Reset), "{first:?}");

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
