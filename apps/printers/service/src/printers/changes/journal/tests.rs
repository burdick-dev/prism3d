use std::{sync::Arc, time::Duration};

use sea_query::{Expr, Func, Query};
use serde_json::Value;
use tokio::sync::broadcast;
use tokio::time::timeout;
use uuid::Uuid;

use super::{Changes, Heap, Message, RETRY, gather, last_position, recover};
use crate::{
    Sessions,
    database::{Engine, Pool, query_pool},
    printers::pictures::Image,
    test_database::Database,
};

const WAIT: Duration = Duration::from_secs(5);

async fn start(pool: &Pool, sessions: Sessions) -> Changes {
    Changes::start(pool.clone(), Arc::default(), sessions)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_missing_journal_refuses_startup_and_recovery_retries_until_it_can_read() {
    let db = Database::start(Engine::Sqlite).await;
    insert_printer(&db.pool, Uuid::new_v4()).await;
    let sqlite = db.pool.sqlite().unwrap();
    sqlx::query("alter table printer_change_outbox rename to unavailable")
        .execute(sqlite)
        .await
        .unwrap();
    let failed = Changes::start(db.pool.clone(), Arc::default(), Sessions::default()).await;
    assert!(matches!(failed, Err(sqlx::Error::Database(_))));

    // Restore only after the recovery reader has returned its first failed
    // connection. Guessing when a retry ran would race the database.
    let read = Arc::new(tokio::sync::Notify::new());
    let signal = read.clone();
    let reader = sqlx::sqlite::SqlitePoolOptions::new()
        .after_release(move |_, _| {
            signal.notify_one();
            Box::pin(async { Ok(true) })
        })
        .connect_lazy_with((*sqlite.connect_options()).clone());
    let reader = Pool::Sqlite(reader);
    let restore = async {
        read.notified().await;
        sqlx::query("alter table unavailable rename to printer_change_outbox")
            .execute(sqlite)
            .await
            .unwrap();
    };
    let (cursor, ()) = timeout(RETRY * 2 + WAIT, async {
        tokio::join!(recover(&reader), restore)
    })
    .await
    .expect("retry after the first failed read");
    assert_eq!(cursor, 1);
}

#[tokio::test]
async fn a_stalled_reader_resets_on_overrun_then_follows_fresh_commits() {
    let db = Database::new().await;
    let changes = start(&db.pool, Sessions::default()).await;
    let mut events = changes.sender.subscribe();
    // One commit overtakes the reader; no reader can see an intermediate batch.
    match &db.pool {
        Pool::Sqlite(pool) => {
            sqlx::query(
                "with recursive notices(n) as (
                    select 1 union all select n + 1 from notices where n < 1025
                 ) insert into printers (id, name)
                   select randomblob(16), 'Fixture' from notices",
            )
            .execute(pool)
            .await
            .unwrap();
        }
        Pool::Postgres(pool) => {
            sqlx::query(
                "insert into printers (id, name)
                 select gen_random_uuid(), 'Fixture' from generate_series(1, 1025)",
            )
            .execute(pool)
            .await
            .unwrap();
        }
    }
    let retained: i64 = query_pool!(
        &db.pool,
        Query::select()
            .expr(Func::count(Expr::col("position")))
            .from("printer_change_outbox"),
        query_scalar_with,
        fetch_one
    )
    .unwrap();
    assert_eq!(retained, 1024);
    let message = timeout(WAIT, events.recv()).await.unwrap().unwrap();
    assert!(matches!(message, Message::Reset));

    let id = Uuid::new_v4();
    insert_printer(&db.pool, id).await;
    let message = timeout(WAIT, events.recv()).await.unwrap().unwrap();
    let Message::Changed { printers, sampled } = message else {
        panic!("expected a fresh printer after the reset");
    };
    assert!(matches!(&printers[..], [(printer, Some(_))] if *printer == id));
    assert!(sampled.is_empty());
}

async fn insert_printer(pool: &Pool, id: Uuid) {
    query_pool!(
        pool,
        Query::insert()
            .into_table("printers")
            .columns(["id", "name", "address", "job_name"])
            .values_panic([
                id.into(),
                "Fixture".into(),
                "http://127.0.0.1:9".into(),
                "Bracket".into()
            ]),
        query_with,
        execute
    )
    .unwrap();
}

#[tokio::test]
async fn postgres_readers_follow_commit_order_even_when_the_first_writer_finishes_last() {
    let db = Database::start(Engine::Postgres).await;
    let pg = db.pool.postgres().unwrap();
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    let mut early = pg.begin().await.unwrap();
    sqlx::query("insert into printers (id, name) values ($1, 'Early')")
        .bind(first)
        .execute(&mut *early)
        .await
        .unwrap();
    let mut cursor = last_position(&db.pool).await.unwrap();
    let mut slower = cursor;
    timeout(WAIT, insert_printer(&db.pool, second))
        .await
        .expect("a writer does not reserve the journal tail while editing a printer");
    let mut batch = Heap::default();
    gather(&db.pool, &mut cursor, &mut batch).await.unwrap();
    assert_eq!(batch.printers, [second].into());
    assert!(!batch.missed);
    early.commit().await.unwrap();

    let mut next = Heap::default();
    gather(&db.pool, &mut cursor, &mut next).await.unwrap();
    assert_eq!(next.printers, [first].into());
    assert!(!next.missed);
    let mut both = Heap::default();
    gather(&db.pool, &mut slower, &mut both).await.unwrap();
    assert_eq!(both.printers, [first, second].into());
    assert!(!both.missed);
    assert_eq!(cursor, slower);
}

#[tokio::test]
async fn postgres_rollback_releases_even_an_assigned_position_without_a_gap() {
    let db = Database::start(Engine::Postgres).await;
    let pg = db.pool.postgres().unwrap();
    let mut tx = pg.begin().await.unwrap();
    sqlx::query("insert into printers (id, name) values (gen_random_uuid(), 'Rejected')")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("set constraints all immediate")
        .execute(&mut *tx)
        .await
        .unwrap();
    let assigned: i64 = sqlx::query_scalar("select position from printer_change_outbox")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    // A job retained without a machine cannot invalidate a fleet card.
    sqlx::query("insert into jobs (id) values (gen_random_uuid())")
        .execute(pg)
        .await
        .unwrap();
    assert_eq!(last_position(&db.pool).await.unwrap(), 0);
    insert_printer(&db.pool, Uuid::new_v4()).await;
    assert_eq!(last_position(&db.pool).await.unwrap(), assigned);
}

async fn next_card(events: &mut broadcast::Receiver<Message>, id: Uuid) -> Value {
    let message = timeout(WAIT, events.recv()).await.unwrap().unwrap();
    let Message::Changed { printers, sampled } = message else {
        panic!("expected a card update");
    };
    assert!(sampled.is_empty());
    let [(printer, Some(views))] = &printers[..] else {
        panic!("expected one printer");
    };
    assert_eq!(*printer, id);
    serde_json::from_str(&views.admin).unwrap()
}

#[tokio::test]
async fn keeping_and_forgetting_pictures_refreshes_the_card_without_another_write() {
    let db = Database::new().await;
    let id = Uuid::new_v4();
    insert_printer(&db.pool, id).await;
    let before = last_position(&db.pool).await.unwrap();
    let sessions = Sessions::default();
    let changes = start(&db.pool, sessions.clone()).await;
    let mut events = changes.sender.subscribe();
    for (pictures, field) in [
        (sessions.plate_images(), "plate_image"),
        (sessions.finish_photos(), "finish_photo"),
    ] {
        let image = Image::new(bytes::Bytes::from_static(b"\xff\xd8\xff fixture")).unwrap();
        pictures.keep(id, "Bracket".into(), image);
        let key = pictures.shown(id, Some("Bracket")).unwrap();
        assert_eq!(next_card(&mut events, id).await[field], key);

        pictures.forget(id);
        assert_eq!(
            next_card(&mut events, id).await.get(field),
            Some(&Value::Null)
        );
    }
    assert_eq!(last_position(&db.pool).await.unwrap(), before);
}
