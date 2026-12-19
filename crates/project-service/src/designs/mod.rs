//! My Designs belongs to a profile, not to a project or a physical printer.
mod input;
mod store;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::Profile;
use input::{Create, Page, Update};

pub(crate) fn routes(pool: PgPool) -> Router {
    Router::new()
        .route("/api/projects/designs", get(list).post(create).put(update))
        .layer(DefaultBodyLimit::max(32 * 1024))
        .layer(axum::middleware::from_fn(crate::no_store))
        .with_state(pool)
}

struct ApiError(StatusCode, &'static str);

const MISSING: ApiError = ApiError(StatusCode::NOT_FOUND, "Design or Library link not found.");
const CONFLICT: ApiError = ApiError(StatusCode::CONFLICT, "Refresh My Designs and try again.");

impl ApiError {
    fn invalid(message: &'static str) -> Self {
        Self(StatusCode::UNPROCESSABLE_ENTITY, message)
    }
}

impl From<JsonRejection> for ApiError {
    fn from(error: JsonRejection) -> Self {
        Self(error.status(), "Send a valid My Designs request.")
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        tracing::error!(code = ?error.as_database_error().and_then(|e| e.code()), "My Designs database failed");
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not access My Designs.",
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        crate::json_error(self.0, self.1)
    }
}

async fn list(
    State(pool): State<PgPool>,
    Profile(owner): Profile,
    query: Result<Query<Page>, QueryRejection>,
) -> Result<Json<store::Queue>, ApiError> {
    let Query(page) = query.map_err(|_| ApiError::invalid("Invalid My Designs page."))?;
    store::list(&pool, owner, page).await.map(Json)
}

#[derive(Serialize)]
struct Receipt {
    id: Uuid,
}

async fn create(
    State(pool): State<PgPool>,
    Profile(owner): Profile,
    body: Result<Json<Create>, JsonRejection>,
) -> Result<(StatusCode, Json<Receipt>), ApiError> {
    let Json(mut request) = body?;
    request.details.validate()?;
    let (id, created) = store::create(&pool, owner, request).await?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(Receipt { id })))
}

#[derive(Serialize)]
struct Revision {
    revision: Uuid,
}

async fn update(
    State(pool): State<PgPool>,
    Profile(owner): Profile,
    body: Result<Json<Update>, JsonRejection>,
) -> Result<Json<Revision>, ApiError> {
    let Json(request) = body?;
    let revision = store::update(&pool, owner, request).await?;
    Ok(Json(Revision { revision }))
}
