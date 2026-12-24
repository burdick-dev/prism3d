//! A workshop-wide setting, not a profile preference. The equipment
//! middleware restricts both reads and writes to administrators.
mod store;

use axum::extract::State;
use axum::http::{HeaderMap, header};
use axum::{Json, Router, routing::get};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::app::AppState;
use crate::database::Engine;
use crate::error::{ApiError, ApiResult, internal};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Threshold {
    Acceptance,
    FirstFlow,
    Completion,
}

impl Threshold {
    pub(super) fn expression(self, engine: Engine) -> sea_query::Expr {
        let value = sea_query::Expr::val(match self {
            Self::Acceptance => "acceptance",
            Self::FirstFlow => "first_flow",
            Self::Completion => "completion",
        });
        match engine {
            Engine::Postgres => sea_query::Func::cast_as(value, "print_threshold").into(),
            Engine::Sqlite => value,
        }
    }

    pub(super) fn decode(value: &str) -> sqlx::Result<Self> {
        match value {
            "acceptance" => Ok(Self::Acceptance),
            "first_flow" => Ok(Self::FirstFlow),
            "completion" => Ok(Self::Completion),
            _ => Err(sqlx::Error::Protocol(
                "invalid retained print threshold".into(),
            )),
        }
    }
}

#[derive(Deserialize, Serialize)]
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
    let (mut tx, _grant) = state.admin_write(&headers).await?;
    let saved = store::save(&mut tx, input)
        .await
        .map_err(internal("save print recording policy"))?
        .ok_or(ApiError::Conflict("recording_policy"))?;
    tx.commit()
        .await
        .map_err(internal("commit print recording policy"))?;
    Ok(response(saved))
}

#[cfg(test)]
mod tests;
