//! Private Storage settings for releases without Projects. The release supplies
//! the installation's single registry, never an owner or object grant.

mod mount;
mod supervisor;

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, FromRequestParts, State, rejection::JsonRejection};
use axum::http::{StatusCode, header, request::Parts};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::get};
use prism3d_contracts::host::identity_v1::{Action, Caller, Identity, IdentityError};
use prism3d_identity::{error::ApiError, ingress::VerifiedUser, sign_in::permissions};
use prism3d_storage::registry::settings::{self, Error, Overview, Update};
use tower_http::set_header::SetResponseHeaderLayer;

use crate::LocalIdentity;
pub use mount::{Mount, MountError};

// A single edit, including a credential pair, never needs a file-sized body.
const EDIT_BYTES: usize = 16 * 1024;

#[derive(Clone)]
struct Settings {
    mount: Option<Mount>,
    gate: Gate,
}

#[derive(Clone)]
enum Gate {
    Session(Arc<LocalIdentity>),
    Supervisor,
}

/// Authenticate both reads and writes against the local sign-in Host.
pub fn local_routes(identity: Arc<LocalIdentity>, mount: Option<Mount>) -> Router {
    routes(Gate::Session(identity), mount)
}

/// Mount only on the human listener behind verified Supervisor ingress.
pub fn ingress_routes(mount: Option<Mount>) -> Router {
    routes(Gate::Supervisor, mount)
}

fn routes(gate: Gate, mount: Option<Mount>) -> Router {
    Router::new()
        .route("/api/storage/admin", get(read).put(apply))
        .layer(DefaultBodyLimit::max(EDIT_BYTES))
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        ))
        .with_state(Settings { mount, gate })
}

struct Admin {
    authority: Authority,
    caller: Caller,
}

enum Authority {
    Session(Arc<LocalIdentity>),
    Ingress(supervisor::Supervisor),
}

impl Authority {
    fn identity(&self) -> &dyn Identity {
        match self {
            Self::Session(identity) => identity.as_ref(),
            Self::Ingress(identity) => identity,
        }
    }

    fn failure(&self, error: Error) -> Failure {
        if let Self::Ingress(identity) = self
            && let Some(status) = identity.denied()
        {
            return Failure::LostIngress(status);
        }
        error.into()
    }
}

// Admit before reading any credentials from the body. Storage rechecks the
// same evidence at the operation, including after a slow upload.
impl FromRequestParts<Settings> for Admin {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &Settings) -> Result<Self, ApiError> {
        let unauthorized = ApiError::Status(StatusCode::UNAUTHORIZED);
        match &state.gate {
            Gate::Session(identity) => {
                let (caller, _) = identity
                    .verified_session(&parts.headers)
                    .await
                    .map_err(|_database| ApiError::Status(StatusCode::SERVICE_UNAVAILABLE))?
                    .filter(|(_, id)| {
                        prism3d_identity::matches_profile(&parts.headers, (*id).into())
                    })
                    .ok_or(unauthorized)?;
                identity
                    .authorize(&caller, Action::Administer)
                    .await
                    .map_err(|error| {
                        ApiError::Status(match error {
                            IdentityError::NotAdmitted => StatusCode::UNAUTHORIZED,
                            IdentityError::Forbidden => StatusCode::FORBIDDEN,
                            IdentityError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
                        })
                    })?;
                Ok(Self {
                    authority: Authority::Session(identity.clone()),
                    caller,
                })
            }
            Gate::Supervisor => {
                let user = parts
                    .extensions
                    .remove::<VerifiedUser>()
                    .ok_or(unauthorized)?;
                if !user.access().allows(permissions::Action::Administer) {
                    return Err(ApiError::Status(StatusCode::FORBIDDEN));
                }
                Ok(supervisor::admin(user))
            }
        }
    }
}

async fn read(State(state): State<Settings>, admin: Admin) -> Result<Json<Overview>, Failure> {
    let mount = state.mount.ok_or(Error::Unavailable)?;
    let view = settings::read(
        &mount.registry.locations(),
        admin.authority.identity(),
        &admin.caller,
    )
    .await
    .map_err(|error| admin.authority.failure(error))?;
    Ok(Json(view))
}

async fn apply(
    State(state): State<Settings>,
    admin: Admin,
    edit: Result<Json<Update>, JsonRejection>,
) -> Result<StatusCode, Failure> {
    // A JSON decoding diagnostic may quote a key. Never return or log it.
    let Json(edit) = edit.map_err(|error| Failure::Settings(error.status(), Error::Invalid))?;
    let mount = state.mount.ok_or(Error::Unavailable)?;
    settings::apply(
        &mount.registry.locations(),
        admin.authority.identity(),
        &admin.caller,
        edit,
    )
    .await
    .map_err(|error| admin.authority.failure(error))?;
    Ok(StatusCode::NO_CONTENT)
}

enum Failure {
    LostIngress(StatusCode),
    Settings(StatusCode, Error),
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        let status =
            StatusCode::from_u16(error.status()).expect("Storage errors map to HTTP statuses");
        Self::Settings(status, error)
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        match self {
            Self::LostIngress(status) => ApiError::Ingress(status).into_response(),
            Self::Settings(status, error) => {
                (status, Json(serde_json::json!({"code": error.code()}))).into_response()
            }
        }
    }
}
