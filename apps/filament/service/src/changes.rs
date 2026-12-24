//! The change stream (ADR 0020). Every committed change to what the filament app shows sends
//! `NOTIFY filament_changes` from a trigger, in the change's own transaction. Each process listens
//! on that channel and sends what changed to every browser with the app open, at
//! `GET /api/filament/events`, as Server-Sent Events. An event names what changed and never its
//! content: the browser reads that through the API, which decides what it may see.
//!
//! Notices that come close together are sent as one event per kind, so an import of hundreds of
//! spools is a few events, not hundreds. When the listener loses its connection, notices sent
//! meanwhile are lost, so every stream is told `reset` and the browser reads everything again.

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
use serde_json::json;
use sqlx::PgPool;
use sqlx::postgres::PgListener;
use tokio::sync::broadcast;
use tokio::time::Instant;

use crate::AppState;

/// The channel the triggers of migration 0018 notify.
pub const CHANNEL: &str = "filament_changes";

/// A comment this often keeps the proxy and the browser from closing a quiet stream.
const HEARTBEAT: Duration = Duration::from_secs(25);

/// A stream ends after this long. The browser opens another by itself, and the proxy checks the
/// sign-in again, so a stream never outlives a session by more than this.
const LIFETIME: Duration = Duration::from_secs(15 * 60);

/// Notices that come within this of the first are sent with it.
const GATHER: Duration = Duration::from_millis(100);

/// A kind with more ids than this in one event names only the kind.
const MOST_IDS: usize = 100;

/// How long to wait before listening again after the connection could not be made.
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

/// Sends what `listener` hears to every open stream, until the service stops. Startup listens
/// before the service answers anything, so no stream opens before it. When the connection is lost
/// it listens again, and then tells every stream `reset`: notices sent meanwhile were missed.
pub async fn watch(pool: PgPool, changes: Changes, mut listener: PgListener) {
    loop {
        relay(&mut listener, &changes).await;
        tracing::warn!("the change stream's listener lost its connection; listening again");
        listener = listen_again(&pool).await;
        changes.send(Message::Reset);
    }
}

async fn listen_again(pool: &PgPool) -> PgListener {
    loop {
        match listen(pool).await {
            Ok(listener) => return listener,
            Err(error) => {
                tracing::warn!(%error, "the change stream could not listen; trying again");
                tokio::time::sleep(RETRY).await;
            }
        }
    }
}

/// A connection listening on `filament_changes`. It does not reconnect by itself: a reconnect cut
/// short by the gather deadline would otherwise lose the news that notices were missed, and no
/// stream would hear `reset`. `watch` listens again instead.
pub async fn listen(pool: &PgPool) -> Result<PgListener, sqlx::Error> {
    let mut listener = PgListener::connect_with(pool).await?;
    listener.eager_reconnect(false);
    listener.listen(CHANNEL).await?;
    Ok(listener)
}

/// Sends notices on, gathered, until the connection is lost.
async fn relay(listener: &mut PgListener, changes: &Changes) {
    while let Ok(Some(first)) = listener.try_recv().await {
        let mut changed = Changed::default();
        changed.add(first.payload());
        let lost = gather(listener, &mut changed).await;
        changes.send(Message::Changed(changed));
        if lost {
            return;
        }
    }
}

/// Adds the notices that come within `GATHER`; answers whether the connection was lost meanwhile.
async fn gather(listener: &mut PgListener, changed: &mut Changed) -> bool {
    let until = Instant::now() + GATHER;
    loop {
        match tokio::time::timeout_at(until, listener.try_recv()).await {
            Err(_) => return false,
            Ok(Ok(Some(notice))) => changed.add(notice.payload()),
            Ok(_) => return true,
        }
    }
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
mod tests {
    use futures_util::StreamExt;
    use tokio::sync::broadcast;
    use tokio::time::Instant;

    use super::Changed;
    use super::MOST_IDS;
    use super::Message;
    use super::messages;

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
}
