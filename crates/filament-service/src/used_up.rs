//! The Used up list (#123 step 5.3): spools used up or archived, the most recent first. They keep
//! their code and history; "Not used up after all" puts one back.

use axum::Json;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::response::Response;
use chrono::DateTime;
use chrono::Utc;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details::Stored;
use crate::details::entry;
use crate::details::stored;
use crate::my_spools::ColorName;
use crate::my_spools::FilamentName;

#[derive(Debug, sqlx::FromRow)]
struct Row {
    id: Uuid,
    code: String,
    details: sqlx::types::Json<Stored>,
    remaining_grams: f64,
    starting_grams: f64,
    price: Option<f64>,
    currency: Option<String>,
    archived_at: DateTime<Utc>,
    reason: Option<String>,
    seller: Option<String>,
    order_number: Option<String>,
}

#[derive(Debug, Serialize)]
struct UsedUp {
    id: Uuid,
    code: String,
    color: Option<ColorName>,
    filament: Option<FilamentName>,
    remaining_grams: f64,
    starting_grams: f64,
    price: Option<f64>,
    currency: Option<String>,
    archived_at: DateTime<Utc>,
    /// Why a spool with filament left was archived; `None` when it was used up.
    reason: Option<String>,
    /// Where and in which order it was purchased, which My spools' search also looks in.
    seller: Option<String>,
    order_number: Option<String>,
}

pub async fn list(
    State(state): State<AppState>,
    axum::Extension(access): axum::Extension<crate::access::Inventory>,
) -> Result<Response, Failure> {
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "select s.id, s.code, ",
        stored!(),
        " as details, remaining_weight_grams::float8 as remaining_grams, \
         starting_weight_grams::float8 as starting_grams, case when $1 then price::float8 end as price, \
         case when $1 then currency end as currency, archived_at, case when $1 then archive_reason end as reason, \
         case when $1 then seller end as seller, case when $1 then order_number end as order_number \
         from spools s where archived_at is not null and removed_at is null \
         order by archived_at desc, number desc",
    ))
    .bind(access.can_edit)
    .fetch_all(&state.pool)
    .await?;
    let spools: Vec<UsedUp> = rows
        .into_iter()
        .map(|row| {
            let found = entry(&row.details);
            UsedUp {
                id: row.id,
                code: row.code,
                color: found.as_ref().map(|entry| ColorName::from(&entry.color)),
                filament: found
                    .as_ref()
                    .map(|entry| FilamentName::from(&entry.filament)),
                remaining_grams: row.remaining_grams,
                starting_grams: row.starting_grams,
                price: row.price,
                currency: row.currency,
                archived_at: row.archived_at,
                reason: row.reason,
                seller: row.seller,
                order_number: row.order_number,
            }
        })
        .collect();
    Ok(Json(json!({ "spools": spools })).into_response())
}
