//! What the workshop's open pages hear of printers (ADR 0020): each printer as it now is, when it
//! changes, and the printers whose graphs have a new sample.
//!
//! Both engines keep a bounded journal of committed IDs for the owner process.
//! A session announces new in-memory pictures directly. Both paths gather
//! IDs, read each changed printer once, and broadcast to open streams.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use crate::{Catalog, database::Pool};
use tokio::sync::broadcast;
use uuid::Uuid;

use super::Sessions;
use super::store;
use super::view::PrinterView;

mod journal;

/// How long notices are gathered before they are sent: a poll can write a printer and its job.
const GATHER: Duration = Duration::from_millis(100);
/// How long to wait before retrying an unavailable journal.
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

/// The owner state needed to render a changed printer.
struct Source {
    pool: Pool,
    filaments: Arc<Catalog>,
    sessions: Sessions,
}

impl Changes {
    /// Start at the last committed position before accepting streams or resuming sessions.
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
        let cursor = journal::last_position(&source.pool).await?;
        let watch = tokio::spawn(journal::watch(source, changes.clone(), cursor, nudges));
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

/// One thing heard.
#[derive(Debug, PartialEq, Eq)]
enum Heard {
    Printer(Uuid),
    Sampled(Uuid),
    /// A gap in the journal or a lagged picture subscription.
    Missed,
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
    fn a_printer_heard_twice_is_read_once() {
        let id = Uuid::from_u128(7);
        let mut heap = Heap::default();
        heap.add(Heard::Printer(id));
        heap.add(Heard::Sampled(id));
        heap.add(Heard::Printer(id));
        assert_eq!(heap.printers.len(), 1);
        assert_eq!(heap.sampled.len(), 1);
        assert!(!heap.missed);
        heap.add(Heard::Missed);
        assert!(heap.missed);
    }
}
