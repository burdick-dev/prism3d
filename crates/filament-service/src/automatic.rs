//! Per-dryer observation and review (ADR 0028). No Home Assistant credentials
//! or equipment operations: all three hosts publish the same measurements.

mod assisted;
mod detector;
mod history;
mod review;
mod store;
#[cfg(test)]
mod tests;
mod worker;

use axum::extract::{Path, Query, State, rejection::JsonRejection};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Extension, Json, Router};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::place_climate::{MeterSource, Sources};
use crate::{AppState, Failure, access::Admin};
pub use worker::watch;
pub(crate) use worker::watch_with_sources;

type Time = DateTime<Utc>;

#[derive(Serialize, Deserialize, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
struct Config {
    start_watts: f64,
    standby_watts: f64,
    start_seconds: i32,
    stop_seconds: i32,
}

impl Config {
    fn check(&self) -> Result<(), Failure> {
        if !(0.0 <= self.standby_watts
            && self.standby_watts < self.start_watts
            && self.start_watts <= 100_000.0)
        {
            return Err(Failure::Refused(
                "Use 0 to 100000 W, with start higher than standby.".into(),
            ));
        }
        if !(1..=86400).contains(&self.start_seconds) || !(1..=86400).contains(&self.stop_seconds) {
            return Err(Failure::Refused(
                "Use 1 to 86400 seconds for each confirmation period.".into(),
            ));
        }
        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct Span {
    spool_id: Uuid,
    started_at: Time,
    ended_at: Time,
}

#[derive(Serialize, Deserialize, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
struct Visit {
    code: String,
    started_at: Time,
    ended_at: Option<Time>,
}

pub fn routes() -> Router<AppState> {
    let settings = put(save)
        .delete(disable)
        .layer(axum::middleware::from_fn(crate::access::administration));
    Router::new()
        .route("/api/filament/assisted-drying/{place}", post(start))
        .route(
            "/api/filament/assisted-drying/{place}/{id}/finish",
            post(finish),
        )
        .route(
            "/api/filament/automatic-drying/{place}",
            get(list).merge(settings),
        )
        .route(
            "/api/filament/automatic-drying/{place}/{id}",
            put(correct).delete(discard),
        )
}

pub(crate) fn routes_with_sources(sources: Sources) -> Router<AppState> {
    routes().layer(Extension(sources))
}

async fn meter_source(sources: Option<Extension<Sources>>) -> Result<MeterSource, Failure> {
    match sources {
        Some(Extension(sources)) => Ok(sources.meter_source().await?),
        None => Ok(MeterSource::Shared),
    }
}

async fn start(
    State(state): State<AppState>,
    sources: Option<Extension<Sources>>,
    Path(place): Path<String>,
    form: Result<Json<assisted::Plan>, JsonRejection>,
) -> Result<(StatusCode, Json<serde_json::Value>), Failure> {
    let Json(plan) = form?;
    let source = meter_source(sources).await?;
    let id = assisted::start(&state.pool, &place, plan, source.scope()).await?;
    Ok((StatusCode::CREATED, Json(serde_json::json!({ "id": id }))))
}

async fn finish(
    State(state): State<AppState>,
    sources: Option<Extension<Sources>>,
    Path((place, id)): Path<(String, Uuid)>,
    form: Result<Json<assisted::Finish>, JsonRejection>,
) -> Result<StatusCode, Failure> {
    let Json(finish) = form?;
    let source = meter_source(sources).await?;
    assisted::finish(&state.pool, &place, id, finish, source.scope()).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list(
    State(state): State<AppState>,
    sources: Option<Extension<Sources>>,
    Path(place): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<Json<store::Dryer>, Failure> {
    let source = meter_source(sources).await?;
    Ok(Json(
        store::load(
            &state.pool,
            &place,
            crate::access::admin(&headers),
            source.scope(),
        )
        .await?,
    ))
}

async fn save(
    admin: Admin,
    sources: Option<Extension<Sources>>,
    Path(place): Path<String>,
    form: Result<Json<Config>, JsonRejection>,
) -> Result<StatusCode, Failure> {
    let Json(config) = form?;
    config.check()?;
    store::configure(admin, &place, Some(config), meter_source(sources)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn disable(
    admin: Admin,
    sources: Option<Extension<Sources>>,
    Path(place): Path<String>,
) -> Result<StatusCode, Failure> {
    store::configure(admin, &place, None, meter_source(sources)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn correct(
    State(state): State<AppState>,
    Path((place, id)): Path<(String, Uuid)>,
    form: Result<Json<review::Correction>, JsonRejection>,
) -> Result<StatusCode, Failure> {
    let Json(edit) = form?;
    review::apply(&state.pool, &place, id, edit.revision, Some(edit)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Version {
    revision: Uuid,
}

async fn discard(
    State(state): State<AppState>,
    Path((place, id)): Path<(String, Uuid)>,
    Query(version): Query<Version>,
) -> Result<StatusCode, Failure> {
    review::apply(&state.pool, &place, id, version.revision, None).await?;
    Ok(StatusCode::NO_CONTENT)
}
