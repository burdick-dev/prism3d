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
use axum::http::StatusCode;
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

/// Opens the websocket. It listens, and reads the numbers given so far, before it answers, so no
/// change after the upgrade is missed and no filament or vendor first shown after it is taken as
/// seen, whichever websocket numbered it.
pub async fn watch(
    state: AppState,
    admitted: Admitted,
    upgrade: WebSocketUpgrade,
    watched: Watched,
) -> Response {
    let changes = state.changes.subscribe();
    let Some(seen) = opened(&state.pool).await else {
        return super::message(
            StatusCode::SERVICE_UNAVAILABLE,
            "Prism3D could not open the websocket. Try again.",
        );
    };
    upgrade.on_upgrade(move |socket| serve(state, admitted, socket, changes, watched, seen))
}

async fn serve(
    state: AppState,
    admitted: Admitted,
    mut socket: WebSocket,
    mut changes: broadcast::Receiver<changes::Message>,
    watched: Watched,
    mut seen: Seen,
) {
    let mut recheck = tokio::time::interval_at(tokio::time::Instant::now() + RECHECK, RECHECK);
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
        .filter(|read| !read.row.on_order)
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

/// Which of the spools have nothing in their history but being added, or nothing after being
/// received (stored with the move that put it in a place): Spoolman never saw a spool on order.
async fn only_added(pool: &PgPool, ids: &[Uuid]) -> Result<Vec<Uuid>, sqlx::Error> {
    use sea_query::extension::postgres::PgFunc;
    use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
    use sea_query_sqlx::SqlxBinder;
    use sqlx::AssertSqlSafe;

    let received = Query::select()
        .expr(Func::max(Expr::col(("r", "created_at"))))
        .from_as("spool_events", "r")
        .and_where(Expr::col(("r", "spool_id")).equals(("s", "id")))
        .and_where(Expr::col(("r", "kind")).eq("received"))
        .take();
    let later = Query::select()
        .expr(Expr::Constant(1.into()))
        .from_as("spool_events", "e")
        .and_where(Expr::col(("e", "spool_id")).equals(("s", "id")))
        .and_where(Expr::col(("e", "kind")).ne("added"))
        .and_where(Expr::col(("e", "created_at")).gt(Func::coalesce([
            received.into(),
            Expr::val("-infinity").cast_as("timestamptz"),
        ])))
        .take();
    let (sql, args) = Query::select()
        .column(("s", "id"))
        .from_as("spools", "s")
        .and_where(Expr::col(("s", "id")).eq(PgFunc::any(ids.to_vec())))
        .and_where(Expr::not_exists(later))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}

/// One event in Spoolman's shape.
fn event(kind: &str, resource: &str, date: &str, payload: Value) -> Value {
    json!({ "type": kind, "resource": resource, "date": date, "payload": payload })
}

#[cfg(test)]
mod tests;
