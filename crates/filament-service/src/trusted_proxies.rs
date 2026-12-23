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
use axum::routing::post;
use chrono::DateTime;
use chrono::Utc;
use serde::Deserialize;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::access::Admin;
use crate::caller_address;
use crate::network;
use crate::network::InTheWay;
use crate::network::Overlap;
use crate::network::OverlapCode;
use crate::network::Refusal;
use crate::network::SHOWN;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/trusted-proxies", get(list).post(add))
        .route(
            "/api/filament/trusted-proxies/tailscale-serve",
            post(tailscale_serve),
        )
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

/// The trusted proxies, oldest first and those added together (such as Tailscale serve's) by
/// address, and the address this request reached the bundled proxy from, so a proxy in front of it
/// can be recognized and trusted.
async fn list(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, Failure> {
    let proxies: Vec<Proxy> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "select id, {SHOWN} as network, name, created_at, last_forwarded_at \
         from trusted_proxies order by created_at, network, id"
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
    admin: Admin,
    adding: Result<Json<Adding>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(adding) = adding?;
    let checked = network::checked(&adding.network, &adding.name)?;
    network::add::<Proxy>(
        admin,
        "trusted_proxies",
        "last_forwarded_at",
        checked,
        &[
            Refusal {
                constraint: "trusted_proxies_no_overlap",
                table: "trusted_proxies",
                says: another_proxy,
            },
            Refusal {
                constraint: "trusted_proxies_apart",
                table: "spoolman_addresses",
                says: allowed_address,
            },
        ],
    )
    .await
}

/// Why a proxy overlapping another was refused.
fn another_proxy(found: InTheWay) -> Failure {
    found.conflict(OverlapCode::TrustedProxyOverlap, |found| match found {
        InTheWay::Gone => {
            "Another trusted proxy covers part of this address. Reload to see it.".into()
        }
        InTheWay::Covers(Overlap {
            name, shown, ours, ..
        }) => format!("{ours} is already trusted as {name}, {shown}."),
        InTheWay::Inside(Overlap {
            name, shown, ours, ..
        }) => format!(
            "{ours} covers {name}, {shown}, which is already trusted. Remove that proxy first, \
             or add a narrower range."
        ),
    })
}

/// Why a proxy overlapping an address the Spoolman allowlist admits was refused.
fn allowed_address(found: InTheWay) -> Failure {
    found.conflict(OverlapCode::SpoolmanAddressOverlap, |found| match found {
        InTheWay::Gone => {
            "A Spoolman allowlist entry covers part of this address. Reload to see it.".into()
        }
        InTheWay::Covers(Overlap { name, shown, ours, .. })
        | InTheWay::Inside(Overlap { name, shown, ours, .. }) => format!(
            "{ours} overlaps {name}, {shown}, on the Spoolman allowlist. A trusted proxy can't overlap \
             an allowed address. Add only your proxy's address."
        ),
    })
}

/// Where `tailscale serve` connects from when it runs in the bundled proxy's network, as in
/// Prism3D's Tailscale container, and the name its entries are given.
const TAILSCALE_SERVE: [&str; 2] = ["127.0.0.1", "::1"];
const TAILSCALE_SERVE_NAME: &str = "Tailscale serve";

/// Trusts `tailscale serve` (ADR 0025): both loopback addresses, together or neither. One already
/// trusted, by itself or within a range, is left as it is. Answers the proxies added.
async fn tailscale_serve(admin: Admin) -> Result<Response, Failure> {
    let mut tx = admin.begin().await?;
    // One statement, so an allowlist entry that refuses either address leaves both out.
    let added: Result<Vec<Proxy>, sqlx::Error> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "insert into trusted_proxies (id, network, name) \
         select gen_random_uuid(), network(address::inet), $2 \
         from unnest($1::text[]) with ordinality as serve(address, place) order by place \
         on conflict do nothing \
         returning id, {SHOWN} as network, name, created_at, last_forwarded_at"
    )))
    .bind(TAILSCALE_SERVE)
    .bind(TAILSCALE_SERVE_NAME)
    .fetch_all(&mut *tx)
    .await;
    match added {
        Ok(mut added) => {
            tx.commit().await?;
            // Postgres need not return the rows in the order it inserted them.
            added.sort_by_key(|proxy| proxy.network.contains(':'));
            Ok((StatusCode::CREATED, Json(json!({ "proxies": added }))).into_response())
        }
        Err(error) if network::refused_by(&error) == Some("trusted_proxies_apart") => {
            tx.rollback().await?;
            let found =
                network::overlap(&admin.pool, "spoolman_addresses", &TAILSCALE_SERVE).await?;
            Err(allowed_address(found.into()))
        }
        Err(error) => Err(error.into()),
    }
}

async fn remove(admin: Admin, Path(id): Path<Uuid>) -> Result<Response, Failure> {
    let mut tx = admin.begin().await?;
    let removed = sqlx::query("delete from trusted_proxies where id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;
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
            Failure::NetworkOverlap { message, .. } => message,
            _ => panic!("not a conflict"),
        }
    }

    fn found(covers: bool) -> InTheWay {
        InTheWay::from(Some(Overlap {
            name: "Voron 2.4 · Moonraker".into(),
            shown: "192.168.1.42".into(),
            covers,
            ours: "192.168.1.0/24".into(),
        }))
    }

    #[test]
    fn an_overlap_names_the_entry_in_the_way() {
        assert_eq!(
            said(another_proxy(found(true))),
            "192.168.1.0/24 is already trusted as Voron 2.4 · Moonraker, 192.168.1.42."
        );
        assert!(matches!(
            another_proxy(found(false)),
            Failure::NetworkOverlap {
                code: OverlapCode::TrustedProxyOverlap,
                overlap: Some(Overlap { covers: false, .. }),
                ..
            }
        ));
        let Failure::NetworkOverlap { code, overlap, .. } = allowed_address(found(false)) else {
            panic!("not a network overlap");
        };
        assert_eq!(code, OverlapCode::SpoolmanAddressOverlap);
        assert_eq!(
            overlap,
            Some(Overlap {
                name: "Voron 2.4 · Moonraker".into(),
                shown: "192.168.1.42".into(),
                covers: false,
                ours: "192.168.1.0/24".into(),
            })
        );
    }

    #[test]
    fn an_overlap_whose_entry_was_removed_meanwhile_is_still_a_conflict() {
        assert!(matches!(
            another_proxy(InTheWay::Gone),
            Failure::NetworkOverlap {
                code: OverlapCode::TrustedProxyOverlap,
                overlap: None,
                ..
            }
        ));
        assert!(matches!(
            allowed_address(InTheWay::Gone),
            Failure::NetworkOverlap {
                code: OverlapCode::SpoolmanAddressOverlap,
                overlap: None,
                ..
            }
        ));
    }
}
