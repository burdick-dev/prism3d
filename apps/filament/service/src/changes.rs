//! The change stream (ADR 0020). Both engines record pending notices in the change's own
//! transaction. Filament drains committed notices and broadcasts them in process.
//! They tell every browser with the app open what changed, at `GET /api/filament/events`,
//! as Server-Sent Events. An event names what changed and never its content: the browser reads
//! that through the API, which decides what it may see.
//!
//! Notices that come close together are sent as one event per kind, so an import of hundreds of
//! spools is a few events, not hundreds. When notices may have been missed, every stream is told
//! `reset` and the browser reads everything again.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::convert::Infallible;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::response::sse::Event;
use axum::response::sse::KeepAlive;
use axum::response::sse::Sse;
use axum::routing::get;
use futures_util::Stream;
use futures_util::StreamExt;
use futures_util::stream;
use sea_query::{CommonTableExpression, Expr, OnConflict, Query};
use serde_json::json;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::AppState;
use crate::database::{Pool, Transaction, query_pool, query_tx};

const NOTICES: &str = "filament_notices";

/// A comment this often keeps the proxy and the browser from closing a quiet stream.
const HEARTBEAT: Duration = Duration::from_secs(25);

/// A stream ends after this long. The browser opens another by itself, and the proxy checks the
/// sign-in again, so a stream never outlives a session by more than this.
const LIFETIME: Duration = Duration::from_secs(15 * 60);

/// How often the owner gathers pending notices.
const GATHER: Duration = Duration::from_millis(100);

/// A kind with more ids than this in one event names only the kind.
const MOST_IDS: usize = 100;

/// A larger batch is discarded with a reset rather than read into memory.
const MOST_NOTICES: u64 = 1024;

/// How long to wait before retrying a failed drain.
const RETRY: Duration = Duration::from_secs(5);

/// What changed, gathered from notices: for each kind, its ids, or `None` for any of that kind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changed(BTreeMap<String, Option<BTreeSet<String>>>);

impl Changed {
    /// Adds a `kind:id` notice. An empty id, or too many ids, means any of the kind.
    pub(crate) fn add(&mut self, notice: &str) {
        let Some((kind, id)) = notice.split_once(':') else {
            return;
        };
        let ids = self
            .0
            .entry(kind.to_string())
            .or_insert_with(|| Some(BTreeSet::new()));
        if id.is_empty() {
            *ids = None;
        } else if let Some(set) = ids {
            set.insert(id.to_string());
            if set.len() > MOST_IDS {
                *ids = None;
            }
        }
    }

    /// The ids of `kind` that changed: none when nothing of the kind did, and `Some(None)` when
    /// any of it may have.
    pub fn of(&self, kind: &str) -> Option<Option<&BTreeSet<String>>> {
        self.0.get(kind).map(Option::as_ref)
    }

    /// One event per kind: `{"ids": [...]}`, or `{}` for any of the kind.
    fn events(&self) -> Vec<Event> {
        self.0
            .iter()
            .map(|(kind, ids)| {
                let data = ids
                    .as_ref()
                    .map_or_else(|| json!({}), |ids| json!({ "ids": ids }));
                Event::default().event(kind).data(data.to_string())
            })
            .collect()
    }
}

/// What a stream is sent.
#[derive(Clone, Debug)]
pub enum Message {
    Changed(Changed),
    /// Notices may have been missed: everything may have changed.
    Reset,
}

/// The streams open on this process.
#[derive(Clone)]
pub struct Changes {
    sender: broadcast::Sender<Message>,
}

impl Default for Changes {
    fn default() -> Self {
        Self {
            sender: broadcast::channel(64).0,
        }
    }
}

impl Changes {
    /// Every message sent from now on, for another feed of changes, such as the Spoolman
    /// websockets.
    pub fn subscribe(&self) -> broadcast::Receiver<Message> {
        self.sender.subscribe()
    }

    /// The release observed a committed inventory revision or an owner recovery.
    pub fn invalidate_printer_slot_reads(&self) {
        let mut changed = Changed::default();
        changed.add("printer-slots:");
        self.send(Message::Changed(changed));
    }

    fn send(&self, message: Message) {
        // No stream open is not a failure.
        let _ = self.sender.send(message);
    }
}

/// Climate edits name one place; a changed machine display invalidates all places.
pub(crate) async fn queue_places(tx: &mut Transaction<'_>, code: Option<&str>) -> sqlx::Result<()> {
    query_tx!(
        tx,
        Query::insert()
            .into_table(NOTICES)
            .columns(["notice"])
            .values_panic([Expr::val(format!("places:{}", code.unwrap_or_default()))])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
        query_with,
        execute
    )?;
    Ok(())
}

/// No browser was connected before startup. Its initial reads see the committed state.
pub async fn start(pool: &Pool, changes: Changes) -> Result<JoinHandle<()>, sqlx::Error> {
    query_pool!(
        pool,
        Query::delete().from_table(NOTICES),
        query_with,
        execute
    )?;
    Ok(tokio::spawn(watch(pool.clone(), changes)))
}

async fn watch(pool: Pool, changes: Changes) {
    let mut missed = false;
    loop {
        tokio::select! {
            () = pool.closed() => return,
            () = tokio::time::sleep(if missed { RETRY } else { GATHER }) => {}
        }
        match drain_notices(&pool).await {
            Ok(message) => {
                if std::mem::take(&mut missed) {
                    changes.send(Message::Reset);
                } else if let Some(message) = message {
                    changes.send(message);
                }
            }
            Err(error) => {
                tracing::warn!(%error, "the change stream could not drain notices; trying again");
                if !missed {
                    changes.send(Message::Reset);
                }
                missed = true;
            }
        }
    }
}

async fn drain_notices(pool: &Pool) -> sqlx::Result<Option<Message>> {
    let mut pending = Query::select();
    pending.column("notice").limit(MOST_NOTICES + 1);
    let notices: Vec<String> = match pool {
        Pool::Postgres(_) => {
            // One statement drains exactly its snapshot, even if an earlier writer commits
            // later. The DELETE runs to completion regardless of the outer result limit.
            let removed = CommonTableExpression::new()
                .table_name("removed")
                .query(
                    Query::delete()
                        .from_table(NOTICES)
                        .returning_col("notice")
                        .take(),
                )
                .to_owned();
            query_pool!(
                pool,
                pending.distinct().from("removed").with_cte(removed),
                query_scalar_with,
                fetch_all
            )?
        }
        Pool::Sqlite(_) => {
            // SQLite already deduplicates by notice. Only reserve the writer when there
            // is work, then hold it from the bounded read through the whole-batch delete.
            let first: Option<String> = query_pool!(
                pool,
                Query::select().column("notice").from(NOTICES).limit(1),
                query_scalar_with,
                fetch_optional
            )?;
            if first.is_none() {
                return Ok(None);
            }
            let mut tx = pool.begin().await?;
            let notices = query_tx!(&mut tx, pending.from(NOTICES), query_scalar_with, fetch_all)?;
            query_tx!(
                &mut tx,
                Query::delete().from_table(NOTICES),
                query_with,
                execute
            )?;
            tx.commit().await?;
            notices
        }
    };
    if notices.is_empty() {
        return Ok(None);
    }
    if notices.len() as u64 > MOST_NOTICES {
        // Drop the entire backlog, including the part we didn't read, so no stale notices
        // follow the reset.
        return Ok(Some(Message::Reset));
    }
    let mut changed = Changed::default();
    for notice in notices {
        changed.add(&notice);
    }
    Ok(Some(Message::Changed(changed)))
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/filament/events", get(events))
}

/// The change stream for one browser. It subscribes before it answers, so a change committed after
/// the browser sees the stream open is never missed.
async fn events(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let receiver = state.changes.subscribe();
    // Supervisor checks the ingress session on connection, not on each event.
    let lifetime = match state.mode {
        crate::Mode::HomeAssistant => Duration::from_secs(30),
        _ => LIFETIME,
    };
    let end = Instant::now() + lifetime;
    let events = messages(receiver, end).flat_map(|message| {
        let events = match message {
            Message::Changed(changed) => changed.events(),
            Message::Reset => vec![Event::default().event("reset").data("{}")],
        };
        stream::iter(events.into_iter().map(Ok))
    });
    // A comment first, so the browser and the proxy see the stream open at once.
    let opened = stream::once(async { Ok(Event::default().comment("open")) });
    Sse::new(opened.chain(events)).keep_alive(KeepAlive::new().interval(HEARTBEAT))
}

/// The messages for one stream until `end`. Nothing more is sent once `end` has passed, even with
/// messages waiting: the stream ends so the browser opens another, and passes the sign-in check
/// again.
fn messages(receiver: broadcast::Receiver<Message>, end: Instant) -> impl Stream<Item = Message> {
    stream::unfold(receiver, move |mut receiver| async move {
        // A message already waiting would otherwise be taken before the deadline is checked.
        if Instant::now() >= end {
            return None;
        }
        let message = match tokio::time::timeout_at(end, receiver.recv()).await {
            Err(_) | Ok(Err(broadcast::error::RecvError::Closed)) => return None,
            Ok(Err(broadcast::error::RecvError::Lagged(_))) => Message::Reset,
            Ok(Ok(message)) => message,
        };
        Some((message, receiver))
    })
}

#[cfg(test)]
mod tests;
