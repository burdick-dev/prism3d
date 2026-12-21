//! Checking a provider by asking for its list of models, as Open WebUI's Verify Connection does: a
//! provider is saved only once it answers with the key it would keep, and a connected one lists
//! its models for choosing one.

use super::http::NO_SETTINGS_KEY;
use super::http::refused;
use super::models;
use super::models::Asking;
use super::models::Model;
use super::provider::Kind;
use super::provider::Refusal;
use super::reach::Failure;
use super::store::Saved;
use crate::app::{AppState, SignedIn};
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::permissions::Action;

/// Where a provider is: a native provider, or an OpenAI-compatible address and whether the
/// person confirmed it on their network.
pub struct Target<'a> {
    pub kind: Kind,
    pub address: Option<(&'a str, bool)>,
}

impl<'a> Target<'a> {
    pub fn of(saved: &'a Saved) -> Self {
        Self {
            kind: saved.kind,
            address: saved
                .address
                .as_deref()
                .map(|address| (address, saved.confirmed_host.is_some())),
        }
    }
}

/// Whether the provider answers with `key`; its answer is not kept.
pub async fn connects(state: &AppState, target: &Target<'_>, key: Option<&str>) -> ApiResult<()> {
    listed(state, target, key).await.map(|_| ())
}

/// The models a connected provider offers, listed with its saved key or ChatGPT's sign-in.
pub async fn saved(state: &AppState, caller: &SignedIn, saved: &Saved) -> ApiResult<Vec<Model>> {
    let key = if saved.kind.signs_in() {
        let token = super::chatgpt::access_token(state, caller, saved).await?;
        caller
            .recheck_ingress(Action::Personal(caller.profile()))
            .await?;
        Some(token)
    } else {
        saved_key(state, saved)?
    };
    listed(state, &Target::of(saved), key.as_deref()).await
}

/// The saved key, opened; a key this server cannot open is a conflict its log explains.
pub fn saved_key(state: &AppState, saved: &Saved) -> ApiResult<Option<String>> {
    let Some(sealed) = saved.sealed_key.as_deref() else {
        return Ok(None);
    };
    state
        .settings_key
        .as_ref()
        .and_then(|vault| vault.open(saved.bound(), sealed))
        .map(Some)
        .ok_or(ApiError::Conflict(NO_SETTINGS_KEY))
}

async fn listed(state: &AppState, target: &Target<'_>, key: Option<&str>) -> ApiResult<Vec<Model>> {
    if target.kind.native() && key.is_none() {
        return Err(refused(Refusal::KeyNeeded));
    }
    let asking = Asking {
        kind: target.kind,
        address: target.address,
        key,
    };
    models::list(&state.ai_reach, &asking)
        .await
        .map_err(unreached)
}

fn unreached(failure: Failure) -> ApiError {
    ApiError::Upstream {
        code: failure.code(),
        reason: failure.message(),
    }
}
