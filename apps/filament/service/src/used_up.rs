//! The Used up list (#123 step 5.3): spools used up or archived, the most recent first. They keep
//! their code and history; "Not used up after all" puts one back.

use crate::database::{Pool, query_pool};
use axum::Json;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::response::Response;
use chrono::DateTime;
use chrono::Utc;
use sea_query::{Expr, ExprTrait, Order, Query};
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details::Stored;
use crate::details::entry;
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

async fn rows(pool: &Pool, can_edit: bool) -> sqlx::Result<Vec<Row>> {
    let private = |value: Expr| Expr::case(Expr::val(can_edit), value).finally(Expr::null());
    query_pool!(
        pool,
        Query::select()
            .columns(["id", "code", "archived_at"])
            .expr_as(
                crate::database::expressions::stored_spool(pool.engine()),
                "details"
            )
            .expr_as(
                Expr::col("remaining_weight_grams").cast_as("float8"),
                "remaining_grams",
            )
            .expr_as(
                Expr::col("starting_weight_grams").cast_as("float8"),
                "starting_grams",
            )
            .expr_as(private(Expr::col("price").cast_as("float8")), "price")
            .expr_as(private(Expr::col("currency")), "currency")
            .expr_as(private(Expr::col("archive_reason")), "reason")
            .expr_as(private(Expr::col("seller")), "seller")
            .expr_as(private(Expr::col("order_number")), "order_number")
            .from_as("spools", "s")
            .and_where(Expr::col("archived_at").is_not_null())
            .and_where(Expr::col("removed_at").is_null())
            .order_by("archived_at", Order::Desc)
            .order_by("number", Order::Desc),
        query_as_with,
        fetch_all
    )
}

pub async fn list(
    State(state): State<AppState>,
    axum::Extension(access): axum::Extension<crate::access::Inventory>,
) -> Result<Response, Failure> {
    let rows = rows(&state.pool, access.can_edit).await?;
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
