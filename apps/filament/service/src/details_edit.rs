//! Edit details (#123, custom spools): a spool's own values beside the copied ones they replace,
//! and changing them. A changed value is the spool's own ("yours") and stays when the catalog
//! changes; clearing it goes back to the copied one. Each change goes into the spool's history.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::IntoResponse;
use axum::response::Response;
use filament::details::Details;
use filament::details::Edits;
use filament::details::hex_color;
use filament::spool_code::SpoolCode;
use sea_query::{Expr, ExprTrait, LockType, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details::Stored;
use crate::details::stored;
use crate::finishing::answer;
use crate::history::Change;
use crate::history::no_spool;
use crate::history::record;

/// A spool's values as Edit details shows them.
#[derive(Debug, Serialize)]
struct Values {
    /// Linked to no catalog color.
    custom: bool,
    /// What the spool shows: the copy with its own values in place.
    values: Details,
    /// The copied values, which a cleared value goes back to.
    copy: Details,
    /// The keys of its own values.
    yours: BTreeSet<String>,
}

fn no_copy() -> Failure {
    Failure::Conflict(
        "This spool has no values of its own until the catalog has its color again.".to_string(),
    )
}

pub async fn values(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
) -> Result<Response, Failure> {
    let (sql, args) = Query::select()
        .expr(Expr::cust(stored!()))
        .expr(Expr::col(("s", "catalog_id")).is_null())
        .from_as("spools", "s")
        .and_where(Expr::col(("s", "code")).eq(code.as_str()))
        .build_sqlx(PostgresQueryBuilder);
    let found: Option<(sqlx::types::Json<Stored>, bool)> =
        sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_optional(&state.pool)
            .await?;
    let (stored, custom) = found.ok_or_else(no_spool)?;
    let Stored { copy, edited, .. } = stored.0;
    let copy = copy.ok_or_else(no_copy)?;
    let (values, yours) = match copy.effective(&edited) {
        Ok(effective) => (effective.details, effective.yours),
        Err(error) => {
            tracing::error!(%error, "a spool's edited values do not fit its copy");
            (copy.clone(), BTreeSet::new())
        }
    };
    Ok(Json(Values {
        custom,
        values,
        copy,
        yours,
    })
    .into_response())
}

/// Add another like this: spool `code`'s own values, for new spools with `copy`. They are
/// checked against it, as Edit details checks them.
pub async fn kept(state: &AppState, code: &str, copy: &Details) -> Result<Edits, Failure> {
    let edits = edits_of(state, code).await?;
    copy.effective(&edits)
        .and_then(|effective| effective.details.checked())
        .map_err(Failure::Refused)?;
    Ok(edits)
}

/// Spool `code`'s own values, unchecked.
pub async fn edits_of(state: &AppState, code: &str) -> Result<Edits, Failure> {
    let (sql, args) = Query::select()
        .column("details_edited")
        .from("spools")
        .and_where(Expr::col("code").eq(code))
        .build_sqlx(PostgresQueryBuilder);
    let edits: Option<sqlx::types::Json<Edits>> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&state.pool)
        .await?;
    Ok(edits
        .ok_or_else(|| Failure::Refused("That spool is not there to copy.".to_string()))?
        .0)
}

/// `edits` with `changes` made: a value sets the spool's own, null clears it. A hex is written as
/// the catalog writes it.
fn changed(edits: &Edits, changes: &Edits) -> Result<Edits, Failure> {
    let mut after = edits.clone();
    for (key, value) in changes {
        match (key.as_str(), value) {
            (_, Value::Null) => {
                after.remove(key);
            }
            ("color.hex", Value::String(hex)) => {
                let hex = hex_color(hex).map_err(Failure::Refused)?;
                after.insert(key.clone(), Value::String(hex));
            }
            _ => {
                after.insert(key.clone(), value.clone());
            }
        }
    }
    Ok(after)
}

/// Changes the spool's own values: a map of keys, such as `filament.bed` or
/// `datasheet.tensile_strength.XY`, to a value, or to null to go back to the copied one.
pub async fn edit(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    form: Result<Json<Edits>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(changes) = form?;
    let mut change = state.pool.begin().await?;
    apply(&mut change, &code, &changes).await?;
    change.commit().await?;
    answer(&state, &code).await
}

/// Makes `changes` to the spool `code`'s own values in `change`, for the app and the public API
/// alike.
pub async fn apply(change: &mut Change<'_>, code: &str, changes: &Edits) -> Result<(), Failure> {
    let (sql, args) = Query::select()
        .column(("s", "id"))
        .expr(Expr::cust(stored!()))
        .from_as("spools", "s")
        .and_where(Expr::col(("s", "code")).eq(code))
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    let found: Option<(Uuid, sqlx::types::Json<Stored>)> =
        sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_optional(&mut **change)
            .await?;
    let (id, stored) = found.ok_or_else(no_spool)?;
    let Stored { copy, edited, .. } = stored.0;
    let copy = copy.ok_or_else(no_copy)?;
    let after = changed(&edited, changes)?;
    copy.effective(&after)
        .and_then(|effective| effective.details.checked())
        .map_err(Failure::Refused)?;
    let fields: Map<String, Value> = changes
        .keys()
        .filter(|key| edited.get(*key) != after.get(*key))
        .map(|key| {
            let entry = json!({ "from": edited.get(key), "to": after.get(key) });
            (key.clone(), entry)
        })
        .collect();
    if !fields.is_empty() {
        let (sql, args) = Query::update()
            .table("spools")
            .value("details_edited", Value::Object(after.into_iter().collect()))
            .and_where(Expr::col("id").eq(id))
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut **change)
            .await?;
        record(change, id, "edited", json!({ "details": fields })).await?;
    }
    Ok(())
}
