//! Connecting ChatGPT (ADR 0027): each person signs in with their own ChatGPT plan, instead of a key.
//! Starting a sign-in gives the address that opens it; finishing takes the address the browser was
//! sent to, redeems it, checks the plan lists its models, and only then saves the sign-in.

mod credential;
mod sign_in;
mod store;
mod tokens;

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::post;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use credential::Credential;
pub use credential::access_token;
pub use credential::revoke;
use credential::unreached;
use sign_in::Callback;
use sign_in::Pending;
use sign_in::Refusal;
use sign_in::Replacing;
use store::Saving;
use tokens::Grant;
use tokens::SignInFailure;

use super::http::NO_SETTINGS_KEY;
use super::http::Summary;
use super::http::saved;
use super::models;
use super::models::Asking;
use super::provider::Kind;
use super::store::Writing;
use super::vault::Bound;
use crate::app::{AppState, SignedIn};
use crate::error;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::permissions::Action;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/ai/chatgpt/sign-in", post(start))
        .route("/api/ai/chatgpt/sign-in/finish", post(finish))
}

#[derive(Serialize)]
struct Started {
    /// The address that opens ChatGPT's sign-in, in a new tab.
    address: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    /// The connection the sign-in replaces, as the person saw it; none to connect ChatGPT.
    #[serde(default)]
    replacing: Option<Replacing>,
}

/// Starts a sign-in. Without a settings key nothing could be saved, so none starts.
async fn start(
    State(state): State<AppState>,
    caller: SignedIn,
    form: Result<Json<Start>, JsonRejection>,
) -> ApiResult {
    let Json(form) = form.map_err(|_| ApiError::Status(StatusCode::BAD_REQUEST))?;
    state
        .settings_key
        .as_ref()
        .ok_or(ApiError::Conflict(NO_SETTINGS_KEY))?;
    let profile = caller.profile();
    caller.recheck_ingress(Action::Personal(profile)).await?;
    let host = store::host(&state.pool)
        .await
        .map_err(error::internal("read the ChatGPT host"))?;
    let pending = Pending::new(&host, form.replacing);
    store::begin(&state.pool, profile, &pending)
        .await
        .map_err(error::internal("start a ChatGPT sign-in"))?;
    let address = sign_in::authorize_url(&state.ai_reach.endpoints.chatgpt_auth, &host, &pending)
        .ok_or_else(|| ApiError::internal("open a ChatGPT sign-in", "no address"))?;
    Ok(Json(Started { address }).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Finish {
    /// The address of the page that didn't load, as the person pasted it.
    address: String,
}

/// Finishes a sign-in from the address the browser was sent to. ChatGPT is connected, or its sign-in
/// replaced, only once the plan lists its models.
async fn finish(
    State(state): State<AppState>,
    caller: SignedIn,
    form: Result<Json<Finish>, JsonRejection>,
) -> ApiResult {
    let Json(form) = form.map_err(|_| ApiError::Status(StatusCode::BAD_REQUEST))?;
    let profile = caller.profile();
    let action = Action::Personal(profile);
    caller.recheck_ingress(action).await?;
    let (pending, credential) = redeemed(&state, profile, &form.address).await?;
    caller.recheck_ingress(action).await?;
    listed(&state, &credential.access_token).await?;
    // Revalidate after the two external requests, not while holding a lock over them.
    let mut change = caller.begin(&state.pool, action).await?;
    let response = saved_sign_in(&state, profile, &pending, &credential, &mut change).await?;
    caller.commit(change, action).await?;
    Ok(response)
}

/// The sign-in `profile` started that the pasted address finishes, and the sign-in it redeems.
async fn redeemed(
    state: &AppState,
    profile: Uuid,
    address: &str,
) -> ApiResult<(Pending, Credential)> {
    let callback = sign_in::callback(address).map_err(Refusal::error)?;
    let (pending, client_id) = taken(state, profile, &callback).await?;
    let grant = Grant {
        client_id: &client_id,
        code: &callback.code,
        verifier: &pending.verifier,
        nonce: &pending.nonce,
    };
    let tokens = match tokens::redeem(&state.ai_reach, &grant).await {
        Ok(tokens) => tokens,
        Err(SignInFailure::Refusal(refusal)) => return Err(refusal.error()),
        Err(SignInFailure::Reach(failure)) => return Err(unreached(failure)),
    };
    let credential = Credential::of(&client_id, tokens, None).ok_or(Refusal::Refused.error())?;
    Ok((pending, credential))
}

/// The sign-in `profile` started that the address finishes, and its client id. An address missing
/// its client id leaves the sign-in to be finished with the whole address; one that checks out
/// takes it, once. Another profile's sign-in reads as expired, as if there were none.
async fn taken(
    state: &AppState,
    profile: Uuid,
    callback: &Callback,
) -> ApiResult<(Pending, String)> {
    let pending = store::find(&state.pool, profile, &callback.state)
        .await
        .map_err(error::internal("finish a ChatGPT sign-in"))?
        .ok_or(Refusal::Expired.error())?;
    let client_id = sign_in::client_id(&pending, callback).map_err(Refusal::error)?;
    let taken = store::take(&state.pool, profile, &callback.state)
        .await
        .map_err(error::internal("finish a ChatGPT sign-in"))?;
    match taken {
        true => Ok((pending, client_id)),
        false => Err(Refusal::Expired.error()),
    }
}

/// The plan answers with its models: it can be used, and its usage is not used up.
async fn listed(state: &AppState, access_token: &str) -> ApiResult<()> {
    let asking = Asking {
        kind: Kind::Chatgpt,
        address: None,
        key: Some(access_token),
    };
    models::list(&state.ai_reach, &asking)
        .await
        .map(|_| ())
        .map_err(unreached)
}

/// Saves the sign-in as `profile`'s own: ChatGPT is connected where it had none, or the connection
/// the person started from is replaced, if it is still as they saw it.
async fn saved_sign_in(
    state: &AppState,
    profile: Uuid,
    pending: &Pending,
    credential: &Credential,
    change: &mut sqlx::PgConnection,
) -> ApiResult {
    let id = pending
        .replaces
        .map_or_else(Uuid::new_v4, |replacing| replacing.id);
    let bound = Bound {
        id,
        owner: Some(profile),
        kind: Kind::Chatgpt,
    };
    let sealed = credential.sealed(state, bound)?;
    let writing = Writing {
        owner: Some(profile),
        kind: Kind::Chatgpt,
        address: None,
        confirmed_host: None,
        sealed_key: Some(&sealed),
        sealed_by: state.settings_key.as_deref(),
        keeps_key: false,
    };
    let saving = Saving {
        id,
        owner: profile,
        replaces: pending.replaces.map(|replacing| replacing.revision),
        client_id: &credential.client_id,
        writing: &writing,
    };
    let outcome = store::save(change, &saving)
        .await
        .map_err(error::internal("save a ChatGPT sign-in"))?;
    let status = pending
        .replaces
        .map_or(StatusCode::CREATED, |_| StatusCode::OK);
    let summary: Summary = saved(outcome)?;
    Ok((status, Json(summary)).into_response())
}
