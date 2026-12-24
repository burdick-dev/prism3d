//! What a client does to a spool through the public API (ADR 0021): mark it used up, bring it
//! back into stock, add and take off its tags, move it and return it home. Each calls the same
//! change the app's routes do and answers the spool as the contract gives it.

use std::collections::HashMap;

use axum::Json;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use chrono::DateTime;
use chrono::Utc;
use filament::place::Destination;
use filament::spool_change::Weighing;
use filament::spool_code::SpoolCode;
use rust_decimal::Decimal;
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query as SqlQuery};
use sea_query_sqlx::SqlxBinder;
use serde_json::Value;
use serde_json::json;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use super::Params;
use super::caller::Caller;
use super::problem::FieldError;
use super::problem::Problem;
use super::spools::answered;
use super::units::grams;
use crate::AppState;
use crate::Failure;
use crate::finishing;
use crate::moving;
use crate::tags;

const SPOOLS: &str = "spools:write";
const PLACES: &str = "places:write";
const CONDITION: &str = "condition:write";

/// A JSON body, or the problem with it. Its values are read one by one, so each wrong one is named.
pub(super) fn body(form: Result<Json<Value>, JsonRejection>) -> Result<Value, Problem> {
    form.map(|Json(value)| value)
        .map_err(|rejection| Problem::invalid(vec![FieldError::body("", rejection.body_text())]))
}

/// Makes `change` to the spool `code`, which needs only `spools:write` and takes no body, and
/// answers the spool as it is afterwards.
pub(super) async fn plain(
    caller: &Caller,
    (state, code): (&AppState, &str),
    params: HashMap<String, String>,
    change: impl Future<Output = Result<(), Failure>>,
) -> Result<Response, Problem> {
    caller.needs(SPOOLS)?;
    let units = Params(params).only_units()?;
    change.await?;
    answered(state, code, units).await
}

pub async fn used_up(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, Problem> {
    let change = finishing::mark_used_up(&state, &code);
    plain(&caller, (&state, &code), params, change).await
}

/// Brings a used-up spool back. What is left is an observation, so it needs `condition:write` too.
pub async fn in_stock(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Query(params): Query<HashMap<String, String>>,
    form: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Problem> {
    caller.needs(SPOOLS)?;
    caller.needs(CONDITION)?;
    let units = Params(params).only_units()?;
    let form = body(form)?;
    let left = grams(form.get("remaining"), "/remaining")
        .map_err(|error| Problem::invalid(vec![error]))?;
    let remaining = Decimal::try_from(left)
        .map(|grams| grams.round_dp(3))
        .map_err(|_too_large| {
            Problem::invalid(vec![FieldError::body(
                "/remaining",
                "The weight is too large.",
            )])
        })?;
    let weighing = Weighing {
        scale_grams: None,
        remaining_grams: Some(remaining),
    };
    finishing::bring_back(&state, &code, &weighing).await?;
    answered(&state, &code, units).await
}

#[derive(Debug, sqlx::FromRow)]
struct Tag {
    id: Uuid,
    kind: String,
    value: String,
    added_at: DateTime<Utc>,
}

pub async fn add_tag(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    form: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Problem> {
    caller.needs(SPOOLS)?;
    let form = body(form)?;
    let mut errors = Vec::new();
    if form["kind"] != "nfc" {
        errors.push(FieldError::body(
            "/kind",
            "Only an NFC tag is added here. A printer links an RFID tag from its slot.",
        ));
    }
    let value = form["value"].as_str().map(str::trim).unwrap_or_default();
    if value.is_empty() || value.len() > 64 {
        errors.push(FieldError::body(
            "/value",
            "Send the tag's UID, up to 64 characters.",
        ));
    }
    if !errors.is_empty() {
        return Err(Problem::invalid(errors));
    }
    let id = tags::add_nfc(&state, &code, value).await?;
    let (sql, args) = SqlQuery::select()
        .columns(["id", "kind", "value"])
        .expr_as(Expr::col("created_at"), "added_at")
        .from("spool_tags")
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    let tag: Tag = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(&state.pool)
        .await?;
    let answer =
        json!({ "id": tag.id, "kind": tag.kind, "value": tag.value, "added_at": tag.added_at });
    Ok((StatusCode::CREATED, Json(answer)).into_response())
}

pub async fn remove_tag(
    caller: Caller,
    State(state): State<AppState>,
    Path((code, id)): Path<(SpoolCode, String)>,
) -> Result<Response, Problem> {
    caller.needs(SPOOLS)?;
    let id = Uuid::parse_str(&id)
        .map_err(|_not_an_id| Problem::not_found("This spool has no such tag."))?;
    tags::take_off(&state, &code, id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// A spot number at `pointer`: left out, or a whole number from 1.
fn spot(destination: &Value, name: &str, errors: &mut Vec<FieldError>) -> Option<i32> {
    let value = destination.get(name).filter(|value| !value.is_null())?;
    let number = value
        .as_i64()
        .filter(|number| *number >= 1)
        .and_then(|number| i32::try_from(number).ok());
    if number.is_none() {
        errors.push(FieldError::body(
            &format!("/place/{name}"),
            "A spot is a whole number from 1.",
        ));
    }
    number
}

/// Where a move asks the spool to go, or each thing wrong with it.
fn destination(form: &Value) -> Result<Destination, Problem> {
    let Some(place) = form.get("place") else {
        return Err(Problem::invalid(vec![FieldError::body(
            "/place",
            "Send the place, or null to take the spool out of every place.",
        )]));
    };
    if place.is_null() {
        return Ok(Destination::default());
    }
    let mut errors = Vec::new();
    let destination = place_of(place, &mut errors);
    if errors.is_empty() {
        Ok(destination)
    } else {
        Err(Problem::invalid(errors))
    }
}

/// The place a request's `place` names, and the spot in it; each thing wrong goes in `errors`.
pub(super) fn place_of(place: &Value, errors: &mut Vec<FieldError>) -> Destination {
    let code = place["code"].as_str().map(str::to_string);
    if code.is_none() {
        errors.push(FieldError::body("/place/code", "Send the place's code."));
    }
    Destination {
        place: code,
        column: spot(place, "column", errors),
        row: spot(place, "row", errors),
        position: spot(place, "position", errors),
    }
}

pub async fn move_spool(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Query(params): Query<HashMap<String, String>>,
    form: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Problem> {
    caller.needs(PLACES)?;
    let units = Params(params).only_units()?;
    let to = destination(&body(form)?)?;
    moving::move_spool(&state, &code, &to).await?;
    answered(&state, &code, units).await
}

pub async fn return_spool(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, Problem> {
    caller.needs(PLACES)?;
    let units = Params(params).only_units()?;
    moving::go_home(&state, &code).await?;
    answered(&state, &code, units).await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::destination;

    #[test]
    fn a_move_names_a_place_and_its_spot_or_null() {
        let to = destination(&json!({ "place": { "code": "R7K", "column": 2, "row": 1 } }));
        let to = to.map_err(|_| "refused").unwrap();
        assert_eq!(to.place.as_deref(), Some("R7K"));
        assert_eq!((to.column, to.row, to.position), (Some(2), Some(1), None));
        let out = destination(&json!({ "place": null }))
            .map_err(|_| "refused")
            .unwrap();
        assert_eq!(out.place, None);
        for wrong in [
            json!({}),
            json!({ "place": {} }),
            json!({ "place": { "code": "R7K", "row": 0 } }),
            json!({ "place": { "code": "R7K", "position": "2" } }),
        ] {
            assert!(destination(&wrong).is_err(), "{wrong}");
        }
    }
}
