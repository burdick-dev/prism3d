//! Listing spools and reading one in Spoolman's shape (ADR 0014): the calls Moonraker and
//! OctoPrint-Spoolman make to find a spool. They read the public API's spools, number each
//! spool's filament and vendor, and answer as `api/spoolman/spoolman.yaml` describes.

use std::collections::HashMap;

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
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::message;
use super::numbers;
use super::shape;
use super::shape::Used;
use crate::AppState;
use crate::Failure;
use crate::public_api::spool_reads;
use crate::public_api::spool_reads::Read;

/// A request Spoolman would refuse as invalid, in its validation error's shape.
pub fn invalid(location: &str, name: &str, kind: &str, said: &str, input: &str) -> Response {
    let detail = json!([{ "loc": [location, name], "msg": said, "type": kind, "input": input }]);
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "detail": detail })),
    )
        .into_response()
}

/// A query flag as Spoolman reads one: `true`, `True`, `1`, `yes`, `on` and the like.
fn flag(text: &str) -> Option<bool> {
    match text.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" | "t" | "y" => Some(true),
        "false" | "0" | "no" | "off" | "f" | "n" => Some(false),
        _ => None,
    }
}

/// Spools that are not removed, oldest first; used-up ones only with `allow_archived`.
pub async fn list(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, Failure> {
    let archived = match query
        .get("allow_archived")
        .map(|given| (given, flag(given)))
    {
        None => false,
        Some((_, Some(archived))) => archived,
        Some((given, None)) => {
            let said = "Input should be a valid boolean, unable to interpret input";
            return Ok(invalid(
                "query",
                "allow_archived",
                "bool_parsing",
                said,
                given,
            ));
        }
    };
    let codes: Vec<String> = sqlx::query_scalar(
        "select code from spools where removed_at is null and ($1 or archived_at is null) \
         order by number",
    )
    .bind(archived)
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

/// One spool by its number, used up or removed too.
pub async fn one(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, Failure> {
    let Ok(number) = id.parse::<i64>() else {
        let said = "Input should be a valid integer, unable to parse string as an integer";
        return Ok(invalid("path", "spool_id", "int_parsing", said, &id));
    };
    let missing = || {
        message(
            StatusCode::NOT_FOUND,
            &format!("No spool with ID {number} found."),
        )
    };
    let code: Option<String> = sqlx::query_scalar("select code from spools where number = $1")
        .bind(number)
        .fetch_optional(&state.pool)
        .await?;
    let Some(code) = code else {
        return Ok(missing());
    };
    let reads = spool_reads::read(&state.pool, &[code]).await?;
    match shaped(&state.pool, &reads).await?.pop().flatten() {
        Some(spool) => Ok(Json(spool).into_response()),
        None if reads.is_empty() => Ok(missing()),
        None if reads[0].row.details.0.shown().is_none() => Ok(message(
            StatusCode::NOT_FOUND,
            &format!(
                "Spool {number} has no filament values, so it can't be shown as a Spoolman \
                 spool. Choose its color or enter its values in Prism3D."
            ),
        )),
        None => Ok(message(
            StatusCode::NOT_FOUND,
            &format!(
                "Spool {number}'s diameter or density is not known, so it can't be shown as a \
                 Spoolman spool. Add them to the spool in Prism3D."
            ),
        )),
    }
}

/// Each spool in Spoolman's shape, in order, or `None` for one whose diameter or density is not
/// known and positive: Spoolman's clients need both.
pub async fn shaped(pool: &PgPool, reads: &[Read]) -> Result<Vec<Option<Value>>, sqlx::Error> {
    let keys: Vec<Option<Value>> = reads.iter().map(shape::filament_key).collect();
    let known: Vec<Value> = keys.iter().flatten().cloned().collect();
    let brands: Vec<String> = known
        .iter()
        .filter_map(|key| key["brand"].as_str().map(str::to_string))
        .collect();
    let mut filaments = numbers::filaments(pool, &known).await?.into_iter();
    let mut vendors = numbers::vendors(pool, &brands).await?.into_iter();
    let ids: Vec<Uuid> = reads.iter().map(|read| read.row.id).collect();
    let used = used(pool, &ids).await?;
    // The numbers come in the order asked for: one filament for each known key, and one vendor
    // for each of those with a brand.
    Ok(reads
        .iter()
        .zip(keys)
        .map(|(read, key)| {
            let key = key?;
            let number = filaments.next().flatten();
            let vendor = key["brand"]
                .is_string()
                .then(|| vendors.next().flatten())
                .flatten();
            let filament = shape::filament(&key, number?, vendor);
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
    let rows: Vec<UsedRow> = sqlx::query_as(
        "select spool_id, min(first_at) as first, max(last_at) as last from ( \
           select spool_id, coalesce(usage_at, created_at) as first_at, \
             coalesce(usage_at, created_at) as last_at \
           from spool_prints where spool_id = any($1) and taken > 0 \
           union all \
           select spool_id, created_at, updated_at from client_prints \
           where spool_id = any($1) and taken > 0 \
           union all \
           select spool_id, created_at, created_at from spool_events \
           where spool_id = any($1) and kind = 'usage_reported' \
         ) used group by spool_id",
    )
    .bind(ids)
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
