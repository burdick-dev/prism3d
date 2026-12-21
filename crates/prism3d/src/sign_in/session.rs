//! Who is calling: the session cookie, and whether the workshop lets them in.

use axum::Router;
use axum::extract::Query;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use prism3d_identity::ForwardedIdentity;
pub(super) use prism3d_identity::cookie_headers::{
    LOGIN_COOKIE, SESSION_COOKIE, clear_session, named_cookie, set_login, set_session,
};
use serde::Deserialize;
use serde_json::json;

use uuid::Uuid;

use super::cookie::Session;
use super::cookie::Way;
use super::cookie::open_session;
use super::passkey_store::passkey_of;
use super::permissions;
use super::provider::configured;
use crate::app::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .merge(permissions::routes())
        .route("/api/session/check", get(check))
        .route("/api/session/profile", get(profile))
        .route("/api/session/public-api", get(public_api))
}

/// The proxy asks this before it forwards anything under `/api/filament/v1/`, whose callers bring
/// the filament service's own tokens rather than a session (ADR 0015, ADR 0021). The public API is
/// offered only while sign-in is required. Otherwise the proxy hands the caller this answer, in the
/// problem format the public API uses.
async fn public_api(State(state): State<AppState>) -> Result<Response, StatusCode> {
    if sign_in_required(&state).await? {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let problem = json!({
        "type": "urn:prism3d:problem:unavailable",
        "title": "This workshop does not offer the public API.",
        "status": 404,
        "detail": "The workshop runs without sign-in.",
        "instance": null,
        "errors": null,
    });
    Ok((
        StatusCode::NOT_FOUND,
        [(header::CONTENT_TYPE, "application/problem+json")],
        problem.to_string(),
    )
        .into_response())
}

#[derive(Deserialize)]
struct Check {
    #[serde(default)]
    require_profile: bool,
}

/// The private proxy replaces both identity headers, even in open mode.
/// API client management additionally requires a closed workshop and an Admin.
async fn check(
    State(state): State<AppState>,
    Query(check): Query<Check>,
    headers: HeaderMap,
) -> Result<(StatusCode, HeaderMap), StatusCode> {
    if check.require_profile && !sign_in_required(&state).await? {
        return Err(StatusCode::FORBIDDEN);
    }
    forward(&state, &headers, false, check.require_profile).await
}

/// Projects always belongs to a profile. Signing in is possible even when
/// the rest of the workshop is open, but anonymous access never suffices.
async fn profile(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<(StatusCode, HeaderMap), StatusCode> {
    forward(&state, &headers, true, false).await
}

async fn forward(
    state: &AppState,
    headers: &HeaderMap,
    require_profile: bool,
    require_admin: bool,
) -> Result<(StatusCode, HeaderMap), StatusCode> {
    use permissions::Access;
    let access = permissions::current(state, headers)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::UNAUTHORIZED)?;
    if require_admin && !access.allows(permissions::Action::Administer) {
        return Err(StatusCode::FORBIDDEN);
    }
    let identity = match access {
        Access::Guest if require_profile => return Err(StatusCode::UNAUTHORIZED),
        Access::Guest => ForwardedIdentity::Guest,
        Access::Member { profile, .. } => ForwardedIdentity::Member(profile),
        Access::Admin { profile, .. } => ForwardedIdentity::Admin(profile),
    };
    Ok((StatusCode::NO_CONTENT, identity.headers()))
}

/// True when sign-in is off, or the caller has a session for a profile that still exists, through
/// a way in it still has.
pub async fn admitted(state: &AppState, headers: &HeaderMap) -> Result<bool, StatusCode> {
    Ok(!sign_in_required(state).await? || current_profile(state, headers).await.is_some())
}

async fn sign_in_required(state: &AppState) -> Result<bool, StatusCode> {
    super::policy::required(&state.pool)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// The caller's profile: its session's, while that profile exists and keeps the way in the session
/// used. Removing a profile or its passkey, or the provider from the deployment, ends its sessions.
pub async fn current_profile(state: &AppState, headers: &HeaderMap) -> Option<Uuid> {
    current_session(state, headers)
        .await
        .map(|session| session.profile_id)
}

/// The caller's session, while its profile exists and keeps the way in the session used.
pub async fn current_session(state: &AppState, headers: &HeaderMap) -> Option<Session> {
    let value = named_cookie(headers, SESSION_COOKIE)?;
    let session = open_session(&state.session_key, &value)?;
    let way_in = match session.way {
        Way::Linked { provider, link } => {
            let issuer = configured(&state.providers, provider)?.issuer();
            sqlx::query_scalar(
                "select exists(select from profile_sign_ins
                 where profile_id=$1 and link_id=$2 and issuer=$3)",
            )
            .bind(session.profile_id)
            .bind(link)
            .bind(issuer)
            .fetch_one(&state.pool)
            .await
            .unwrap_or(false)
        }
        Way::Passkey(id) => passkey_of(&state.pool, id, session.profile_id)
            .await
            .unwrap_or(false),
    };
    let version = permissions::version(&state.pool, session.profile_id)
        .await
        .ok()??;
    (way_in && session.version == version).then_some(session)
}
