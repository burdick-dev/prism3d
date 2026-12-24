//! What the workshop's open pages hear of printers (ADR 0020): each printer as it now is, when it
//! changes, and the printers whose graphs have a new sample.
//!
//! PostgreSQL announces committed changes on `printer_changes`; SQLite
//! readers follow a bounded journal written by equivalent owner triggers.
//! A session announces new in-memory pictures directly. Both paths gather
//! IDs, read each changed printer once, and broadcast to open streams.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use crate::{Catalog, database::Pool};
use sqlx::PgPool;
use sqlx::postgres::PgListener;
use sqlx::postgres::PgPoolOptions;
use tokio::sync::broadcast;
use tokio::time::Instant;
use uuid::Uuid;

use super::Sessions;
use super::store;
use super::view::PrinterView;

mod local;

const CHANNEL: &str = "printer_changes";
/// How long notices are gathered before they are sent: a poll can write a printer and its job.
const GATHER: Duration = Duration::from_millis(100);
/// How long to wait before listening again after it failed.
const RETRY: Duration = Duration::from_secs(5);

/// What one stream is sent.
#[derive(Clone, Debug)]
pub(super) enum Message {
    /// Each changed printer's view as JSON, or `None` for a printer no longer saved; then the
    /// printers with a new sample.
    Changed {
        printers: Vec<(Uuid, Option<Arc<Views>>)>,
        sampled: Vec<Uuid>,
    },
    /// The installed inventory owner's facts changed, not the printer list.
    Filament,
    /// Something may have been missed: read everything again.
    Reset,
}

#[derive(Debug)]
pub(super) struct Views {
    pub admin: String,
    pub has_advisory: bool,
    pub linked: Option<String>,
    pub monitoring: String,
}

/// The streams open on this process, and what feeds them.
#[derive(Clone)]
pub struct Changes {
    pub(super) sender: broadcast::Sender<Message>,
    task: Option<Arc<RelayTask>>,
}

struct RelayTask(tokio::task::JoinHandle<()>);

impl Drop for RelayTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Default for Changes {
    /// Streams that nothing feeds, for a test of the routes alone.
    fn default() -> Self {
        Self {
            sender: broadcast::channel(64).0,
            task: None,
        }
    }
}

/// What the watcher reads a changed printer from, and listens on.
struct Source {
    pool: Pool,
    filaments: Arc<Catalog>,
    sessions: Sessions,
}

impl Changes {
    /// Subscribe before accepting streams so startup cannot miss a change.
    pub async fn start(
        pool: Pool,
        filaments: Arc<Catalog>,
        sessions: Sessions,
    ) -> Result<Self, sqlx::Error> {
        let nudges = sessions.nudges();
        let mut changes = Self::default();
        let source = Source {
            pool,
            filaments,
            sessions,
        };
        let watch = match &source.pool {
            Pool::Postgres(pool) => {
                // Don't hold one of the app pool's connections for LISTEN.
                let listening = PgPoolOptions::new()
                    .max_connections(1)
                    .connect_lazy_with((*pool.connect_options()).clone());
                let listener = listen(&listening).await?;
                tokio::spawn(watch_postgres(
                    source,
                    changes.clone(),
                    listening,
                    listener,
                    nudges,
                ))
            }
            Pool::Sqlite(_) => {
                let cursor = local::last_position(&source.pool).await?;
                tokio::spawn(local::watch(source, changes.clone(), cursor, nudges))
            }
        };
        changes.task = Some(Arc::new(RelayTask(watch)));
        Ok(changes)
    }

    fn send(&self, message: Message) {
        // No stream open is not a failure.
        let _ = self.sender.send(message);
    }

    pub(crate) fn invalidate_filament_view(&self) {
        self.send(Message::Filament);
    }
}

/// A connection listening on `printer_changes`. It does not reconnect by itself, so a lost
/// connection is always seen, and followed by `reset`.
async fn listen(pool: &PgPool) -> Result<PgListener, sqlx::Error> {
    let mut listener = PgListener::connect_with(pool).await?;
    listener.eager_reconnect(false);
    listener.listen(CHANNEL).await?;
    Ok(listener)
}

async fn listen_again(pool: &PgPool) -> PgListener {
    loop {
        match listen(pool).await {
            Ok(listener) => return listener,
            Err(error) => {
                tracing::warn!(%error, "the printer stream could not listen; trying again");
                tokio::time::sleep(RETRY).await;
            }
        }
    }
}

async fn watch_postgres(
    source: Source,
    changes: Changes,
    listening: PgPool,
    mut listener: PgListener,
    mut nudges: broadcast::Receiver<Uuid>,
) {
    loop {
        tokio::select! {
            () = source.pool.close_event() => return,
            () = relay(&source, &changes, &mut listener, &mut nudges) => {}
        }
        tracing::warn!("the printer stream's listener lost its connection; listening again");
        listener = tokio::select! {
            () = source.pool.close_event() => return,
            listener = listen_again(&listening) => listener,
        };
        changes.send(Message::Reset);
    }
}

/// One thing heard.
#[derive(Debug, PartialEq, Eq)]
enum Heard {
    Printer(Uuid),
    Sampled(Uuid),
    /// Something was missed: more nudges came than were kept.
    Missed,
    /// A notice this version does not know.
    Other,
    /// The connection was lost.
    Lost,
}

impl Heard {
    fn from_notice(payload: &str) -> Self {
        let Some((kind, id)) = payload.split_once(':') else {
            return Self::Other;
        };
        match (kind, Uuid::parse_str(id)) {
            ("printer", Ok(id)) => Self::Printer(id),
            ("sampled", Ok(id)) => Self::Sampled(id),
            _ => Self::Other,
        }
    }
}

/// What was heard in one gathering.
#[derive(Default, Debug, PartialEq, Eq)]
struct Heap {
    printers: BTreeSet<Uuid>,
    sampled: BTreeSet<Uuid>,
    missed: bool,
}

impl Heap {
    fn add(&mut self, heard: Heard) {
        match heard {
            Heard::Printer(id) => {
                self.printers.insert(id);
            }
            Heard::Sampled(id) => {
                self.sampled.insert(id);
            }
            Heard::Missed => self.missed = true,
            Heard::Other | Heard::Lost => {}
        }
    }
}

/// The next thing heard from Postgres or from a session.
async fn hear(listener: &mut PgListener, nudges: &mut broadcast::Receiver<Uuid>) -> Heard {
    tokio::select! {
        notice = listener.try_recv() => match notice {
            Ok(Some(notice)) => Heard::from_notice(notice.payload()),
            _ => Heard::Lost,
        },
        nudge = nudges.recv() => match nudge {
            Ok(id) => Heard::Printer(id),
            Err(_) => Heard::Missed,
        },
    }
}

/// Sends what is heard on, gathered, until the connection is lost.
async fn relay(
    source: &Source,
    changes: &Changes,
    listener: &mut PgListener,
    nudges: &mut broadcast::Receiver<Uuid>,
) {
    loop {
        let first = hear(listener, nudges).await;
        if first == Heard::Lost {
            return;
        }
        let mut heap = Heap::default();
        heap.add(first);
        let until = Instant::now() + GATHER;
        let mut lost = false;
        while let Ok(heard) = tokio::time::timeout_at(until, hear(listener, nudges)).await {
            if heard == Heard::Lost {
                lost = true;
                break;
            }
            heap.add(heard);
        }
        changes.send(source.message(heap).await);
        if lost {
            return;
        }
    }
}

impl Source {
    /// The message for what was heard: each changed printer as it now is. A printer that cannot
    /// be read makes it a `reset`, so every page reads everything again.
    async fn message(&self, heap: Heap) -> Message {
        if heap.missed {
            return Message::Reset;
        }
        let mut printers = Vec::with_capacity(heap.printers.len());
        for id in heap.printers {
            match self.view(id).await {
                Ok(view) => printers.push((id, view)),
                Err(error) => {
                    tracing::warn!(printer = %id, %error, "a changed printer could not be read");
                    return Message::Reset;
                }
            }
        }
        Message::Changed {
            printers,
            sampled: heap.sampled.into_iter().collect(),
        }
    }

    async fn view(&self, id: Uuid) -> Result<Option<Arc<Views>>, sqlx::Error> {
        let Some(printer) = store::printer(&self.pool, id).await? else {
            return Ok(None);
        };
        let has_advisory = printer.preparation_result.is_some();
        let view = PrinterView::shown(printer, &self.filaments, &self.sessions);
        let admin = serde_json::to_string(&view).expect("a printer view serializes");
        let view = view.monitoring(true);
        let linked = view
            .has_link_revision()
            .then(|| serde_json::to_string(&view).expect("a printer view serializes"));
        let monitoring =
            serde_json::to_string(&view.monitoring(false)).expect("a printer view serializes");
        Ok(Some(Arc::new(Views {
            admin,
            has_advisory,
            linked,
            monitoring,
        })))
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::Heap;
    use super::Heard;

    #[test]
    fn a_filament_revision_invalidates_the_workshop_view() {
        let changes = super::Changes::default();
        let mut browser = changes.sender.subscribe();
        changes.invalidate_filament_view();
        assert!(matches!(browser.try_recv(), Ok(super::Message::Filament)));
    }

    #[tokio::test]
    async fn an_unreadable_or_missed_printer_update_requests_a_fresh_list() {
        use super::{Catalog, Message, Sessions, Source};
        use std::sync::Arc;

        let db = crate::test_database::Database::new().await;
        let source = Source {
            pool: db.pool.clone(),
            filaments: Arc::new(Catalog::default()),
            sessions: Sessions::default(),
        };
        let mut missed = Heap::default();
        missed.add(Heard::Missed);
        assert!(matches!(source.message(missed).await, Message::Reset));

        let mut changed = Heap::default();
        changed.add(Heard::Printer(Uuid::new_v4()));
        db.pool.close().await;
        assert!(matches!(source.message(changed).await, Message::Reset));
    }

    #[test]
    fn a_notice_names_a_printer_or_its_new_sample() {
        let id = Uuid::from_u128(7);
        assert_eq!(
            Heard::from_notice(&format!("printer:{id}")),
            Heard::Printer(id)
        );
        assert_eq!(
            Heard::from_notice(&format!("sampled:{id}")),
            Heard::Sampled(id)
        );
        assert_eq!(Heard::from_notice("printer:not-an-id"), Heard::Other);
        assert_eq!(Heard::from_notice("spools:K7Q2M"), Heard::Other);
        assert_eq!(Heard::from_notice("nonsense"), Heard::Other);
    }

    #[test]
    fn a_printer_heard_twice_is_read_once() {
        let id = Uuid::from_u128(7);
        let mut heap = Heap::default();
        heap.add(Heard::Printer(id));
        heap.add(Heard::Sampled(id));
        heap.add(Heard::Printer(id));
        heap.add(Heard::Other);
        assert_eq!(heap.printers.len(), 1);
        assert_eq!(heap.sampled.len(), 1);
        assert!(!heap.missed);
        heap.add(Heard::Missed);
        assert!(heap.missed);
    }

    #[tokio::test]
    async fn a_stalled_sqlite_reader_resets_when_the_retained_notices_overrun_its_cursor() {
        use super::{Changes, Message, Sessions};
        use crate::{database::Engine, test_database::Database};
        use std::{sync::Arc, time::Duration};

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
