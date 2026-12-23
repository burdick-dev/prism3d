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
use axum::routing::post;
use chrono::DateTime;
use chrono::Utc;
use serde::Deserialize;
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::access::Admin;
use crate::network;
use crate::network::InTheWay;
use crate::network::Overlap;
use crate::network::OverlapCode;
use crate::network::Refusal;
use crate::network::SHOWN;

pub fn routes() -> Router<AppState> {
    manual_routes().route("/api/filament/spoolman/addresses/tailnet", post(add_device))
}

pub fn manual_routes() -> Router<AppState> {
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
    /// The tailnet device this entry follows (ADR 0025), when it was added from one.
    #[sqlx(default)]
    pub tailnet_device: Option<String>,
    /// When that device left the tailnet. Its entries stay at its last addresses.
    #[sqlx(default)]
    pub device_gone_since: Option<DateTime<Utc>>,
}

async fn list(State(state): State<AppState>) -> Result<Response, Failure> {
    let addresses: Vec<Address> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "select s.id, {SHOWN} as network, s.name, s.created_at, s.last_request_at, \
         s.tailnet_device, d.gone_since as device_gone_since \
         from spoolman_addresses s left join tailnet_devices d on d.id = s.tailnet_device \
         order by s.created_at, network, s.id"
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

/// Why an entry overlapping another was refused, naming the other when it is still there.
fn overlapping(found: InTheWay) -> Failure {
    found.conflict(OverlapCode::SpoolmanAddressOverlap, |found| match found {
        InTheWay::Gone => "Another entry covers part of this address. Reload to see it.".into(),
        InTheWay::Covers(Overlap {
            name, shown, ours, ..
        }) => format!("{ours} is already covered by {name}'s entry, {shown}."),
        InTheWay::Inside(Overlap {
            name, shown, ours, ..
        }) => format!(
            "{ours} is already covered: {name}'s entry, {shown}, is inside it. Remove that entry \
             first, or add a narrower range."
        ),
    })
}

/// Adds an entry. Entries never overlap: the table refuses one that would, and the refusal
/// names the entry in the way.
async fn add(
    admin: Admin,
    adding: Result<Json<Adding>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(adding) = adding?;
    let checked = network::checked(&adding.network, &adding.name)?;
    network::add::<Address>(
        admin,
        "spoolman_addresses",
        "last_request_at",
        checked,
        &REFUSALS,
    )
    .await
}

/// What refuses an entry: another entry, or a trusted proxy, in the way.
const REFUSALS: [Refusal; 2] = [
    Refusal {
        constraint: "spoolman_addresses_no_overlap",
        table: "spoolman_addresses",
        says: overlapping,
    },
    Refusal {
        constraint: "spoolman_addresses_apart",
        table: "trusted_proxies",
        says: proxy_in_the_way,
    },
];

/// Why an entry overlapping a trusted proxy was refused: the allowlist would admit everyone behind
/// the proxy.
fn proxy_in_the_way(found: InTheWay) -> Failure {
    found.conflict(OverlapCode::TrustedProxyOverlap, |found| match found {
        InTheWay::Gone => "A trusted proxy covers part of this address. Reload to see it.".into(),
        InTheWay::Covers(Overlap { name, shown, ours, .. })
        | InTheWay::Inside(Overlap { name, shown, ours, .. }) => format!(
            "{ours} overlaps {name}, {shown}, a trusted proxy. An allowed address can't be a trusted \
             proxy's, or everyone behind the proxy could reach the Spoolman-compatible API."
        ),
    })
}

#[derive(Deserialize)]
struct AddingDevice {
    device: String,
}

/// Adds a tailnet device (ADR 0025): one entry for each of its addresses, named for it, which then
/// follow it as its addresses change. Refused like an entry typed in when one of them overlaps.
async fn add_device(
    admin: Admin,
    adding: Result<Json<AddingDevice>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(adding) = adding?;
    let mut tx = admin.begin().await?;
    let device: Option<(String, Vec<String>, bool)> = sqlx::query_as(
        "select d.name, array(select host(a) from unnest(d.addresses) a), \
         exists (select 1 from spoolman_addresses s where s.tailnet_device = d.id) \
         from tailnet_devices d where d.id = $1 and d.gone_since is null",
    )
    .bind(&adding.device)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((name, addresses, listed)) = device else {
        return Err(Failure::NotFound(
            "That device is not on the tailnet now. Reload to see the devices there are.".into(),
        ));
    };
    if listed {
        return Err(Failure::Conflict(format!("{name} is already listed.")));
    }
    let added: Result<Vec<Address>, sqlx::Error> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "insert into spoolman_addresses (id, network, name, tailnet_device) \
         select gen_random_uuid(), network(a::inet), $2, $3 from unnest($1::text[]) a \
         returning id, {SHOWN} as network, name, created_at, last_request_at, tailnet_device"
    )))
    .bind(&addresses)
    .bind(&name)
    .bind(&adding.device)
    .fetch_all(&mut *tx)
    .await;
    match added {
        Ok(added) => {
            admin.commit(tx).await?;
            Ok((StatusCode::CREATED, Json(json!({ "addresses": added }))).into_response())
        }
        Err(error) => {
            tx.rollback().await?;
            let networks: Vec<&str> = addresses.iter().map(String::as_str).collect();
            Err(network::refused(&admin.pool, error, &REFUSALS, &networks).await)
        }
    }
}

async fn remove(admin: Admin, Path(id): Path<Uuid>) -> Result<Response, Failure> {
    let mut tx = admin.begin().await?;
    let removed = sqlx::query("delete from spoolman_addresses where id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    admin.commit(tx).await?;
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
            Failure::NetworkOverlap { message, .. } => message,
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
            said(overlapping(InTheWay::Covers(found(true)))),
            "10.1.2.3 is already covered by Lab's entry, 10.0.0.0/8."
        );
        assert!(matches!(
            overlapping(InTheWay::Inside(found(false))),
            Failure::NetworkOverlap {
                code: OverlapCode::SpoolmanAddressOverlap,
                overlap: Some(Overlap { covers: false, .. }),
                ..
            }
        ));
    }

    #[test]
    fn an_overlap_whose_entry_was_removed_meanwhile_is_still_a_conflict() {
        assert!(matches!(
            overlapping(InTheWay::Gone),
            Failure::NetworkOverlap {
                code: OverlapCode::SpoolmanAddressOverlap,
                overlap: None,
                ..
            }
        ));
        assert!(matches!(
            proxy_in_the_way(InTheWay::Gone),
            Failure::NetworkOverlap {
                code: OverlapCode::TrustedProxyOverlap,
                overlap: None,
                ..
            }
        ));
    }

    #[test]
    fn an_overlap_with_a_trusted_proxy_names_it() {
        let found = Overlap {
            name: "Caddy on the NAS".into(),
            shown: "192.168.1.5".into(),
            covers: false,
            ours: "192.168.1.0/24".into(),
        };
        let Failure::NetworkOverlap { code, overlap, .. } =
            proxy_in_the_way(InTheWay::Inside(found.clone()))
        else {
            panic!("not a network overlap");
        };
        assert_eq!(code, OverlapCode::TrustedProxyOverlap);
        assert_eq!(overlap, Some(found));
    }
}
