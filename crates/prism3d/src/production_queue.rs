//! HTTP adapter for the already-shipped, read-only queue.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::{Json, Router, routing::get};
use prism3d_contracts::host::identity_v1::IdentityError;
use prism3d_contracts::host::production_access_v1::bind_production_access;
use prism3d_host::{Host, LocalIdentity, LocalProductionSubmitters};
use prism3d_http::{ApiError, ApiResult};
use production_service::{Entry, Queue, ReadError, Store};
use serde::Deserialize;
use uuid::Uuid;

struct Ingress {
    identity: Arc<LocalIdentity>,
    queue: Queue,
}

/// Register the existing queue against a Production-only database and the
/// real Host owner. No equipment or Projects action is registered here.
pub fn production_queue(host: Host, store: Store, host_history: Uuid) -> Router {
    let identity = Arc::new(LocalIdentity::new(host));
    let (grant, access) = bind_production_access();
    let submitters = LocalProductionSubmitters::new((*identity).clone(), access, host_history);
    let queue = Queue::new(store, identity.clone(), Arc::new(submitters), grant);
    Router::new()
        .route("/api/production/queue", get(list))
        .with_state(Arc::new(Ingress { identity, queue }))
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    after: i64,
}

async fn list(
    State(ingress): State<Arc<Ingress>>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> ApiResult<Json<Vec<Entry>>> {
    let (caller, _) = ingress
        .identity
        .verified_session(&headers)
        .await
        .map_err(|error| {
            tracing::error!(%error, "could not verify queue viewer");
            ApiError::Unavailable("Production could not verify the workshop session.")
        })?
        .ok_or(ApiError::Status(StatusCode::UNAUTHORIZED))?;
    Ok(Json(
        ingress
            .queue
            .list(&caller, page.after)
            .await
            .map_err(refusal)?,
    ))
}

fn refusal(error: ReadError) -> ApiError {
    match error {
        ReadError::Viewer(IdentityError::NotAdmitted) => ApiError::Status(StatusCode::UNAUTHORIZED),
        ReadError::Viewer(IdentityError::Forbidden) => ApiError::Status(StatusCode::FORBIDDEN),
        ReadError::Viewer(IdentityError::Unavailable) | ReadError::Submitter(_) => {
            ApiError::Unavailable("Production could not verify current workshop access.")
        }
        ReadError::Database(cause) => {
            tracing::error!(%cause, "could not read the Production store");
            ApiError::Unavailable("The Production queue is unavailable.")
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::response::IntoResponse;
    use prism3d_contracts::host::production_access_v1::ProductionAccessError;

    use super::*;

    #[test]
    fn permission_denial_and_unverifiable_authority_are_not_empty_queue_responses() {
        for (error, expected) in [
            (IdentityError::Forbidden.into(), StatusCode::FORBIDDEN),
            (
                IdentityError::Unavailable.into(),
                StatusCode::SERVICE_UNAVAILABLE,
            ),
            (
                ProductionAccessError::Unavailable.into(),
                StatusCode::SERVICE_UNAVAILABLE,
            ),
        ] {
            assert_eq!(refusal(error).into_response().status(), expected);
        }
    }
}
