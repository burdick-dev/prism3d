//! Drying runs through the public API (ADR 0021): a page of them, filtered, one by its id,
//! recording one and correcting one by JSON Merge Patch. Only a person's runs can be corrected
//! here. Each calls the same change the app's routes do.

use crate::database::Read;
mod store;

use std::collections::HashMap;

use axum::Json;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::HeaderMap;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header::LOCATION;
use axum::response::Response;
use chrono::DateTime;
use chrono::Utc;
use serde_json::Value;
use serde_json::json;
use uuid::Uuid;

use super::Params;
use super::caller::Caller;
use super::drying_request::correction;
use super::drying_request::new_run;
use super::problem::FieldError;
use super::problem::Problem;
use super::spool_actions::body;
use super::spool_writes::matches;
use super::tagged;
use super::units::Units;
use crate::AppState;
use crate::drying;
use crate::number::seconds;

const READ: &str = "condition:read";
const WRITE: &str = "condition:write";

/// A drying run as it is read for the contract's `DryingRun`.
#[derive(Debug, sqlx::FromRow)]
pub(super) struct Row {
    pub(super) id: Uuid,
    pub(super) source: String,
    pub(super) started_at: DateTime<Utc>,
    pub(super) duration_seconds: Option<i64>,
    pub(super) temperature_celsius: Option<i32>,
    pub(super) target_seconds: Option<i64>,
    pub(super) target_temperature_celsius: Option<i32>,
    pub(super) peak_temperature_celsius: Option<f64>,
    pub(super) place_code: Option<String>,
    pub(super) place_name: Option<String>,
    pub(super) notes: Option<String>,
    pub(super) updated_at: DateTime<Utc>,
    #[sqlx(json)]
    pub(super) spools: Vec<String>,
    /// How many runs the filter lets through, on every row of a page.
    pub(super) total: i64,
}

/// What a list asks for: only runs of a spool, in a place, or since a time.
#[derive(Debug, Default)]
struct Filter {
    id: Option<Uuid>,
    spool: Option<String>,
    place: Option<String>,
    since: Option<DateTime<Utc>>,
}

/// A run as the contract's `DryingRun` gives it.
fn answer(row: &Row, units: Units) -> Value {
    let place = match (&row.place_code, &row.place_name) {
        (Some(code), Some(name)) => json!({
            "code": code,
            "name": name,
            "spot": { "column": null, "row": null, "position": null },
        }),
        _ => Value::Null,
    };
    let duration = |count: i64| units.duration(seconds(count).as_secs_f64() / 60.0);
    let temperature = |celsius: i32| units.temperature(f64::from(celsius));
    json!({
        "id": row.id,
        "source": row.source,
        "started_at": row.started_at,
        "duration": row.duration_seconds.map(duration),
        "temperature": row.temperature_celsius.map(temperature),
        "target_duration": row.target_seconds.map(duration),
        "target_temperature": row.target_temperature_celsius.map(temperature),
        "session_peak_temperature": row.peak_temperature_celsius.map(|peak| units.temperature(peak)),
        "place": place,
        "spools": row.spools,
        "notes": row.notes,
        "updated_at": row.updated_at,
    })
}

/// The run `id`, or a 404.
async fn one_row(executor: Read<'_, '_>, id: Uuid) -> Result<Row, Problem> {
    let filter = Filter {
        id: Some(id),
        ..Filter::default()
    };
    store::rows(
        executor,
        &filter,
        super::page::Page {
            offset: 0,
            limit: 1,
        },
    )
    .await?
    .pop()
    .ok_or_else(|| Problem::not_found("No drying run has that id."))
}

/// The run `id` as the contract's `DryingRun`, in `units`, with its `ETag`.
async fn answered(state: &AppState, id: Uuid, units: Units) -> Result<Response, Problem> {
    let row = one_row((&state.pool).into(), id).await?;
    Ok(tagged(&answer(&row, Units::default()), answer(&row, units)))
}

/// A run's id from its address; anything else is no run.
fn run_id(id: &str) -> Result<Uuid, Problem> {
    Uuid::parse_str(id).map_err(|_not_an_id| Problem::not_found("No drying run has that id."))
}

/// The filter and page a list asks for, or each thing wrong with them.
fn filter_of(params: &Params) -> Result<(Filter, super::page::Page, Units), Problem> {
    let mut errors = Vec::new();
    let units = params.units(&mut errors);
    let page = params.page(&mut errors);
    let since = params.get("since").and_then(|since| {
        let parsed = DateTime::parse_from_rfc3339(since).ok();
        if parsed.is_none() {
            errors.push(FieldError::parameter(
                "since",
                "Send a time, such as 2026-12-10T20:00:00Z.",
            ));
        }
        parsed.map(|since| since.with_timezone(&Utc))
    });
    if !errors.is_empty() {
        return Err(Problem::invalid(errors));
    }
    let filter = Filter {
        id: None,
        spool: params.get("spool").map(str::to_ascii_uppercase),
        place: params.get("place").map(crate::places::normal),
        since,
    };
    Ok((filter, page, units))
}

pub async fn list(
    caller: Caller,
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, Problem> {
    caller.needs(READ)?;
    let (filter, page, units) = filter_of(&Params(params))?;
    let shown = store::rows((&state.pool).into(), &filter, page).await?;
    let total = shown.first().map_or(0, |row| row.total);
    let items: Vec<Value> = shown.iter().map(|row| answer(row, units)).collect();
    let next = page.next(items.len(), usize::try_from(total).unwrap_or(0));
    Ok(Json(json!({ "items": items, "next": next })))
}

pub async fn one(
    caller: Caller,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, Problem> {
    caller.needs(READ)?;
    let units = Params(params).only_units()?;
    answered(&state, run_id(&id)?, units).await
}

/// Records a run and answers it with 201 and its address.
pub async fn record(
    caller: Caller,
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
    form: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Problem> {
    caller.needs(WRITE)?;
    let units = Params(params).only_units()?;
    let run = new_run(&body(form)?)?;
    let id = drying::record_run(&state, &run).await?;
    let mut response = answered(&state, id, units).await?;
    *response.status_mut() = StatusCode::CREATED;
    let location = HeaderValue::from_str(&format!("/api/filament/v1/drying/{id}"));
    response
        .headers_mut()
        .extend(location.into_iter().map(|location| (LOCATION, location)));
    Ok(response)
}

/// Corrects a person's run by a JSON Merge Patch, in one change. With `If-Match`, a run changed
/// since that version answers 412 and is not corrected.
pub async fn correct(
    caller: Caller,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    headers: HeaderMap,
    form: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Problem> {
    caller.needs(WRITE)?;
    let id = run_id(&id)?;
    let units = Params(params).only_units()?;
    let patch = body(form)?;
    let mut change = state.pool.begin().await?;
    // Held until the correction is stored, so the version checked is the one corrected. The run
    // is read on the same connection, so a correction never waits for a second one.
    store::lock(&mut change, id).await?;
    let row = one_row((&mut change).into(), id).await?;
    if !matches(&headers, &super::etag(&answer(&row, Units::default()))) {
        return Err(Problem::changed());
    }
    if row.source == "ams" {
        return Err(Problem::conflict(
            "The AMS recorded this run, so it can't be corrected.",
        ));
    }
    if row.source != "person" {
        return Err(Problem::conflict(drying::SESSION_CONFLICT));
    }
    let (timing, notes) = correction(&patch, &row)?;
    drying::correct(
        &mut change,
        id,
        &timing,
        notes.as_ref().map(Option::as_deref),
    )
    .await?;
    change.commit().await?;
    answered(&state, id, units).await
}
