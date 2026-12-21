//! A saved ChatGPT sign-in: its tokens, sealed with the settings key as a provider key is, and
//! refreshed when they are about to expire.

use axum::http::StatusCode;
use serde::Deserialize;
use serde::Serialize;
use sqlx::PgConnection;
use sqlx::types::chrono::Utc;

use super::store;
use super::tokens;
use super::tokens::Tokens;
use crate::ai::http::NO_SETTINGS_KEY;
use crate::ai::reach::Failure;
use crate::ai::store::Saved;
use crate::ai::vault::Bound;
use crate::app::{AppState, SignedIn};
use crate::error;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::permissions::Action;

/// How long before it expires an access token is refreshed.
const SECONDS_TO_SPARE: i64 = 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credential {
    pub client_id: String,
    pub access_token: String,
    pub refresh_token: String,
    /// When the access token expires, in seconds since 1970.
    pub expires_at: i64,
}

impl Credential {
    /// The sign-in `tokens` save, keeping `previous` refresh token when they bring no new one.
    pub fn of(client_id: &str, tokens: Tokens, previous: Option<&str>) -> Option<Self> {
        let refresh_token = tokens.refresh_token.or(previous.map(String::from))?;
        Some(Self {
            client_id: client_id.to_string(),
            access_token: tokens.access_token,
            refresh_token,
            expires_at: tokens.received + tokens.expires_in,
        })
    }

    fn fresh(&self) -> bool {
        self.expires_at - SECONDS_TO_SPARE > Utc::now().timestamp()
    }

    /// Sealed for the ChatGPT connection `bound`.
    pub fn sealed(&self, state: &AppState, bound: Bound) -> ApiResult<Vec<u8>> {
        let vault = state.settings_key.as_ref().ok_or(NO_SETTINGS_KEY_ERROR)?;
        let json = serde_json::to_string(self).map_err(error::internal("save a sign-in"))?;
        vault
            .seal(bound, &json)
            .ok_or_else(|| ApiError::internal("seal a sign-in", "sealing failed"))
    }

    fn opened(state: &AppState, bound: Bound, sealed: &[u8]) -> ApiResult<Self> {
        let json = state
            .settings_key
            .as_ref()
            .and_then(|vault| vault.open(bound, sealed))
            .ok_or(NO_SETTINGS_KEY_ERROR)?;
        serde_json::from_str(&json).map_err(error::internal("read a sign-in"))
    }
}

const NO_SETTINGS_KEY_ERROR: ApiError = ApiError::Conflict(NO_SETTINGS_KEY);

/// An access token for the connected ChatGPT provider, refreshed first if it is about to expire.
pub async fn access_token(state: &AppState, caller: &SignedIn, saved: &Saved) -> ApiResult<String> {
    let sealed = saved.sealed_key.as_deref().unwrap_or_default();
    let credential = Credential::opened(state, saved.bound(), sealed)?;
    if credential.fresh() {
        return Ok(credential.access_token);
    }
    refresh(state, caller, saved.bound()).await
}

/// Refreshes the saved sign-in while holding it, unless another request refreshed it meanwhile.
async fn refresh(state: &AppState, caller: &SignedIn, bound: Bound) -> ApiResult<String> {
    let mut change = state
        .pool
        .begin()
        .await
        .map_err(error::internal("refresh"))?;
    let held = held(state, &mut change, bound).await?;
    if held.fresh() {
        return Ok(held.access_token);
    }
    caller
        .recheck_ingress(Action::Personal(caller.profile()))
        .await?;
    let renewed = renewed(state, &held).await?;
    store::refreshed(&mut change, bound.id, &renewed.sealed(state, bound)?)
        .await
        .map_err(error::internal("save a sign-in"))?;
    change
        .commit()
        .await
        .map_err(error::internal("save a sign-in"))?;
    Ok(renewed.access_token)
}

/// The saved sign-in, held until `change` ends.
async fn held(state: &AppState, change: &mut PgConnection, bound: Bound) -> ApiResult<Credential> {
    let sealed = store::held(change, bound.id)
        .await
        .map_err(error::internal("hold a sign-in"))?
        .ok_or(ApiError::Status(StatusCode::NOT_FOUND))?;
    Credential::opened(state, bound, &sealed)
}

/// The sign-in with fresh tokens, keeping its refresh token when OpenAI sends no new one.
async fn renewed(state: &AppState, held: &Credential) -> ApiResult<Credential> {
    let refresh_token = held.refresh_token.as_str();
    let tokens = tokens::refresh(&state.ai_reach, &held.client_id, refresh_token)
        .await
        .map_err(unreached)?;
    Credential::of(&held.client_id, tokens, Some(refresh_token)).ok_or(unreached(Failure::Answer))
}

/// Revokes a removed ChatGPT provider's sign-in at OpenAI. It is already deleted here, so the log
/// says whether it was revoked, failed, or could not be tried, for the account holder to act on.
pub async fn revoke(state: &AppState, removed: &Saved) {
    let sealed = removed.sealed_key.as_deref().unwrap_or_default();
    let Ok(credential) = Credential::opened(state, removed.bound(), sealed) else {
        tracing::warn!("a removed ChatGPT sign-in was not revoked: this server cannot open it");
        return;
    };
    let (client_id, token) = (&credential.client_id, &credential.refresh_token);
    logged(tokens::revoke(&state.ai_reach, client_id, token).await);
}

fn logged(revoked: Result<(), Failure>) {
    match revoked {
        Ok(()) => tracing::info!("a removed ChatGPT sign-in was revoked at OpenAI"),
        Err(failure) => tracing::warn!(code = failure.code(), "revoking a ChatGPT sign-in failed"),
    }
}

pub fn unreached(failure: Failure) -> ApiError {
    ApiError::Upstream {
        code: failure.code(),
        reason: failure.message(),
    }
}
