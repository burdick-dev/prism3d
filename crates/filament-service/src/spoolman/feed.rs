//! The Spoolman-compatible spool websockets (ADR 0014): `/spool` for every spool and
//! `/spool/{spool_id}` for one, on the same paths as the reads. Each sends an `added`, `updated` or
//! `deleted` event in Spoolman's shape for a change the filament service makes to a spool, whatever
//! caused it, from the change stream's own notices (ADR 0020). It answers pings, and any text with
//! `{"status":"healthy"}`. Moonraker reports usage only while it holds `/spool` open.
//!
//! The change stream names what changed. When it can't, because more than its limit changed at
//! once, its listener missed notices, or this websocket fell behind, or when a changed spool can't
//! be read, the websocket is closed: Spoolman has no event for "anything may have changed", and
//! Moonraker reads its spool again when it reconnects. A spool deleted outright, rather than
//! removed, is gone before its event can be read, so it sends none; a client that asks for it
//! next is answered 404.
//!
//! The allowlist is checked again every minute while a websocket is open, so one whose address is
//! taken off the list is closed.

use std::collections::BTreeSet;
use std::time::Duration;

use axum::extract::FromRequestParts;
use axum::extract::ws::Message;
use axum::extract::ws::Utf8Bytes;
use axum::extract::ws::WebSocket;
use axum::extract::ws::WebSocketUpgrade;
use axum::http::header::UPGRADE;
use axum::http::request::Parts;
use axum::response::IntoResponse;
use axum::response::Response;
use chrono::Utc;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use super::Admitted;
use super::addresses;
use super::shape;
use super::spools::shaped;
use crate::AppState;
use crate::changes;
use crate::public_api::spool_reads;

/// How often an open websocket's address is checked against the allowlist again.
const RECHECK: Duration = Duration::from_secs(60);

/// The websocket a request asks to upgrade to, if it asks; a plain request reads instead.
pub struct Upgrade(pub Option<WebSocketUpgrade>);

impl<S: Send + Sync> FromRequestParts<S> for Upgrade {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let asked = parts
            .headers
            .get(UPGRADE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.eq_ignore_ascii_case("websocket"));
        if !asked {
            return Ok(Self(None));
        }
        WebSocketUpgrade::from_request_parts(parts, state)
            .await
            .map(|upgrade| Self(Some(upgrade)))
            .map_err(IntoResponse::into_response)
    }
}

/// Which spools a websocket follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watched {
    Every,
    One(i64),
}

/// Opens the websocket. It listens before it answers, so no change after the upgrade is missed.
pub fn watch(
    state: AppState,
    admitted: Admitted,
    upgrade: WebSocketUpgrade,
    watched: Watched,
) -> Response {
    let changes = state.changes.subscribe();
    upgrade.on_upgrade(move |socket| serve(state, admitted, socket, changes, watched))
}

async fn serve(
    state: AppState,
    admitted: Admitted,
    mut socket: WebSocket,
    mut changes: broadcast::Receiver<changes::Message>,
    watched: Watched,
) {
    let mut recheck = tokio::time::interval_at(tokio::time::Instant::now() + RECHECK, RECHECK);
    loop {
        tokio::select! {
            incoming = socket.recv() => match incoming {
                // Pings are answered as they are read.
                Some(Ok(Message::Text(_))) => {
                    let healthy = Utf8Bytes::from_static(r#"{"status":"healthy"}"#);
                    if socket.send(Message::Text(healthy)).await.is_err() {
                        return;
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
            message = changes.recv() => {
                let Some(events) = events(&state.pool, message, watched).await else {
                    let _ = socket.send(Message::Close(None)).await;
                    return;
                };
                for event in events {
                    let text = Utf8Bytes::from(event.to_string());
                    if socket.send(Message::Text(text)).await.is_err() {
                        return;
                    }
                }
            }
            _ = recheck.tick() => {
                if !still_admitted(&state.pool, admitted).await {
                    let _ = socket.send(Message::Close(None)).await;
                    return;
                }
            }
        }
    }
}

async fn still_admitted(pool: &PgPool, admitted: Admitted) -> bool {
    match addresses::covers(pool, admitted.caller).await {
        Ok(covered) => covered,
        Err(error) => {
            tracing::warn!(%error, "a Spoolman websocket's address could not be checked");
            // A database that can't be asked closes nothing; the next check asks again.
            true
        }
    }
}

/// The events a change stream message makes for the spools `watched` follows, in Spoolman's
/// shape; a spool not shown as a Spoolman spool sends none. `None` when the websocket can't tell
/// what changed, or can't read it, and must close.
async fn events(
    pool: &PgPool,
    message: Result<changes::Message, RecvError>,
    watched: Watched,
) -> Option<Vec<Value>> {
    let changed = match message {
        Ok(changes::Message::Changed(changed)) => changed,
        Ok(changes::Message::Reset) | Err(_) => return None,
    };
    let codes = match changed.of("spools") {
        None => return Some(Vec::new()),
        Some(None) => return None,
        Some(Some(codes)) => codes,
    };
    match read(pool, codes, watched).await {
        Ok(events) => Some(events),
        Err(error) => {
            tracing::warn!(%error, "the Spoolman websocket could not read changed spools");
            None
        }
    }
}

async fn read(
    pool: &PgPool,
    codes: &BTreeSet<String>,
    watched: Watched,
) -> Result<Vec<Value>, sqlx::Error> {
    let codes: Vec<String> = codes.iter().cloned().collect();
    let reads: Vec<_> = spool_reads::read(pool, &codes)
        .await?
        .into_iter()
        .filter(|read| match watched {
            Watched::Every => true,
            Watched::One(number) => read.row.number == number,
        })
        .collect();
    if reads.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<Uuid> = reads.iter().map(|read| read.row.id).collect();
    let new = only_added(pool, &ids).await?;
    let date = shape::time(Utc::now());
    let spools = shaped(pool, &reads).await?;
    Ok(reads
        .iter()
        .zip(spools)
        .filter_map(|(read, spool)| {
            let kind = if read.row.removed_at.is_some() {
                "deleted"
            } else if new.contains(&read.row.id) {
                "added"
            } else {
                "updated"
            };
            Some(event(kind, &date, spool?))
        })
        .collect())
}

/// Which of the spools have nothing in their history but being added.
async fn only_added(pool: &PgPool, ids: &[Uuid]) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "select s.id from spools s where s.id = any($1) and not exists ( \
           select 1 from spool_events e where e.spool_id = s.id and e.kind <> 'added')",
    )
    .bind(ids)
    .fetch_all(pool)
    .await
}

/// One event in Spoolman's shape.
fn event(kind: &str, date: &str, spool: Value) -> Value {
    json!({ "type": kind, "resource": "spool", "date": date, "payload": spool })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pool that never connects, and gives up at once: a read through it fails.
    fn unread() -> PgPool {
        let nowhere = sqlx::postgres::PgConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(200))
            .connect_lazy_with(nowhere)
    }

    #[tokio::test]
    async fn a_websocket_closes_when_it_can_not_tell_which_spools_changed() {
        let pool = unread();
        let reset = Ok(changes::Message::Reset);
        assert_eq!(events(&pool, reset, Watched::Every).await, None);
        let behind = Err(RecvError::Lagged(3));
        assert_eq!(events(&pool, behind, Watched::Every).await, None);
        let mut any = changes::Changed::default();
        any.add("spools:");
        let any = Ok(changes::Message::Changed(any));
        assert_eq!(events(&pool, any, Watched::One(1)).await, None);
    }

    #[tokio::test]
    async fn a_change_to_no_spool_sends_nothing_and_keeps_the_websocket_open() {
        let mut places = changes::Changed::default();
        places.add("places:7");
        let places = Ok(changes::Message::Changed(places));
        assert_eq!(
            events(&unread(), places, Watched::Every).await,
            Some(Vec::new())
        );
    }

    #[tokio::test]
    async fn a_websocket_closes_when_it_can_not_read_a_changed_spool() {
        let mut spool = changes::Changed::default();
        spool.add("spools:R7KQ");
        let spool = Ok(changes::Message::Changed(spool));
        assert_eq!(events(&unread(), spool, Watched::Every).await, None);
    }

    #[tokio::test]
    async fn a_websocket_stays_open_while_its_address_can_not_be_checked() {
        let admitted = Admitted {
            caller: "192.168.1.42".parse().expect("address"),
            entry: Uuid::nil(),
        };
        assert!(still_admitted(&unread(), admitted).await);
    }

    #[test]
    fn an_event_carries_the_spool_as_spoolman_sends_it() {
        let spool = json!({ "id": 57 });
        assert_eq!(
            event("updated", "2026-12-18T09:15:02Z", spool),
            json!({
                "type": "updated",
                "resource": "spool",
                "date": "2026-12-18T09:15:02Z",
                "payload": { "id": 57 },
            })
        );
    }
}
