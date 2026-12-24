//! Who is calling: the session cookie, and whether the workshop lets them in.

use crate::ForwardedIdentity;
pub(super) use crate::cookie_headers::{
    LOGIN_COOKIE, SESSION_COOKIE, clear_session, named_cookie, set_login, set_session,
};
use axum::Router;
use axum::extract::Query;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query as SqlQuery};
use sea_query_sqlx::SqlxBinder;
use serde::Deserialize;
use serde_json::json;
use sqlx::AssertSqlSafe;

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
async fn public_api(State(state): State<AppState>) -> Result<StatusCode, Response> {
    allow_public_api(&state).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The public API never uses a browser session. Only a required-sign-in
/// deployment may pass requests on to the integration token handlers.
pub async fn allow_public_api(state: &AppState) -> Result<(), Response> {
    if sign_in_required(state)
        .await
        .map_err(IntoResponse::into_response)?
    {
        return Ok(());
    }
    let problem = json!({
        "type": "urn:prism3d:problem:unavailable",
        "title": "This workshop does not offer the public API.",
        "status": 404,
        "detail": "The workshop runs without sign-in.",
        "instance": null,
        "errors": null,
    });
    Err((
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
    let target = if check.require_profile {
        Target::Clients
    } else {
        Target::Inventory
    };
    forward(&state, &headers, target).await
}

/// Projects always belongs to a profile. Signing in is possible even when
/// the rest of the workshop is open, but anonymous access never suffices.
async fn profile(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<(StatusCode, HeaderMap), StatusCode> {
    forward(&state, &headers, Target::Profile).await
}

#[derive(Clone, Copy)]
pub enum Target {
    Inventory,
    Clients,
    /// A personal page such as Projects or Settings, even on an open host.
    Profile,
}

async fn forward(
    state: &AppState,
    headers: &HeaderMap,
    target: Target,
) -> Result<(StatusCode, HeaderMap), StatusCode> {
    let identity = authorize(state, headers, target).await?;
    Ok((StatusCode::NO_CONTENT, identity.headers()))
}

/// Same admission decision for the bundled proxy and the local Filament router.
pub async fn authorize(
    state: &AppState,
    headers: &HeaderMap,
    target: Target,
) -> Result<ForwardedIdentity, StatusCode> {
    admit_access(state, target, permissions::current(state, headers)).await
}

/// Apply the existing admission rules to an access decision read by the Host.
///
/// # Errors
/// Returns the admission refusal or 500 if policy or access could not be read.
pub async fn admit_access(
    state: &AppState,
    target: Target,
    access: impl Future<Output = Result<Option<permissions::Access>, sqlx::Error>>,
) -> Result<ForwardedIdentity, StatusCode> {
    use permissions::Access;
    if matches!(target, Target::Clients) && !sign_in_required(state).await? {
        return Err(StatusCode::FORBIDDEN);
    }
    let access = access
        .await
        .map_err(unread("reading the caller's permissions"))?
        .ok_or(StatusCode::UNAUTHORIZED)?;
    if matches!(target, Target::Clients) && !access.allows(permissions::Action::Administer) {
        return Err(StatusCode::FORBIDDEN);
    }
    let identity = match access {
        Access::Guest if matches!(target, Target::Profile) => {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Access::Guest => ForwardedIdentity::Guest,
        Access::Member { profile, .. } => ForwardedIdentity::Member(profile),
        Access::Admin { profile, .. } => ForwardedIdentity::Admin(profile),
    };
    Ok(identity)
}

/// True when sign-in is off, or the caller has a session for a profile that still exists, through
/// a way in it still has.
pub async fn admitted(state: &AppState, headers: &HeaderMap) -> Result<bool, StatusCode> {
    Ok(!sign_in_required(state).await? || current_profile(state, headers).await.is_some())
}

async fn sign_in_required(state: &AppState) -> Result<bool, StatusCode> {
    super::policy::required(&state.pool)
        .await
        .map_err(unread("reading the sign-in policy"))
}

/// For `map_err`: logs that `what` failed and answers 500.
fn unread<E: std::fmt::Display>(what: &'static str) -> impl FnOnce(E) -> StatusCode {
    move |error| {
        tracing::error!(%error, "{what} failed");
        StatusCode::INTERNAL_SERVER_ERROR
    }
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
    checked_session(state, headers).await.ok().flatten()
}

/// Verify the exact sign-in credential and grant version behind the session.
/// A missing or revoked credential is signed out.
///
/// # Errors
/// Returns a storage failure rather than treating it as a missing session.
pub async fn checked_session(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Option<Session>, sqlx::Error> {
    let Some(session) = named_cookie(headers, SESSION_COOKIE)
        .and_then(|value| open_session(&state.session_key, &value))
    else {
        return Ok(None);
    };
    let way_in = match session.way {
        Way::Linked { provider, link } => {
            let Some(provider) = configured(&state.providers, provider) else {
                return Ok(None);
            };
            let (sql, args) = SqlQuery::select()
                .expr(Expr::exists(
                    SqlQuery::select()
                        .expr(Expr::val(1))
                        .from("profile_sign_ins")
                        .and_where(Expr::col("profile_id").eq(session.profile_id))
                        .and_where(Expr::col("link_id").eq(link))
                        .and_where(Expr::col("issuer").eq(provider.issuer()))
                        .take(),
                ))
                .build_sqlx(PostgresQueryBuilder);
            sqlx::query_scalar_with(AssertSqlSafe(sql), args)
                .fetch_one(&state.pool)
                .await?
        }
        Way::Passkey(id) => passkey_of(&state.pool, id, session.profile_id).await?,
    };
    let version = permissions::version(&state.pool, session.profile_id).await?;
    Ok((way_in && Some(session.version) == version && !session.expired()).then_some(session))
}
