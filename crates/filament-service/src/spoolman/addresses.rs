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

fn overlapping(found: &Overlap) -> Failure {
    let Overlap {
        name,
        shown,
        covers,
        ours,
    } = found;
    Failure::Conflict(if *covers {
        format!("{ours} is already covered by {name}'s entry, {shown}.")
    } else {
        format!(
            "{ours} is already covered: {name}'s entry, {shown}, is inside it. Remove that entry \
             first, or add a narrower range."
        )
    })
}

async fn add(
    State(state): State<AppState>,
    adding: Result<Json<Adding>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(adding) = adding?;
    let (network, name) = checked(&adding)?;
    if let Some(found) = overlap(&state.pool, &network).await? {
        return Err(overlapping(&found));
    }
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
        // Another entry was added meanwhile.
        Err(error) if overlaps(&error) => Err(Failure::Conflict(
            "Another entry covering this address was just added. Reload to see it.".into(),
        )),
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

/// Whether an entry admits `caller`, noting when it last made a request.
pub async fn admits(pool: &PgPool, caller: IpAddr) -> Result<bool, sqlx::Error> {
    let admitted = sqlx::query(
        "update spoolman_addresses set last_request_at = now() where network >>= $1::inet",
    )
    .bind(caller.to_string())
    .execute(pool)
    .await?
    .rows_affected();
    Ok(admitted > 0)
}
