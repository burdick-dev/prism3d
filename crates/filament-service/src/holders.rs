//! Reusable spools and what a spool sits on (#123 step 5.3). A reusable spool type is a name and
//! an empty weight, used for weighing a refill on it; which one a refill sits on is recorded, how
//! many you own is not. Changing the holder changes only the empty weight: the filament left
//! stays the same, and the change goes into the history.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use filament::spool_change::NewReusableSpool;
use filament::spool_code::SpoolCode;
use serde::Deserialize;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::finishing::answer;
use crate::history::current;
use crate::history::record;

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct ReusableSpool {
    id: Uuid,
    name: String,
    empty_grams: f64,
}

/// Every reusable spool type, by name.
pub async fn list(State(state): State<AppState>) -> Result<Response, Failure> {
    let types: Vec<ReusableSpool> = sqlx::query_as(
        "select id, name, empty_weight_grams::float8 as empty_grams from reusable_spool_types \
         order by lower(name), id",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(json!({ "reusable_spools": types })).into_response())
}

pub async fn add(
    State(state): State<AppState>,
    form: Result<Json<NewReusableSpool>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let (name, empty) = form.check().map_err(Failure::Refused)?;
    let added: ReusableSpool = sqlx::query_as(
        "insert into reusable_spool_types (id, name, empty_weight_grams) values ($1, $2, $3) \
         returning id, name, empty_weight_grams::float8 as empty_grams",
    )
    .bind(Uuid::new_v4())
    .bind(name)
    .bind(empty)
    .fetch_one(&state.pool)
    .await?;
    Ok((StatusCode::CREATED, Json(added)).into_response())
}

#[derive(Debug, Deserialize)]
pub struct NewHolder {
    reusable_spool_id: Uuid,
}

/// Puts the spool on a reusable spool type: a refill going on a spool, or a spool moved to
/// another.
pub async fn put_on(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    form: Result<Json<NewHolder>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let mut change = state.pool.begin().await?;
    let spool = current(&mut change, &code).await?;
    spool.in_use()?;
    if spool.reusable_id == Some(form.reusable_spool_id) {
        change.commit().await?;
        return answer(&state, &code).await;
    }
    let to: Option<(String, rust_decimal::Decimal)> =
        sqlx::query_as("select name, empty_weight_grams from reusable_spool_types where id = $1")
            .bind(form.reusable_spool_id)
            .fetch_optional(&mut *change)
            .await?;
    let (name, grams) =
        to.ok_or_else(|| Failure::Refused("That reusable spool type does not exist.".to_string()))?;
    sqlx::query(
        "update spools set own_spool_weight_grams = null, reusable_spool_type_id = $2 \
         where id = $1",
    )
    .bind(spool.id)
    .bind(form.reusable_spool_id)
    .execute(&mut *change)
    .await?;
    let detail = json!({
        "from": spool.holder(),
        "to": { "name": name, "grams": grams },
        "bought_as": spool.bought_as,
    });
    record(&mut change, spool.id, "holder", detail).await?;
    change.commit().await?;
    answer(&state, &code).await
}
