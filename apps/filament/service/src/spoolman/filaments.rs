//! Filaments and vendors in Spoolman's shape (ADR 0014), read only. A filament is the values a
//! spool shows and a vendor is a brand, each numbered by [`super::numbers`] the first time it is
//! shown. The lists hold what the spools that are not removed show, used-up spools' too; a
//! number still reads after no spool shows it. Creating, changing or deleting either is refused:
//! they change with the spools in Prism3D.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use sea_query::{Expr, ExprTrait, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgPool};

use super::Admitted;
use super::feed;
use super::feed::Upgrade;
use super::feed::Watched;
use super::message;
use super::numbers;
use super::shape;
use super::spools::number_in;
use crate::AppState;
use crate::Failure;
use crate::public_api::spool_reads;
use axum::Extension;

/// The filament each of `keys` shows, numbered, with its vendor, in order; `None` where a number
/// could not be found.
pub async fn shaped(pool: &PgPool, keys: &[Value]) -> Result<Vec<Option<Value>>, sqlx::Error> {
    let brands: Vec<String> = keys
        .iter()
        .filter_map(|key| key["brand"].as_str().map(str::to_string))
        .collect();
    let mut filaments = numbers::filaments(pool, keys).await?.into_iter();
    let mut vendors = numbers::vendors(pool, &brands).await?.into_iter();
    // The numbers come in the order asked for: one filament for each key, and one vendor for each
    // key with a brand.
    Ok(keys
        .iter()
        .map(|key| {
            let number = filaments.next().flatten();
            let vendor = key["brand"]
                .is_string()
                .then(|| vendors.next().flatten())
                .flatten();
            Some(shape::filament(key, number?, vendor))
        })
        .collect())
}

/// Every filament the spools that are not removed or on order show, each once, by number.
async fn shown(pool: &PgPool) -> Result<Vec<Value>, sqlx::Error> {
    let (sql, args) = Query::select()
        .column("code")
        .from("spools")
        .and_where(Expr::col("removed_at").is_null())
        .and_where(Expr::col("on_order").not())
        .order_by("number", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let codes: Vec<String> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    let mut keys: Vec<Value> = Vec::new();
    for key in spool_reads::read(pool, &codes)
        .await?
        .iter()
        .filter_map(shape::filament_key)
    {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let mut filaments: Vec<Value> = shaped(pool, &keys).await?.into_iter().flatten().collect();
    filaments.sort_by_key(|filament| filament["id"].as_i64());
    Ok(filaments)
}

/// The vendors of `filaments`, each once, by number.
fn vendors_of(filaments: &[Value]) -> Vec<Value> {
    let mut vendors: Vec<Value> = Vec::new();
    for vendor in filaments
        .iter()
        .filter_map(|filament| filament.get("vendor"))
    {
        if !vendors.iter().any(|kept| kept["id"] == vendor["id"]) {
            vendors.push(vendor.clone());
        }
    }
    vendors.sort_by_key(|vendor| vendor["id"].as_i64());
    vendors
}

/// A list with its count in `x-total-count`, as Spoolman answers one.
fn counted(items: Vec<Value>) -> Response {
    let count = HeaderValue::from(items.len());
    let mut answer = Json(Value::Array(items)).into_response();
    answer.headers_mut().insert("x-total-count", count);
    answer
}

/// The filaments. Asked to upgrade, the path is the websocket for filaments first shown.
pub async fn list(
    State(state): State<AppState>,
    Extension(admitted): Extension<Admitted>,
    Upgrade(upgrade): Upgrade,
) -> Result<Response, Failure> {
    if let Some(upgrade) = upgrade {
        return Ok(feed::watch(state, admitted, upgrade, Watched::Filaments).await);
    }
    Ok(counted(shown(&state.pool).await?))
}

/// The vendors. Asked to upgrade, the path is the websocket for vendors first shown.
pub async fn vendors(
    State(state): State<AppState>,
    Extension(admitted): Extension<Admitted>,
    Upgrade(upgrade): Upgrade,
) -> Result<Response, Failure> {
    if let Some(upgrade) = upgrade {
        return Ok(feed::watch(state, admitted, upgrade, Watched::Vendors).await);
    }
    Ok(counted(vendors_of(&shown(&state.pool).await?)))
}

/// One filament by its number. Asked to upgrade, its websocket, which never sends an event.
pub async fn one(
    State(state): State<AppState>,
    Extension(admitted): Extension<Admitted>,
    Upgrade(upgrade): Upgrade,
    Path(id): Path<String>,
) -> Result<Response, Failure> {
    let number = match number_in(&id, "filament_id") {
        Ok(number) => number,
        Err(refused) => return Ok(refused),
    };
    if let Some(upgrade) = upgrade {
        return Ok(feed::watch(state, admitted, upgrade, Watched::Quiet).await);
    }
    Ok(match filament(&state.pool, number).await? {
        Some(filament) => Json(filament).into_response(),
        None => message(
            StatusCode::NOT_FOUND,
            &format!("No filament with ID {number} found."),
        ),
    })
}

/// The filament numbered `number`, shaped, if one was ever given it.
pub async fn filament(pool: &PgPool, number: i64) -> Result<Option<Value>, sqlx::Error> {
    let Some((numbered, key)) = numbers::filament(pool, number).await? else {
        return Ok(None);
    };
    let vendor = match key["brand"].as_str() {
        Some(brand) => numbers::vendors(pool, &[brand.to_string()])
            .await?
            .pop()
            .flatten(),
        None => None,
    };
    Ok(Some(shape::filament(&key, numbered, vendor)))
}

/// One vendor by its number. Asked to upgrade, its websocket, which never sends an event.
pub async fn vendor(
    State(state): State<AppState>,
    Extension(admitted): Extension<Admitted>,
    Upgrade(upgrade): Upgrade,
    Path(id): Path<String>,
) -> Result<Response, Failure> {
    let number = match number_in(&id, "vendor_id") {
        Ok(number) => number,
        Err(refused) => return Ok(refused),
    };
    if let Some(upgrade) = upgrade {
        return Ok(feed::watch(state, admitted, upgrade, Watched::Quiet).await);
    }
    Ok(match numbers::vendor(&state.pool, number).await? {
        Some((numbered, brand)) => Json(shape::vendor(&brand, numbered)).into_response(),
        None => message(
            StatusCode::NOT_FOUND,
            &format!("No vendor with ID {number} found."),
        ),
    })
}

/// Adding or changing a filament, which Prism3D refuses.
pub async fn kept_filament() -> Response {
    message(
        StatusCode::BAD_REQUEST,
        "Prism3D's filaments are its spools' values, so they are changed on the spools in Prism3D.",
    )
}

/// Deleting a filament, which Prism3D refuses as Spoolman refuses one it can't delete.
pub async fn kept_filament_number() -> Response {
    let mut refused = kept_filament().await;
    *refused.status_mut() = StatusCode::FORBIDDEN;
    refused
}

/// Adding, changing or deleting a vendor, which Prism3D refuses.
pub async fn kept_vendor() -> Response {
    message(
        StatusCode::BAD_REQUEST,
        "Prism3D's vendors are its spools' brands, so they are changed on the spools in Prism3D.",
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn each_vendor_is_listed_once_by_number() {
        let filaments = [
            json!({ "id": 4, "vendor": { "id": 2, "name": "Prusament" } }),
            json!({ "id": 5 }),
            json!({ "id": 6, "vendor": { "id": 1, "name": "Bambu Lab" } }),
            json!({ "id": 7, "vendor": { "id": 2, "name": "Prusament" } }),
        ];
        let vendors = vendors_of(&filaments);
        assert_eq!(
            vendors,
            [
                json!({ "id": 1, "name": "Bambu Lab" }),
                json!({ "id": 2, "name": "Prusament" })
            ]
        );
    }

    #[tokio::test]
    async fn a_list_carries_its_count() {
        let answer = counted(vec![json!({ "id": 1 }), json!({ "id": 2 })]);
        assert_eq!(answer.headers()["x-total-count"], "2");
    }

    #[tokio::test]
    async fn every_change_to_a_filament_or_a_vendor_is_refused() {
        assert_eq!(kept_filament().await.status(), StatusCode::BAD_REQUEST);
        assert_eq!(kept_filament_number().await.status(), StatusCode::FORBIDDEN);
        assert_eq!(kept_vendor().await.status(), StatusCode::BAD_REQUEST);
    }
}
