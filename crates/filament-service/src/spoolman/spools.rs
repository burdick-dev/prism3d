//! Listing spools and reading one in Spoolman's shape (ADR 0014): the calls Moonraker and
//! OctoPrint-Spoolman make to find a spool. They read the public API's spools, number each
//! spool's filament and vendor, and answer as `api/spoolman/spoolman.yaml` describes.

use std::collections::HashMap;

use axum::Extension;
use axum::Json;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use chrono::DateTime;
use chrono::Utc;
use sea_query::extension::postgres::PgFunc;
use sea_query::{Expr, ExprTrait, Func, Order, PostgresQueryBuilder, Query as SqlQuery, UnionType};
use sea_query_sqlx::SqlxBinder;
use serde_json::Value;
use serde_json::json;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use super::Admitted;
use super::feed;
use super::feed::Upgrade;
use super::feed::Watched;
use super::filaments;
use super::message;
use super::shape;
use super::shape::Used;
use crate::AppState;
use crate::Failure;
use crate::public_api::spool_reads;
use crate::public_api::spool_reads::Read;

/// A request Spoolman would refuse as invalid, in its validation error's shape: `loc` names where,
/// as `["path", "spool_id"]`, and `input` is what was sent there.
pub fn invalid(loc: Value, kind: &str, said: &str, input: Value) -> Response {
    let detail = json!([{ "loc": loc, "msg": said, "type": kind, "input": input }]);
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "detail": detail })),
    )
        .into_response()
}

/// A query flag as Spoolman reads one: `true`, `True`, `1`, `yes`, `on` and the like.
pub(super) fn flag(text: &str) -> Option<bool> {
    match text.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" | "t" | "y" => Some(true),
        "false" | "0" | "no" | "off" | "f" | "n" => Some(false),
        _ => None,
    }
}

/// Spools that are not removed, oldest first; used-up ones only with `allow_archived`. Asked to
/// upgrade, the path is the websocket for every spool's changes instead.
pub async fn list(
    State(state): State<AppState>,
    Extension(admitted): Extension<Admitted>,
    Upgrade(upgrade): Upgrade,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, Failure> {
    if let Some(upgrade) = upgrade {
        return Ok(feed::watch(state, admitted, upgrade, Watched::Every).await);
    }
    let archived = match query
        .get("allow_archived")
        .map(|given| (given, flag(given)))
    {
        None => false,
        Some((_, Some(archived))) => archived,
        Some((given, None)) => {
            let said = "Input should be a valid boolean, unable to interpret input";
            let loc = json!(["query", "allow_archived"]);
            return Ok(invalid(loc, "bool_parsing", said, json!(given)));
        }
    };
    let (sql, args) = SqlQuery::select()
        .column("code")
        .from("spools")
        .and_where(Expr::col("removed_at").is_null())
        .and_where(Expr::col("on_order").not())
        .and_where(Expr::val(archived).or(Expr::col("archived_at").is_null()))
        .order_by("number", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let codes: Vec<String> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(&state.pool)
        .await?;
    let reads = spool_reads::read(&state.pool, &codes).await?;
    let spools: Vec<Value> = shaped(&state.pool, &reads)
        .await?
        .into_iter()
        .flatten()
        .collect();
    let count = HeaderValue::from(spools.len());
    let mut answer = Json(Value::Array(spools)).into_response();
    answer.headers_mut().insert("x-total-count", count);
    Ok(answer)
}

/// The spool number a path names, or Spoolman's answer to one that is not a number.
pub fn number(id: &str) -> Result<i64, Response> {
    number_in(id, "spool_id")
}

/// The number the path parameter `name` holds, or Spoolman's answer to one that is not a number.
pub fn number_in(id: &str, name: &str) -> Result<i64, Response> {
    id.parse::<i64>().map_err(|_not_a_number| {
        let said = "Input should be a valid integer, unable to parse string as an integer";
        invalid(json!(["path", name]), "int_parsing", said, json!(id))
    })
}

/// A spool as Spoolman shows it, by its number, with its code; or the 404 that says why it is
/// not shown. A used-up or removed spool is shown too; a spool on order is not, until it is
/// received.
pub async fn found(
    pool: &PgPool,
    number: i64,
) -> Result<Result<(String, Value), Response>, sqlx::Error> {
    let not_found = |text: String| Err(message(StatusCode::NOT_FOUND, &text));
    let missing = || not_found(format!("No spool with ID {number} found."));
    let (sql, args) = SqlQuery::select()
        .column("code")
        .from("spools")
        .and_where(Expr::col("number").eq(number))
        .and_where(Expr::col("on_order").not())
        .build_sqlx(PostgresQueryBuilder);
    let code: Option<String> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await?;
    let Some(code) = code else {
        return Ok(missing());
    };
    let reads = spool_reads::read(pool, std::slice::from_ref(&code)).await?;
    Ok(match shaped(pool, &reads).await?.pop().flatten() {
        Some(spool) => Ok((code, spool)),
        None if reads.is_empty() => missing(),
        None if reads[0].row.details.0.shown().is_none() => not_found(format!(
            "Spool {number} has no filament values, so it can't be shown as a Spoolman spool. \
             Choose its color or enter its values in Prism3D."
        )),
        None => not_found(format!(
            "Spool {number}'s diameter or density is not known, so it can't be shown as a \
             Spoolman spool. Add them to the spool in Prism3D."
        )),
    })
}

/// The spool a path's `spool_id` names: its number, its code and how it is shown; or the answer
/// to an id that is not a number or a spool that is not shown.
pub async fn spool_at(
    pool: &PgPool,
    id: &str,
) -> Result<Result<(i64, String, Value), Response>, sqlx::Error> {
    let number = match number(id) {
        Ok(number) => number,
        Err(refused) => return Ok(Err(refused)),
    };
    Ok(found(pool, number)
        .await?
        .map(|(code, spool)| (number, code, spool)))
}

/// One spool by its number, used up or removed too. Asked to upgrade, the path is the websocket
/// for that spool's changes instead.
pub async fn one(
    State(state): State<AppState>,
    Extension(admitted): Extension<Admitted>,
    Upgrade(upgrade): Upgrade,
    Path(id): Path<String>,
) -> Result<Response, Failure> {
    let number = match number(&id) {
        Ok(number) => number,
        Err(refused) => return Ok(refused),
    };
    if let Some(upgrade) = upgrade {
        return Ok(feed::watch(state, admitted, upgrade, Watched::One(number)).await);
    }
    Ok(match found(&state.pool, number).await? {
        Ok((_, spool)) => Json(spool).into_response(),
        Err(not_found) => not_found,
    })
}

/// Each spool in Spoolman's shape, in order, or `None` for one whose diameter or density is not
/// known and positive: Spoolman's clients need both.
pub async fn shaped(pool: &PgPool, reads: &[Read]) -> Result<Vec<Option<Value>>, sqlx::Error> {
    let keys: Vec<Option<Value>> = reads.iter().map(shape::filament_key).collect();
    let known: Vec<Value> = keys.iter().flatten().cloned().collect();
    let mut filaments = filaments::shaped(pool, &known).await?.into_iter();
    let ids: Vec<Uuid> = reads.iter().map(|read| read.row.id).collect();
    let used = used(pool, &ids).await?;
    // One filament comes for each known key, in order.
    Ok(reads
        .iter()
        .zip(keys)
        .map(|(read, key)| {
            key?;
            let filament = filaments.next().flatten()?;
            let used = used.get(&read.row.id).copied().unwrap_or_default();
            Some(shape::spool(read, filament, used))
        })
        .collect())
}

#[derive(sqlx::FromRow)]
struct UsedRow {
    spool_id: Uuid,
    first: Option<DateTime<Utc>>,
    last: Option<DateTime<Utc>>,
}

/// When each spool first and last had filament taken off it: by a print the printer service
/// reported, a client's print, or a usage report.
async fn used(pool: &PgPool, ids: &[Uuid]) -> Result<HashMap<Uuid, Used>, sqlx::Error> {
    let spools = Expr::col("spool_id").eq(PgFunc::any(ids.to_vec()));
    let positive = Expr::col("taken").gt(Expr::Constant(0.into()));
    let used_at = Func::coalesce([Expr::col("usage_at"), Expr::col("created_at")]);
    let sources = SqlQuery::select()
        .column("spool_id")
        .expr_as(used_at.clone(), "first_at")
        .expr_as(used_at, "last_at")
        .from("spool_prints")
        .and_where(spools.clone())
        .and_where(positive.clone())
        .union(
            UnionType::All,
            SqlQuery::select()
                .columns(["spool_id", "created_at", "updated_at"])
                .from("client_prints")
                .and_where(spools.clone())
                .and_where(positive)
                .take(),
        )
        .union(
            UnionType::All,
            SqlQuery::select()
                .columns(["spool_id", "created_at", "created_at"])
                .from("spool_events")
                .and_where(spools)
                .and_where(Expr::col("kind").eq("usage_reported"))
                .take(),
        )
        .take();
    let (sql, args) = SqlQuery::select()
        .column("spool_id")
        .expr_as(Func::min(Expr::col("first_at")), "first")
        .expr_as(Func::max(Expr::col("last_at")), "last")
        .from_subquery(sources, "used")
        .group_by_columns(["spool_id"])
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<UsedRow> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            (
                row.spool_id,
                Used {
                    first: row.first,
                    last: row.last,
                },
            )
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::flag;

    #[test]
    fn a_flag_reads_as_spoolman_reads_one() {
        for yes in ["true", "True", "1", "yes", "on"] {
            assert_eq!(flag(yes), Some(true), "{yes}");
        }
        for no in ["false", "False", "0", "no", "off"] {
            assert_eq!(flag(no), Some(false), "{no}");
        }
        assert_eq!(flag("maybe"), None);
    }
}
