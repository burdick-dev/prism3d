//! The sign-in section of settings: whether sign-in is required, and the identity providers the
//! deployment lists, which settings shows but never edits (ADR 0004). Every route here needs a
//! session while sign-in is required; the router checks that.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::routing::get;
use prism3d_host_db::Transaction;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use super::cookie::Session;
use super::permissions::{self, Action};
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

async fn list_providers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Vec<ProviderView>>> {
    let _guard = permissions::begin(&state, &headers, Action::Administer).await?;
    Ok(Json(
        state
            .providers
            .iter()
            .map(|provider| ProviderView {
                id: provider.id,
                name: provider.name.clone(),
                protocol: provider.protocol.clone(),
            })
            .collect(),
    ))
}

#[derive(Serialize)]
struct SignInPolicy {
    required: bool,
}

async fn sign_in_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<SignInPolicy>> {
    let mut tx = permissions::begin(&state, &headers, Action::Administer).await?;
    let required = policy::required((&mut tx).into())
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
    let passkeys = relying_party(&state).is_some();
    check_policy_change(&mut tx, caller.as_ref(), body.required, passkeys).await?;
    policy::set_required(&mut tx, body.required)
        .await
        .map_err(internal("sign-in policy change"))?;
    tx.commit()
        .await
        .map_err(internal("sign-in policy change"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Only a current Admin can change the switch in either direction.
async fn check_policy_change(
    tx: &mut Transaction<'_>,
    caller: Option<&Session>,
    require: bool,
    passkeys: bool,
) -> ApiResult<()> {
    let admin = match caller {
        Some(session) => permissions::hold(tx, session, Action::Administer)
            .await
            .map_err(internal("sign-in caller"))?,
        None => false,
    };
    refuse(rules::require_sign_in(require, passkeys, admin))
}

fn refuse(refusal: Option<Refusal>) -> ApiResult<()> {
    match refusal {
        None => Ok(()),
        Some(Refusal::NotAdmin) => Err(ApiError::Status(StatusCode::FORBIDDEN)),
        Some(Refusal::NoPasskeys) => Err(ApiError::Conflict(
            "Passkeys need the workshop at an https address with a domain name, or at localhost.",
        )),
    }
}
