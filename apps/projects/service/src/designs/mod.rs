//! My Designs belongs to a profile, not to a project or a physical printer.
mod input;
mod store;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, FromRequestParts, Query, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;
use uuid::Uuid;

use crate::Profile;
use crate::database::Pool;
use input::{Create, Page, Update};

pub(crate) fn routes(pool: Pool) -> Router {
    Router::new()
        .route("/api/projects/designs", get(list).post(create).put(update))
        .layer(DefaultBodyLimit::max(32 * 1024))
        .layer(axum::middleware::from_fn(crate::no_store))
        .with_state(pool)
}

struct DesignOwner(Uuid);

impl<S: Send + Sync> FromRequestParts<S> for DesignOwner {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Profile(owner) = Profile::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        // The client can pin a request to a previous read, never choose its owner.
        let mut scopes = parts.headers.get_all("X-Prism3D-Design-Scope").iter();
        if let Some(scope) = scopes.next()
            && (scopes.next().is_some() || scope.as_bytes() != owner.to_string().as_bytes())
        {
            return Err(crate::json_error(
                StatusCode::PRECONDITION_FAILED,
                "Refresh My Designs and try again.",
            ));
        }
        Ok(Self(owner))
    }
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
    State(pool): State<Pool>,
    DesignOwner(owner): DesignOwner,
    query: Result<Query<Page>, QueryRejection>,
) -> Result<Json<store::Queue>, ApiError> {
    let Query(page) = query.map_err(|_rejection| ApiError::invalid("Invalid My Designs page."))?;
    store::list(&pool, owner, page).await.map(Json)
}

#[derive(Serialize)]
struct Receipt {
    id: Uuid,
}

async fn create(
    State(pool): State<Pool>,
    DesignOwner(owner): DesignOwner,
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
    State(pool): State<Pool>,
    DesignOwner(owner): DesignOwner,
    body: Result<Json<Update>, JsonRejection>,
) -> Result<Json<Revision>, ApiError> {
    let Json(request) = body?;
    let revision = store::update(&pool, owner, request).await?;
    Ok(Json(Revision { revision }))
}
