//! Adding and deleting a spool through the Spoolman-compatible API (ADR 0014), each through the
//! public filament API's own operation. A spool is added as one more like a spool that shows the
//! filament asked for: linked to its catalog color, keeping its edited values, or, for a custom
//! filament, starting from its values. So the new spool shows the same filament.

use axum::body::Bytes;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use filament::details::Edits;
use filament::details::SizeKey;
use filament::place::Destination;
use filament::spool::BoughtAs;
use filament::spool::Custom;
use filament::spool::NewSpools;
use filament::spool::Start;
use filament::spool_code::SpoolCode;
use sea_query::{BinOper, Expr, ExprTrait, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde_json::Value;
use serde_json::json;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use super::about::place_named;
use super::form::Fields;
use super::form::answered;
use super::form::decimal;
use super::form::flag_at;
use super::form::grams_at;
use super::form::object;
use super::form::refused_key;
use super::form::required_number;
use super::form::text_at;
use super::message;
use super::numbers;
use super::shape;
use super::spools::number;
use super::usage::shown;
use crate::AppState;
use crate::Failure;
use crate::deleting;
use crate::finishing;
use crate::public_api::spool_reads;
use crate::public_api::spool_reads::Read;
use crate::spools;

/// Why `first_used`, `last_used` and `extra` are not taken.
pub const SET_BY_PRISM3D: &str =
    "Prism3D sets first_used and last_used from usage, and keeps no extra fields.";

/// Why a price is not taken for a filament whose spool has no currency to keep it in.
const NO_CURRENCY: &str = "Prism3D keeps a price with its currency, and the spool this filament \
                           is shown from has none. Add the price in Prism3D.";

/// What a client asks a new spool to be.
#[derive(Debug, Default, PartialEq)]
struct Asked {
    filament: i64,
    initial: Option<f64>,
    empty: Option<f64>,
    remaining: Option<f64>,
    used: Option<f64>,
    price: Option<f64>,
    location: Option<String>,
    lot: Option<String>,
    comment: Option<String>,
    archived: bool,
}

fn asked(fields: &Fields) -> Result<Asked, Response> {
    for (name, same) in [
        ("first_used", Value::Null),
        ("last_used", Value::Null),
        ("extra", json!({})),
    ] {
        refused_key(fields, name, &same, SET_BY_PRISM3D)?;
    }
    let asked = Asked {
        filament: required_number(fields, "filament_id")?,
        initial: grams_at(fields, "initial_weight")?,
        empty: grams_at(fields, "spool_weight")?,
        remaining: grams_at(fields, "remaining_weight")?,
        used: grams_at(fields, "used_weight")?,
        price: grams_at(fields, "price")?,
        location: text_at(fields, "location", 64)?.flatten(),
        lot: text_at(fields, "lot_nr", 64)?.flatten(),
        comment: text_at(fields, "comment", 1024)?.flatten(),
        archived: flag_at(fields, "archived")?.unwrap_or(false),
    };
    if asked.remaining.is_some() && asked.used.is_some() {
        return Err(either());
    }
    Ok(asked)
}

/// Spoolman's answer to both a remaining and a used weight.
pub fn either() -> Response {
    message(
        StatusCode::BAD_REQUEST,
        "Only specify either remaining_weight or used_weight.",
    )
}

/// The spool the filament `number` is shown from, with the values that make it: one in use
/// first, then the newest. `None` when no spool shows it.
async fn shown_from(pool: &PgPool, number: i64) -> Result<Option<(Value, Read)>, sqlx::Error> {
    let Some((_, key)) = numbers::filament(pool, number).await? else {
        return Ok(None);
    };
    let (sql, args) = Query::select()
        .column("code")
        .from("spools")
        .and_where(Expr::col("catalog_id").cast_as("text").binary(
            BinOper::Custom("IS NOT DISTINCT FROM"),
            key["color_id"].as_str(),
        ))
        .and_where(Expr::col("on_order").not())
        .order_by_expr(Expr::col("removed_at").is_not_null(), Order::Asc)
        .order_by_expr(Expr::col("archived_at").is_not_null(), Order::Asc)
        .order_by("number", Order::Desc)
        .build_sqlx(PostgresQueryBuilder);
    let codes: Vec<String> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    let reads = spool_reads::read(pool, &codes).await?;
    let like = reads
        .into_iter()
        .find(|read| shape::filament_key(read).as_ref() == Some(&key));
    Ok(like.map(|like| (key, like)))
}

/// The new spool, one more like `like`, which shows the filament `key`.
fn new_spool(asked: &Asked, key: &Value, like: &Read) -> Result<NewSpools, Response> {
    let row = &like.row;
    let starting = asked
        .initial
        .or_else(|| key["weight"].as_f64())
        .unwrap_or(row.starting_grams);
    let remaining = asked
        .remaining
        .or_else(|| asked.used.map(|used| (starting - used).max(0.0)));
    let currency = match (asked.price, &row.currency) {
        (None, _) => None,
        (Some(_), Some(currency)) => Some(currency.clone()),
        (Some(_), None) => {
            return Err(message(StatusCode::BAD_REQUEST, NO_CURRENCY));
        }
    };
    let bought_as: BoughtAs =
        serde_json::from_value(json!(row.bought_as)).unwrap_or(BoughtAs::Spool);
    let color_id = row
        .color_id
        .as_deref()
        .and_then(|id| Uuid::parse_str(id).ok());
    let code = SpoolCode::from(row.code.as_str());
    let (custom, like, size) = match color_id {
        Some(_) => (None, Some(code), None),
        None => {
            let custom = Custom {
                from: Some(Start::Spool(code)),
                values: Edits::new(),
            };
            let size = SizeKey {
                weight: starting,
                diameter: key["diameter"].as_f64().unwrap_or_default(),
                refill: bought_as == BoughtAs::Refill,
            };
            (Some(custom), None, Some(size))
        }
    };
    Ok(NewSpools {
        color_id,
        custom,
        to_choose: None,
        on_order: false,
        like,
        count: 1,
        starting_weight_grams: decimal(starting)?,
        bought_as,
        empty_spool_weight_grams: asked.empty.map(decimal).transpose()?,
        place: None,
        position: None,
        price: asked.price.map(decimal).transpose()?,
        currency,
        seller: None,
        order_number: None,
        bought_on: None,
        lot: asked.lot.clone(),
        nfc_tag: None,
        rfid_tag: None,
        remaining_weight_grams: remaining.map(decimal).transpose()?,
        size,
        notes: asked.comment.clone(),
    })
}

/// Adds a spool of a filament this API shows, and answers it.
pub async fn add(State(state): State<AppState>, body: Bytes) -> Result<Response, Failure> {
    let asked = match object(&body).and_then(|fields| asked(&fields)) {
        Ok(asked) => asked,
        Err(refused) => return Ok(refused),
    };
    let Some((key, like)) = shown_from(&state.pool, asked.filament).await? else {
        let said = format!("No filament with ID {} found.", asked.filament);
        return Ok(message(StatusCode::BAD_REQUEST, &said));
    };
    let place = match place_named(&state, asked.location.as_deref()).await? {
        Ok(place) => place,
        Err(refused) => return Ok(refused),
    };
    let new = match new_spool(&asked, &key, &like) {
        Ok(new) => new,
        Err(refused) => return Ok(refused),
    };
    let destination = place.map(|code| Destination {
        place: Some(code),
        column: None,
        row: None,
        position: None,
    });
    let added = match spools::add_spools(&state, new, destination.as_ref()).await {
        Ok(added) => added,
        Err(failure) => return answered(failure),
    };
    let Some(added) = added.first() else {
        return Ok(message(StatusCode::BAD_REQUEST, "No spool was added."));
    };
    if asked.archived
        && let Err(failure) = finishing::mark_used_up(&state, &added.code).await
    {
        return answered(failure);
    }
    let (sql, args) = Query::select()
        .column("number")
        .from("spools")
        .and_where(Expr::col("id").eq(added.id))
        .build_sqlx(PostgresQueryBuilder);
    let number: i64 = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&state.pool)
        .await?;
    shown(&state, number).await
}

/// Deletes a spool added by mistake. One with prints or drying recorded is kept: Spoolman has no
/// way to name the replacement they would move to.
pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, Failure> {
    let number = match number(&id) {
        Ok(number) => number,
        Err(refused) => return Ok(refused),
    };
    let (sql, args) = Query::select()
        .column("code")
        .from("spools")
        .and_where(Expr::col("number").eq(number))
        .build_sqlx(PostgresQueryBuilder);
    let code: Option<String> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&state.pool)
        .await?;
    let Some(code) = code else {
        let said = format!("No spool with ID {number} found.");
        return Ok(message(StatusCode::NOT_FOUND, &said));
    };
    match deleting::delete_spool(&state, &code, None, true).await {
        Ok(()) => Ok(message(StatusCode::OK, "Success!")),
        Err(Failure::Conflict(_)) => Ok(message(
            StatusCode::CONFLICT,
            "Prints or drying are recorded for this spool, so it is kept. Mark it used up instead.",
        )),
        Err(failure) => answered(failure),
    }
}

#[cfg(test)]
mod tests;
