//! Checking a provider before it is saved, by listing its models with the key the form sent, or
//! the one saved for the same kind of provider at the same address. A failure changes nothing.

use super::http::refused;
use super::http::sent_key;
use super::models;
use super::models::Asking;
use super::models::Model;
use super::provider;
use super::provider::Address;
use super::provider::Kind;
use super::provider::Refusal;
use super::reach::Failure;
use super::store;
use super::store::Saved;
use super::store::Scope;
use crate::app::AppState;
use crate::error;
use crate::error::ApiError;
use crate::error::ApiResult;

/// The provider a form names, for the scope it would be saved in.
pub struct Target<'a> {
    pub scope: Scope,
    pub kind: Kind,
    pub address: Option<&'a Address>,
    pub sent_key: Option<&'a str>,
}

/// The models the provider offers. A native provider needs a key, sent or saved.
pub async fn models(state: &AppState, target: &Target<'_>) -> ApiResult<Vec<Model>> {
    listed(state, target).await.map(|(models, _)| models)
}

/// Whether the provider answers, and offers `model`; answers the saved key it was checked with,
/// sealed, if it used one.
pub async fn offers(
    state: &AppState,
    target: &Target<'_>,
    model: &str,
) -> ApiResult<Option<Vec<u8>>> {
    let (offered, checked_key) = listed(state, target).await?;
    offered
        .iter()
        .any(|offered| offered.id == model)
        .then_some(checked_key)
        .ok_or(refused(Refusal::NotOffered))
}

async fn listed(state: &AppState, target: &Target<'_>) -> ApiResult<(Vec<Model>, Option<Vec<u8>>)> {
    let (key, checked_key) = key_for(state, target).await?;
    if target.kind.native() && key.is_none() {
        return Err(refused(Refusal::KeyNeeded));
    }
    let asking = Asking {
        kind: target.kind,
        address: target
            .address
            .map(|address| (address.url.as_str(), address.confirmed.is_some())),
        key: key.as_deref(),
    };
    let models = models::list(&state.ai_reach, &asking)
        .await
        .map_err(unreached)?;
    Ok((models, checked_key))
}

fn unreached(failure: Failure) -> ApiError {
    ApiError::Upstream {
        code: failure.code(),
        reason: failure.message(),
    }
}

/// The key to list with, and, when it is the saved one, that key as sealed.
async fn key_for(
    state: &AppState,
    target: &Target<'_>,
) -> ApiResult<(Option<String>, Option<Vec<u8>>)> {
    if let Some(sent) = sent_key(target.sent_key) {
        return provider::key(sent)
            .map(|key| (Some(key), None))
            .map_err(refused);
    }
    let saved = store::read(&state.pool, target.scope)
        .await
        .map_err(error::internal("read AI provider"))?;
    let opened = saved.and_then(|saved| {
        let key = opened(state, target, &saved)?;
        Some((key, saved.sealed_key?))
    });
    Ok(opened.map_or((None, None), |(key, sealed)| (Some(key), Some(sealed))))
}

/// The saved key, opened, when it was saved for this kind of provider at this address.
fn opened(state: &AppState, target: &Target<'_>, saved: &Saved) -> Option<String> {
    let address = target.address.map(|address| address.url.as_str());
    (saved.kind == target.kind && saved.address.as_deref() == address).then_some(())?;
    let sealed = saved.sealed_key.as_deref()?;
    state
        .settings_key
        .as_ref()?
        .open(target.scope, target.kind, sealed)
}
