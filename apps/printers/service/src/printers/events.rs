//! `GET /api/printers/events`: the workshop's change stream (ADR 0020). Each changed printer comes
//! as a `printer` event with the printer as the list shows it, a printer no longer saved as
//! `removed`, new samples as `sampled`, Filament invalidations as `filament`,
//! and missed printer changes as `reset`.

use std::convert::Infallible;
use std::time::Duration;

use axum::extract::State;
use axum::response::sse::Event;
use axum::response::sse::KeepAlive;
use axum::response::sse::Sse;
use futures::Stream;
use futures::StreamExt;
use futures::stream;
use serde_json::json;
use tokio::sync::broadcast;
use tokio::time::Instant;

use super::changes::Message;
use crate::app::AppState;

/// A comment this often keeps the proxy and the browser from closing a quiet stream.
const HEARTBEAT: Duration = Duration::from_secs(25);
/// A stream ends after this, so the browser opens another and passes the sign-in check again.
const LIFETIME: Duration = Duration::from_secs(15 * 60);

/// The change stream for one browser. It subscribes before it answers, so a change committed
/// after the browser sees the stream open is never missed.
pub(super) async fn stream(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    axum::Extension(access): axum::Extension<crate::permissions::Access>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let receiver = state.changes.sender.subscribe();
    let revoked = super::access::revoked(state.clone(), headers.clone(), access.clone());
    let actor = access.clone();
    let events = messages(receiver, Instant::now() + LIFETIME)
        .take_until(revoked)
        .take_while(move |message| {
            // A new advisory must not reach a former Admin between periodic
            // grant checks. Ordinary fleet updates still share one database read.
            if !matches!(actor, crate::permissions::Access::Admin { .. }) || !has_advisory(message)
            {
                return futures::future::Either::Left(futures::future::ready(true));
            }
            let (state, headers, actor) = (state.clone(), headers.clone(), actor.clone());
            futures::future::Either::Right(async move {
                state.current(&headers).await.ok().flatten() == Some(actor)
            })
        })
        .flat_map(move |message| stream::iter(events(message, &access).into_iter().map(Ok)));
    // A comment first, so the browser and the proxy see the stream open at once.
    let opened = stream::once(async { Ok(Event::default().comment("open")) });
    Sse::new(opened.chain(events)).keep_alive(KeepAlive::new().interval(HEARTBEAT))
}

fn has_advisory(message: &Message) -> bool {
    matches!(message,Message::Changed {printers,..} if printers.iter().any(|(_,view)| view.as_ref().is_some_and(|v|v.has_advisory)))
}

/// The messages for one stream until `end`. Nothing more is sent once `end` has passed, even
/// with messages waiting. A stream that fell behind is sent `reset`.
fn messages(receiver: broadcast::Receiver<Message>, end: Instant) -> impl Stream<Item = Message> {
    stream::unfold(receiver, move |mut receiver| async move {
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

fn events(message: Message, access: &crate::permissions::Access) -> Vec<Event> {
    match message {
        Message::Changed { printers, sampled } => printer_events(printers, sampled, access),
        Message::Filament => vec![Event::default().event("filament").data("{}")],
        Message::Reset => vec![Event::default().event("reset").data("{}")],
    }
}

fn printer_events(
    printers: Vec<(uuid::Uuid, Option<std::sync::Arc<super::changes::Views>>)>,
    sampled: Vec<uuid::Uuid>,
    access: &crate::permissions::Access,
) -> Vec<Event> {
    use crate::permissions::Access;
    let mut events: Vec<Event> = printers
        .into_iter()
        .map(|(id, view)| match view {
            Some(view) => Event::default().event("printer").data(match access {
                Access::Admin { .. } => &view.admin,
                Access::Member { .. } => view.linked.as_ref().unwrap_or(&view.monitoring),
                Access::Guest => &view.monitoring,
            }),
            None => Event::default()
                .event("removed")
                .data(json!({ "id": id }).to_string()),
        })
        .collect();
    if !sampled.is_empty() {
        let data = json!({ "ids": sampled }).to_string();
        events.push(Event::default().event("sampled").data(data));
    }
    events
}

#[cfg(test)]
mod tests {
    use futures::StreamExt;
    use tokio::sync::broadcast;
    use tokio::time::Instant;

    use super::Message;
    use super::messages;

    #[tokio::test]
    async fn a_stream_past_its_end_sends_nothing_more_though_messages_wait() {
        let (sender, receiver) = broadcast::channel(4);
        sender.send(Message::Reset).expect("send");
        let sent: Vec<Message> = messages(receiver, Instant::now()).collect().await;
        assert_eq!(sent.len(), 0);
    }

    #[tokio::test]
    async fn a_stream_that_fell_behind_is_told_to_read_everything_again() {
        let (sender, receiver) = broadcast::channel(1);
        let changed = || Message::Changed {
            printers: vec![],
            sampled: vec![],
        };
        sender.send(changed()).expect("send");
        sender.send(changed()).expect("send");
        let end = Instant::now() + std::time::Duration::from_secs(60);
        let first = std::pin::pin!(messages(receiver, end)).next().await;
        assert!(matches!(first, Some(Message::Reset)), "{first:?}");
    }
}
