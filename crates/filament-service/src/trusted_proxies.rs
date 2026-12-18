//! The proxies Settings trusts to pass on a caller's address (ADR 0025), and the only code that
//! writes `trusted_proxies`. The Spoolman-compatible API and the public API read a caller's
//! address through them ([`crate::caller_address`]). A trusted proxy never overlaps another, nor
//! an address the Spoolman allowlist admits: together they would admit everyone behind the proxy.

use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::delete;
use axum::routing::get;
use chrono::DateTime;
use chrono::Utc;
use serde::Deserialize;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::caller_address;
use crate::network;
use crate::network::Overlap;
use crate::network::SHOWN;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/trusted-proxies", get(list).post(add))
        .route("/api/filament/trusted-proxies/{id}", delete(remove))
}

/// A proxy trusted to pass on the address a request came from, and what it is.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Proxy {
    pub id: Uuid,
    pub network: String,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub last_forwarded_at: Option<DateTime<Utc>>,
}

/// The trusted proxies, oldest first, and the address this request reached the bundled proxy
/// from, so a proxy in front of it can be recognized and trusted.
async fn list(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, Failure> {
    let proxies: Vec<Proxy> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "select id, {SHOWN} as network, name, created_at, last_forwarded_at \
         from trusted_proxies order by created_at, id"
    )))
    .fetch_all(&state.pool)
    .await?;
    let seen_from = caller_address::peer(&headers).map(|address| address.to_string());
    Ok(Json(json!({ "proxies": proxies, "seen_from": seen_from })).into_response())
}

#[derive(Deserialize)]
struct Adding {
    network: String,
    name: String,
}

/// Adds a trusted proxy. The table refuses one that overlaps another proxy or an allowlist entry,
/// and the refusal names the entry in the way.
async fn add(
    State(state): State<AppState>,
    adding: Result<Json<Adding>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(adding) = adding?;
    let (network, name) = network::checked(&adding.network, &adding.name)?;
    let added: Result<Proxy, sqlx::Error> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "insert into trusted_proxies (id, network, name) values ($1, network($2::inet), $3) \
         returning id, {SHOWN} as network, name, created_at, last_forwarded_at"
    )))
    .bind(Uuid::new_v4())
    .bind(&network)
    .bind(&name)
    .fetch_one(&state.pool)
    .await;
    match added {
        Ok(proxy) => Ok((StatusCode::CREATED, Json(proxy)).into_response()),
        Err(error) => match network::refused_by(&error) {
            Some("trusted_proxies_no_overlap") => Err(another_proxy(
                network::overlap(&state.pool, "trusted_proxies", &network).await?,
            )),
            Some("trusted_proxies_apart") => Err(allowed_address(
                network::overlap(&state.pool, "spoolman_addresses", &network).await?,
            )),
            _ => Err(error.into()),
        },
    }
}

/// Why a proxy overlapping another was refused.
fn another_proxy(found: Option<Overlap>) -> Failure {
    let Some(Overlap {
        name,
        shown,
        covers,
        ours,
    }) = found
    else {
        return Failure::Conflict(
            "Another trusted proxy covers part of this address. Reload to see it.".into(),
        );
    };
    Failure::Conflict(if covers {
        format!("{ours} is already trusted as {name}, {shown}.")
    } else {
        format!(
            "{ours} covers {name}, {shown}, which is already trusted. Remove that proxy first, \
             or add a narrower range."
        )
    })
}

/// Why a proxy overlapping an address the Spoolman allowlist admits was refused.
fn allowed_address(found: Option<Overlap>) -> Failure {
    let Some(Overlap {
        name, shown, ours, ..
    }) = found
    else {
        return Failure::Conflict(
            "A Spoolman allowlist entry covers part of this address. Reload to see it.".into(),
        );
    };
    Failure::Conflict(format!(
        "{ours} overlaps {name}, {shown}, on the Spoolman allowlist. A trusted proxy can't overlap \
         an allowed address. Add only your proxy's address."
    ))
}

async fn remove(State(state): State<AppState>, Path(id): Path<Uuid>) -> Result<Response, Failure> {
    let removed = sqlx::query("delete from trusted_proxies where id = $1")
        .bind(id)
        .execute(&state.pool)
        .await?
        .rows_affected();
    if removed == 1 {
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        Err(Failure::NotFound("No trusted proxy has that id.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(failure: Failure) -> String {
        match failure {
            Failure::Conflict(message) => message,
            _ => panic!("not a conflict"),
        }
    }

    fn found(covers: bool) -> Option<Overlap> {
        Some(Overlap {
            name: "Voron 2.4 · Moonraker".into(),
            shown: "192.168.1.42".into(),
            covers,
            ours: "192.168.1.0/24".into(),
        })
    }

    #[test]
    fn an_overlap_names_the_entry_in_the_way() {
        assert_eq!(
            said(another_proxy(found(true))),
            "192.168.1.0/24 is already trusted as Voron 2.4 · Moonraker, 192.168.1.42."
        );
        assert!(said(another_proxy(found(false))).contains("Remove that proxy first"));
        assert!(
            said(allowed_address(found(false)))
                .starts_with("192.168.1.0/24 overlaps Voron 2.4 · Moonraker, 192.168.1.42, on the Spoolman allowlist.")
        );
    }

    #[test]
    fn an_overlap_whose_entry_was_removed_meanwhile_asks_for_a_reload() {
        assert!(said(another_proxy(None)).contains("Reload"));
        assert!(said(allowed_address(None)).contains("Reload"));
    }
}
