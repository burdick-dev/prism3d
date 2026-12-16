//! The sign-in section of settings: whether sign-in is required, and the identity providers the
//! deployment lists, which settings shows but never edits (ADR 0004). Every route here needs a
//! session while sign-in is required; the router checks that.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::routing::get;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use super::cookie::Session;
use super::passkey_store::hold_way;
use super::policy;
use super::relying_party::relying_party;
use super::rules;
use super::rules::Refusal;
use super::session::current_session;
use crate::app::AppState;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::error::internal;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/identity-providers", get(list_providers))
        .route(
            "/api/sign-in-policy",
            get(sign_in_policy).post(change_sign_in_policy),
        )
}

/// A provider as settings shows it: its name and protocol. Nothing about how it signs in, its
/// secret least of all, is sent.
#[derive(Serialize)]
struct ProviderView {
    id: Uuid,
    name: String,
    protocol: String,
}

async fn list_providers(State(state): State<AppState>) -> Json<Vec<ProviderView>> {
    Json(
        state
            .providers
            .iter()
            .map(|provider| ProviderView {
                id: provider.id,
                name: provider.name.clone(),
                protocol: provider.protocol.clone(),
            })
            .collect(),
    )
}

#[derive(Serialize)]
struct SignInPolicy {
    required: bool,
}

async fn sign_in_policy(State(state): State<AppState>) -> ApiResult<Json<SignInPolicy>> {
    let required = policy::required(&state.pool)
        .await
        .map_err(internal("sign-in policy read"))?;
    Ok(Json(SignInPolicy { required }))
}

#[derive(Deserialize)]
struct SignInPolicyChange {
    required: bool,
}

/// Requiring sign-in is refused where browsers offer no passkeys, or to anyone not signed in.
async fn change_sign_in_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SignInPolicyChange>,
) -> ApiResult<StatusCode> {
    let caller = current_session(&state, &headers).await;
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(internal("sign-in policy change"))?;
    let passkeys = relying_party(&state.public_url).is_some();
    check_policy_change(&mut tx, caller.as_ref(), body.required, passkeys).await?;
    policy::set_required(&mut tx, body.required)
        .await
        .map_err(internal("sign-in policy change"))?;
    tx.commit()
        .await
        .map_err(internal("sign-in policy change"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Sign-in can be required only where browsers offer passkeys, and only by someone signed in.
async fn check_policy_change(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    caller: Option<&Session>,
    require: bool,
    passkeys: bool,
) -> ApiResult<()> {
    let signed_in = hold_caller(tx, caller).await?;
    refuse(rules::require_sign_in(require, passkeys, signed_in))
}

fn refuse(refusal: Option<Refusal>) -> ApiResult<()> {
    match refusal {
        None => Ok(()),
        Some(Refusal::NotSignedIn) => Err(ApiError::Status(StatusCode::FORBIDDEN)),
        Some(Refusal::NoPasskeys) => Err(ApiError::Conflict(
            "Passkeys need the workshop at an https address with a domain name, or at localhost.",
        )),
    }
}

/// Holds the caller's profile, then the sign-in policy, then the caller's way in, until the
/// transaction ends, and says whether the caller is a profile that still has its way in. While
/// sign-in is required, a caller removed, or whose passkey went, after their request was let in is
/// refused, so a change already under way cannot outlast their access. Every writer takes profiles,
/// then the policy, then passkeys, so none waits on another.
async fn hold_caller(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    caller: Option<&Session>,
) -> ApiResult<bool> {
    let held: Option<Uuid> = sqlx::query_scalar("select id from profiles where id = $1 for share")
        .bind(caller.map(|session| session.profile_id))
        .fetch_optional(&mut **tx)
        .await
        .map_err(internal("sign-in caller"))?;
    let required = policy::lock(tx)
        .await
        .map_err(internal("sign-in policy lock"))?;
    let signed_in = match (held, caller) {
        (Some(_), Some(session)) => hold_way(tx, session.way, session.profile_id)
            .await
            .map_err(internal("sign-in caller way in"))?,
        _ => false,
    };
    refuse(rules::caller(required, signed_in))?;
    Ok(signed_in)
}
