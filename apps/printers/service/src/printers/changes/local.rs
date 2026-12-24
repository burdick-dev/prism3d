use sea_query::{Expr, ExprTrait, Func, Order, Query};
use tokio::{sync::broadcast, time::MissedTickBehavior};
use uuid::Uuid;

use crate::database::{Pool, query_pool};

use super::{Changes, GATHER, Heap, Heard, Message, RETRY, Source};

const JOURNAL: &str = "printer_change_outbox";

pub(super) async fn last_position(pool: &Pool) -> sqlx::Result<i64> {
    let statement = Query::select()
        .expr(Func::max(Expr::col("position")))
        .from(JOURNAL)
        .take();
    let last: Option<i64> = query_pool!(pool, statement, query_scalar_with, fetch_one)?;
    Ok(last.unwrap_or_default())
}

pub(super) async fn watch(
    source: Source,
    changes: Changes,
    mut cursor: i64,
    mut nudges: broadcast::Receiver<Uuid>,
) {
    let mut ticks = tokio::time::interval(GATHER);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut heap = Heap::default();
    loop {
        tokio::select! {
            () = source.pool.close_event() => return,
            nudge = nudges.recv() => heap.add(nudge.map_or(Heard::Missed, Heard::Printer)),
            _ = ticks.tick() => {
                if let Err(error) = gather(&source.pool, &mut cursor, &mut heap).await {
                    tracing::warn!(%error, "the local printer change journal could not be read");
                    changes.send(Message::Reset);
                    cursor = tokio::select! {
                        () = source.pool.close_event() => return,
                        cursor = recover(&source.pool) => cursor,
                    };
                    heap.missed = true;
                }
                if heap != Heap::default() {
                    changes.send(source.message(std::mem::take(&mut heap)).await);
                }
            }
        }
    }
}

async fn gather(pool: &Pool, cursor: &mut i64, heap: &mut Heap) -> sqlx::Result<()> {
    let statement = Query::select()
        .columns(["position", "kind", "printer_id"])
        .from(JOURNAL)
        .and_where(Expr::col("position").gt(*cursor))
        .order_by("position", Order::Asc)
        .take();
    let notices: Vec<(i64, String, Uuid)> = query_pool!(pool, statement, query_as_with, fetch_all)?;
    for (position, kind, id) in notices {
        if Some(position) != cursor.checked_add(1) {
            heap.add(Heard::Missed);
        }
        *cursor = position;
        heap.add(match kind.as_str() {
            "printer" => Heard::Printer(id),
            "sampled" => Heard::Sampled(id),
            _ => Heard::Missed,
        });
    }
    Ok(())
}

async fn recover(pool: &Pool) -> i64 {
    loop {
        tokio::time::sleep(RETRY).await;
        match last_position(pool).await {
            Ok(position) => return position,
            Err(error) => tracing::warn!(%error, "retrying the local printer change journal"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Changes, Message};
    use crate::{Sessions, database::Engine, test_database::Database};
    use std::{sync::Arc, time::Duration};

    #[tokio::test]
    async fn a_stalled_sqlite_reader_resets_when_the_retained_notices_overrun_its_cursor() {
        let db = Database::start(Engine::Sqlite).await;
        let changes = Changes::start(db.pool.clone(), Arc::default(), Sessions::default())
            .await
            .unwrap();
        let mut events = changes.sender.subscribe();
        let pool = db.pool.sqlite().unwrap();
        // One commit overtakes the reader; no reader can see an intermediate batch.
        sqlx::query(
            "with recursive notices(n) as (
                select 1 union all select n + 1 from notices where n < 1025
             ) insert into printers (id, name)
               select randomblob(16), 'Fixture' from notices",
        )
        .execute(pool)
        .await
        .unwrap();
        let retained: i64 = sqlx::query_scalar("select count(*) from printer_change_outbox")
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(retained, 1024);
        let message = tokio::time::timeout(Duration::from_secs(5), events.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(message, Message::Reset));
    }
}
