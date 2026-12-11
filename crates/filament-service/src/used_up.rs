//! The Used up list (#123 step 5.3): spools used up or archived, the most recent first. They keep
//! their number and history; "Not used up after all" puts one back.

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
use crate::my_spools::ColourName;
use crate::my_spools::FilamentName;

#[derive(Debug, sqlx::FromRow)]
struct Row {
    id: Uuid,
    number: i64,
    colour_id: Option<String>,
    remaining_grams: f64,
    starting_grams: f64,
    price: Option<f64>,
    currency: Option<String>,
    archived_at: DateTime<Utc>,
    reason: Option<String>,
}

#[derive(Debug, Serialize)]
struct UsedUp {
    id: Uuid,
    number: i64,
    colour: Option<ColourName>,
    filament: Option<FilamentName>,
    remaining_grams: f64,
    starting_grams: f64,
    price: Option<f64>,
    currency: Option<String>,
    archived_at: DateTime<Utc>,
    /// Why a spool with filament left was archived; `None` when it was used up.
    reason: Option<String>,
}

pub async fn list(State(state): State<AppState>) -> Result<Response, Failure> {
    let rows: Vec<Row> = sqlx::query_as(
        "select id, number, catalog_id::text as colour_id, \
         remaining_weight_grams::float8 as remaining_grams, \
         starting_weight_grams::float8 as starting_grams, price::float8 as price, currency, \
         archived_at, archive_reason as reason \
         from spools where archived_at is not null order by archived_at desc, number desc",
    )
    .fetch_all(&state.pool)
    .await?;
    let spools: Vec<UsedUp> = rows
        .into_iter()
        .map(|row| {
            let found = row
                .colour_id
                .as_deref()
                .and_then(|id| state.catalogue.colour(id));
            UsedUp {
                id: row.id,
                number: row.number,
                colour: found.map(|(_, colour)| ColourName::from(colour)),
                filament: found.map(|(filament, _)| FilamentName::from(filament)),
                remaining_grams: row.remaining_grams,
                starting_grams: row.starting_grams,
                price: row.price,
                currency: row.currency,
                archived_at: row.archived_at,
                reason: row.reason,
            }
        })
        .collect();
    Ok(Json(json!({ "spools": spools })).into_response())
}
