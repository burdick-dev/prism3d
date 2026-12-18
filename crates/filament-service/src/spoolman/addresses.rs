//! The Spoolman-compatible API's allowlist (ADR 0014), as settings lists and changes it, and the
//! only code that reads or writes `spoolman_addresses`. It works whether or not the workshop
//! requires sign-in: the programs it admits can't sign in, so their address is the only check.

use std::net::IpAddr;

use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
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
use sqlx::PgPool;
use uuid::Uuid;

use super::network;
use crate::AppState;
use crate::Failure;

/// The longest name an entry may have.
const NAME_LIMIT: usize = 80;

/// An entry as settings shows it: one address bare, a range with its prefix.
const SHOWN: &str = "case when masklen(network) = case family(network) when 4 then 32 else 128 end \
                     then host(network) else network::text end";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/spoolman/addresses", get(list).post(add))
        .route("/api/filament/spoolman/addresses/{id}", delete(remove))
}

/// An address or range allowed to reach `/spoolman`, and what is there.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Address {
    pub id: Uuid,
    pub network: String,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub last_request_at: Option<DateTime<Utc>>,
}

async fn list(State(state): State<AppState>) -> Result<Response, Failure> {
    let addresses: Vec<Address> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "select id, {SHOWN} as network, name, created_at, last_request_at \
         from spoolman_addresses order by created_at, id"
    )))
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(json!({ "addresses": addresses })).into_response())
}

#[derive(Deserialize)]
struct Adding {
    network: String,
    name: String,
}

/// The entry and its name, trimmed, or what is wrong with them.
fn checked(adding: &Adding) -> Result<(String, String), Failure> {
    let network = network::entry(&adding.network).map_err(Failure::Refused)?;
    let name = adding.name.trim();
    if name.is_empty() {
        return Err(Failure::Refused("Say what is at this address.".into()));
    }
    if name.chars().count() > NAME_LIMIT {
        return Err(Failure::Refused(format!(
            "A name is at most {NAME_LIMIT} characters."
        )));
    }
    Ok((network, name.to_string()))
}

/// An entry that overlaps `network`, and whether it holds all of it, named for a refusal.
#[derive(sqlx::FromRow)]
struct Overlap {
    name: String,
    shown: String,
    covers: bool,
    ours: String,
}

async fn overlap(pool: &PgPool, network: &str) -> Result<Option<Overlap>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "select name, {SHOWN} as shown, network >>= network($1::inet) as covers, \
         (select {SHOWN} from (select network($1::inet) as network) ours) as ours \
         from spoolman_addresses where network && network($1::inet) order by created_at limit 1"
    )))
    .bind(network)
    .fetch_optional(pool)
    .await
}

/// Why an entry overlapping another was refused, naming the other when it is still there.
fn overlapping(found: Option<Overlap>) -> Failure {
    let Some(Overlap {
        name,
        shown,
        covers,
        ours,
    }) = found
    else {
        return Failure::Conflict(
            "Another entry covers part of this address. Reload to see it.".into(),
        );
    };
    Failure::Conflict(if covers {
        format!("{ours} is already covered by {name}'s entry, {shown}.")
    } else {
        format!(
            "{ours} is already covered: {name}'s entry, {shown}, is inside it. Remove that entry \
             first, or add a narrower range."
        )
    })
}

/// Adds an entry. Entries never overlap: the table refuses one that would, and the refusal
/// names the entry in the way.
async fn add(
    State(state): State<AppState>,
    adding: Result<Json<Adding>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(adding) = adding?;
    let (network, name) = checked(&adding)?;
    let added: Result<Address, sqlx::Error> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "insert into spoolman_addresses (id, network, name) values ($1, network($2::inet), $3) \
         returning id, {SHOWN} as network, name, created_at, last_request_at"
    )))
    .bind(Uuid::new_v4())
    .bind(&network)
    .bind(&name)
    .fetch_one(&state.pool)
    .await;
    match added {
        Ok(address) => Ok((StatusCode::CREATED, Json(address)).into_response()),
        Err(error) if overlaps(&error) => Err(overlapping(overlap(&state.pool, &network).await?)),
        Err(error) => Err(error.into()),
    }
}

fn overlaps(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.constraint())
        .is_some_and(|constraint| constraint == "spoolman_addresses_no_overlap")
}

async fn remove(State(state): State<AppState>, Path(id): Path<Uuid>) -> Result<Response, Failure> {
    let removed = sqlx::query("delete from spoolman_addresses where id = $1")
        .bind(id)
        .execute(&state.pool)
        .await?
        .rows_affected();
    if removed == 1 {
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        Err(Failure::NotFound("No entry has that id.".into()))
    }
}

/// The entry that admits `caller`, if one does, noting when it last made a request. Entries never
/// overlap, so at most one does.
pub async fn admits(pool: &PgPool, caller: IpAddr) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "update spoolman_addresses set last_request_at = now() where network >>= $1::inet \
         returning id",
    )
    .bind(caller.to_string())
    .fetch_optional(pool)
    .await
}

/// Whether an entry still covers `caller`, without noting a request: an open websocket asks this,
/// and holding one open is not making requests.
pub async fn covers(pool: &PgPool, caller: IpAddr) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "select exists (select 1 from spoolman_addresses where network >>= $1::inet)",
    )
    .bind(caller.to_string())
    .fetch_one(pool)
    .await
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

    #[test]
    fn an_overlap_names_the_entry_in_the_way_either_way_round() {
        let found = |covers| Overlap {
            name: "Lab".into(),
            shown: "10.0.0.0/8".into(),
            covers,
            ours: "10.1.2.3".into(),
        };
        assert_eq!(
            said(overlapping(Some(found(true)))),
            "10.1.2.3 is already covered by Lab's entry, 10.0.0.0/8."
        );
        assert!(said(overlapping(Some(found(false)))).contains("is inside it"));
    }

    #[test]
    fn an_overlap_whose_entry_was_removed_meanwhile_asks_for_a_reload() {
        assert!(said(overlapping(None)).contains("Reload"));
    }
}
