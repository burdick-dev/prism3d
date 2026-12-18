//! The Spoolman-compatible websockets (ADR 0014), on the same paths as the reads: `/spool` for
//! every spool and `/spool/{spool_id}` for one, `/filament` and `/vendor`, and the root, `/`, for
//! all of them. A spool websocket sends an `added`, `updated` or `deleted` event in Spoolman's shape
//! for a change the filament service makes to a spool, whatever caused it, from the change
//! stream's own notices (ADR 0020). Each answers pings, and any text with `{"status":"healthy"}`.
//! Moonraker reports usage only while it holds `/spool` open.
//!
//! A filament is the values a spool shows, and a vendor its brand, so neither changes or goes: the
//! filament and vendor websockets send `added` when a changed spool shows one numbered since the
//! websocket opened, and those for one filament or vendor send nothing.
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
use super::numbers;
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

/// What a websocket follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watched {
    /// Every spool.
    Every,
    /// The spool with this number.
    One(i64),
    /// Filaments first shown.
    Filaments,
    /// Vendors first shown.
    Vendors,
    /// Every spool, and filaments and vendors first shown: the root websocket.
    All,
    /// One filament or vendor, which never changes.
    Quiet,
}

impl Watched {
    fn spools(self) -> bool {
        matches!(self, Self::Every | Self::One(_) | Self::All)
    }

    fn filaments(self) -> bool {
        matches!(self, Self::Filaments | Self::All)
    }

    fn vendors(self) -> bool {
        matches!(self, Self::Vendors | Self::All)
    }
}

/// The highest filament and vendor numbers a websocket has sent or found given before it opened:
/// one above them is sent as `added`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Seen {
    filament: i64,
    vendor: i64,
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
    let Some(mut seen) = opened(&state.pool).await else {
        let _ = socket.send(Message::Close(None)).await;
        return;
    };
    loop {
        let open = tokio::select! {
            incoming = socket.recv() => answer(&mut socket, incoming).await,
            message = changes.recv() => {
                match events(&state.pool, message, watched, &mut seen).await {
                    Some(events) => send(&mut socket, events).await,
                    None => close(&mut socket).await,
                }
            }
            _ = recheck.tick() => {
                still_admitted(&state.pool, admitted).await || close(&mut socket).await
            }
        };
        if !open {
            return;
        }
    }
}

/// What the websocket has seen when it opens: every number given so far.
async fn opened(pool: &PgPool) -> Option<Seen> {
    match numbers::latest(pool).await {
        Ok((filament, vendor)) => Some(Seen { filament, vendor }),
        Err(error) => {
            tracing::warn!(%error, "a Spoolman websocket could not read the numbers given so far");
            None
        }
    }
}

/// Answers what the client sent: a ping as it is read, and any text as healthy. Whether the
/// websocket stays open.
async fn answer(socket: &mut WebSocket, incoming: Option<Result<Message, axum::Error>>) -> bool {
    match incoming {
        Some(Ok(Message::Text(_))) => {
            let healthy = Utf8Bytes::from_static(r#"{"status":"healthy"}"#);
            socket.send(Message::Text(healthy)).await.is_ok()
        }
        Some(Ok(Message::Close(_)) | Err(_)) | None => false,
        Some(Ok(_)) => true,
    }
}

/// Sends each event, while the websocket takes them. Whether it stays open.
async fn send(socket: &mut WebSocket, events: Vec<Value>) -> bool {
    for event in events {
        let text = Utf8Bytes::from(event.to_string());
        if socket.send(Message::Text(text)).await.is_err() {
            return false;
        }
    }
    true
}

/// Closes the websocket; it is not open afterwards.
async fn close(socket: &mut WebSocket) -> bool {
    let _ = socket.send(Message::Close(None)).await;
    false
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

/// The events a change stream message makes for what `watched` follows, in Spoolman's shape; a
/// spool not shown as a Spoolman spool sends none. `None` when the websocket can't tell what
/// changed, or can't read it, and must close.
async fn events(
    pool: &PgPool,
    message: Result<changes::Message, RecvError>,
    watched: Watched,
    seen: &mut Seen,
) -> Option<Vec<Value>> {
    if watched == Watched::Quiet {
        return Some(Vec::new());
    }
    let changed = match message {
        Ok(changes::Message::Changed(changed)) => changed,
        Ok(changes::Message::Reset) | Err(_) => return None,
    };
    let codes = match changed.of("spools") {
        None => return Some(Vec::new()),
        Some(None) => return None,
        Some(Some(codes)) => codes,
    };
    match read(pool, codes, watched, seen).await {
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
    seen: &mut Seen,
) -> Result<Vec<Value>, sqlx::Error> {
    let codes: Vec<String> = codes.iter().cloned().collect();
    let reads: Vec<_> = spool_reads::read(pool, &codes)
        .await?
        .into_iter()
        .filter(|read| match watched {
            Watched::One(number) => read.row.number == number,
            _ => true,
        })
        .collect();
    if reads.is_empty() {
        return Ok(Vec::new());
    }
    let date = shape::time(Utc::now());
    let spools = shaped(pool, &reads).await?;
    let mut events = first_shown(&spools, seen, &date, watched);
    if !watched.spools() {
        return Ok(events);
    }
    let ids: Vec<Uuid> = reads.iter().map(|read| read.row.id).collect();
    let new = only_added(pool, &ids).await?;
    events.extend(reads.iter().zip(spools).filter_map(|(read, spool)| {
        let kind = if read.row.removed_at.is_some() {
            "deleted"
        } else if new.contains(&read.row.id) {
            "added"
        } else {
            "updated"
        };
        Some(event(kind, "spool", &date, spool?))
    }));
    Ok(events)
}

/// An `added` event for each filament and vendor `spools` show that is numbered above what the
/// websocket has `seen`, each once, for those `watched` follows; `seen` then counts them.
fn first_shown(
    spools: &[Option<Value>],
    seen: &mut Seen,
    date: &str,
    watched: Watched,
) -> Vec<Value> {
    let mut events = Vec::new();
    let mut filaments = BTreeSet::new();
    let mut vendors = BTreeSet::new();
    let number = |payload: &Value| payload["id"].as_i64().unwrap_or_default();
    for filament in spools.iter().flatten().map(|spool| &spool["filament"]) {
        let id = number(filament);
        if id > seen.filament && filaments.insert(id) && watched.filaments() {
            events.push(event("added", "filament", date, filament.clone()));
        }
        let Some(vendor) = filament.get("vendor") else {
            continue;
        };
        let id = number(vendor);
        if id > seen.vendor && vendors.insert(id) && watched.vendors() {
            events.push(event("added", "vendor", date, vendor.clone()));
        }
    }
    seen.filament = seen
        .filament
        .max(filaments.last().copied().unwrap_or_default());
    seen.vendor = seen.vendor.max(vendors.last().copied().unwrap_or_default());
    events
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
fn event(kind: &str, resource: &str, date: &str, payload: Value) -> Value {
    json!({ "type": kind, "resource": resource, "date": date, "payload": payload })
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
        let mut seen = Seen::default();
        assert_eq!(events(&pool, reset, Watched::Every, &mut seen).await, None);
        let behind = Err(RecvError::Lagged(3));
        assert_eq!(events(&pool, behind, Watched::Every, &mut seen).await, None);
        let mut any = changes::Changed::default();
        any.add("spools:");
        let any = Ok(changes::Message::Changed(any));
        assert_eq!(events(&pool, any, Watched::One(1), &mut seen).await, None);
    }

    #[tokio::test]
    async fn a_change_to_no_spool_sends_nothing_and_keeps_the_websocket_open() {
        let mut places = changes::Changed::default();
        places.add("places:7");
        let places = Ok(changes::Message::Changed(places));
        assert_eq!(
            events(&unread(), places, Watched::Every, &mut Seen::default()).await,
            Some(Vec::new())
        );
    }

    #[tokio::test]
    async fn a_websocket_closes_when_it_can_not_read_a_changed_spool() {
        let mut spool = changes::Changed::default();
        spool.add("spools:R7KQ");
        let spool = Ok(changes::Message::Changed(spool));
        let mut seen = Seen::default();
        assert_eq!(
            events(&unread(), spool, Watched::Every, &mut seen).await,
            None
        );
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
            event("updated", "spool", "2026-12-18T09:15:02Z", spool),
            json!({
                "type": "updated",
                "resource": "spool",
                "date": "2026-12-18T09:15:02Z",
                "payload": { "id": 57 },
            })
        );
    }

    #[tokio::test]
    async fn one_filament_or_vendor_never_sends_and_never_closes() {
        let reset = Ok(changes::Message::Reset);
        let mut seen = Seen::default();
        let sent = events(&unread(), reset, Watched::Quiet, &mut seen).await;
        assert_eq!(sent, Some(Vec::new()));
    }

    #[test]
    fn a_filament_or_vendor_numbered_since_the_websocket_opened_is_sent_once_as_added() {
        let spool = |filament: i64, vendor: Option<i64>| {
            let mut filament = json!({ "id": filament, "name": "PLA" });
            if let Some(vendor) = vendor {
                filament["vendor"] = json!({ "id": vendor, "name": "Prusament" });
            }
            Some(json!({ "id": 1, "filament": filament }))
        };
        let spools = [
            spool(4, Some(2)),
            spool(5, Some(3)),
            spool(5, Some(3)),
            spool(6, None),
            None,
        ];
        let date = "2026-12-18T09:15:02Z";
        let mut seen = Seen {
            filament: 4,
            vendor: 2,
        };
        let sent = first_shown(&spools, &mut seen, date, Watched::All);
        let named: Vec<(String, i64)> = sent
            .iter()
            .map(|event| {
                assert_eq!(event["type"], "added");
                let resource = event["resource"].as_str().unwrap().to_string();
                (resource, event["payload"]["id"].as_i64().unwrap())
            })
            .collect();
        let expected = [("filament", 5), ("vendor", 3), ("filament", 6)];
        assert_eq!(
            named,
            expected.map(|(resource, id)| (resource.to_string(), id))
        );
        assert_eq!(
            seen,
            Seen {
                filament: 6,
                vendor: 3
            }
        );
        assert!(first_shown(&spools, &mut seen, date, Watched::All).is_empty());
        let mut seen = Seen::default();
        let vendors = first_shown(&spools, &mut seen, date, Watched::Vendors);
        assert_eq!(vendors.len(), 2);
        assert_eq!(
            seen,
            Seen {
                filament: 6,
                vendor: 3
            }
        );
        let mut seen = Seen::default();
        assert!(first_shown(&spools, &mut seen, date, Watched::Every).is_empty());
        assert_eq!(
            seen.filament, 6,
            "a spool websocket still counts what it saw"
        );
    }
}
