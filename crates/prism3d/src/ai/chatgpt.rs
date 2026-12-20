//! Connecting ChatGPT (ADR 0027): signing in with ChatGPT, once for the workshop, instead of a key.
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
use sign_in::Pending;
use sign_in::Refusal;
use tokens::Grant;
use tokens::SignInFailure;
use tokens::Tokens;

use super::http::NO_SETTINGS_KEY;
use super::http::SignedIn;
use super::http::Summary;
use super::http::saved;
use super::models;
use super::models::Asking;
use super::provider::Kind;
use super::store::Writing;
use crate::app::AppState;
use crate::error;
use crate::error::ApiError;
use crate::error::ApiResult;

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

/// Starts a sign-in. Without a settings key nothing could be saved, so none starts.
async fn start(State(state): State<AppState>, SignedIn: SignedIn) -> ApiResult {
    state
        .settings_key
        .as_ref()
        .ok_or(ApiError::Conflict(NO_SETTINGS_KEY))?;
    let host = store::host(&state.pool)
        .await
        .map_err(error::internal("read the ChatGPT host"))?;
    let pending = Pending::new(&host);
    store::begin(&state.pool, &pending)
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
    SignedIn: SignedIn,
    form: Result<Json<Finish>, JsonRejection>,
) -> ApiResult {
    let Json(form) = form.map_err(|_| ApiError::Status(StatusCode::BAD_REQUEST))?;
    let (client_id, tokens) = redeemed(&state, &form.address).await?;
    listed(&state, &tokens.access_token).await?;
    store::issued(&state.pool, &client_id)
        .await
        .map_err(error::internal("keep the ChatGPT client id"))?;
    let credential = Credential::of(&client_id, tokens, None).ok_or(Refusal::Refused.error())?;
    saved_sign_in(&state, &credential).await
}

/// The client id and tokens the pasted address redeems.
async fn redeemed(state: &AppState, address: &str) -> ApiResult<(String, Tokens)> {
    let callback = sign_in::callback(address).map_err(Refusal::error)?;
    let pending = store::take(&state.pool, &callback.state)
        .await
        .map_err(error::internal("finish a ChatGPT sign-in"))?
        .ok_or(Refusal::Expired.error())?;
    let client_id = sign_in::client_id(&pending, &callback).map_err(Refusal::error)?;
    let grant = Grant {
        client_id: &client_id,
        code: &callback.code,
        verifier: &pending.verifier,
        nonce: &pending.nonce,
    };
    match tokens::redeem(&state.ai_reach, &grant).await {
        Ok(tokens) => Ok((client_id, tokens)),
        Err(SignInFailure::Refusal(refusal)) => Err(refusal.error()),
        Err(SignInFailure::Reach(failure)) => Err(unreached(failure)),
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

/// Saves the sign-in: ChatGPT is connected, or the sign-in it has is replaced.
async fn saved_sign_in(state: &AppState, credential: &Credential) -> ApiResult {
    let connected = store::connected(&state.pool)
        .await
        .map_err(error::internal("read the ChatGPT provider"))?;
    let id = connected.unwrap_or_else(Uuid::new_v4);
    let sealed = credential.sealed(state, id)?;
    let writing = Writing {
        kind: Kind::Chatgpt,
        address: None,
        confirmed_host: None,
        sealed_key: Some(&sealed),
        sealed_by: state.settings_key.as_deref(),
        keeps_key: false,
    };
    let outcome = super::store::sign_in(&state.pool, id, &writing)
        .await
        .map_err(error::internal("save a ChatGPT sign-in"))?;
    let status = connected.map_or(StatusCode::CREATED, |_| StatusCode::OK);
    let summary: Summary = saved(outcome)?;
    Ok((status, Json(summary)).into_response())
}
