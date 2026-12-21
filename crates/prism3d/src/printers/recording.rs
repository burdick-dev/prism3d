//! A workshop-wide setting, not a profile preference. The equipment
//! middleware restricts both reads and writes to administrators.
mod store;

use axum::extract::State;
use axum::http::{HeaderMap, header};
use axum::{Json, Router, routing::get};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};
use crate::permissions::admin_write;

#[derive(Deserialize, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "print_threshold", rename_all = "snake_case")]
enum Threshold {
    Acceptance,
    FirstFlow,
    Completion,
}

#[derive(Deserialize, Serialize, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
struct Policy {
    threshold: Threshold,
    revision: Uuid,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/api/printers/recording-policy", get(read).put(save))
}

type Response = ([(header::HeaderName, &'static str); 1], Json<Policy>);

fn response(policy: Policy) -> Response {
    ([(header::CACHE_CONTROL, "private, no-store")], Json(policy))
}

async fn read(State(state): State<AppState>) -> ApiResult<Response> {
    store::read(&state.pool)
        .await
        .map(response)
        .map_err(internal("read print recording policy"))
}

async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<Policy>,
) -> ApiResult<Response> {
    let mut tx = admin_write(&state, &headers).await?;
    let saved = store::save(&mut tx, input)
        .await
        .map_err(internal("save print recording policy"))?
        .ok_or(ApiError::Conflict("recording_policy"))?;
    tx.commit()
        .await
        .map_err(internal("commit print recording policy"))?;
    Ok(response(saved))
}
