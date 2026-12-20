//! Checking a provider by listing its models: a form's provider with the key it sent, before it is
//! connected, or a connected provider with its saved key. Nothing is saved either way.

use uuid::Uuid;

use super::http::NO_SETTINGS_KEY;
use super::http::refused;
use super::http::sent_key;
use super::models;
use super::models::Asking;
use super::models::Model;
use super::provider;
use super::provider::Form;
use super::provider::Kind;
use super::provider::Refusal;
use super::reach::Failure;
use super::store::Saved;
use crate::app::AppState;
use crate::error::ApiError;
use crate::error::ApiResult;

/// The models the provider a form names offers, listed with the key the form sent.
pub async fn form(state: &AppState, form: &Form) -> ApiResult<Vec<Model>> {
    let address = provider::address_for(
        form.kind,
        form.address.as_deref(),
        form.confirmed_host.as_deref(),
    )
    .map_err(refused)?;
    let key = sent_key(form.key.as_deref())
        .map(provider::key)
        .transpose()
        .map_err(refused)?;
    let address = address
        .as_ref()
        .map(|address| (address.url.as_str(), address.confirmed.is_some()));
    listed(state, form.kind, address, key.as_deref()).await
}

/// The models a connected provider offers, listed with its saved key.
pub async fn saved(state: &AppState, saved: &Saved) -> ApiResult<Vec<Model>> {
    let key = saved_key(state, saved)?;
    let address = saved
        .address
        .as_deref()
        .map(|address| (address, saved.confirmed_host.is_some()));
    listed(state, saved.kind, address, key.as_deref()).await
}

/// The saved key, opened; a key this server cannot open is a conflict its log explains.
fn saved_key(state: &AppState, saved: &Saved) -> ApiResult<Option<String>> {
    let Some(sealed) = saved.sealed_key.as_deref() else {
        return Ok(None);
    };
    opened(state, saved.id, saved.kind, sealed)
        .map(Some)
        .ok_or(ApiError::Conflict(NO_SETTINGS_KEY))
}

fn opened(state: &AppState, id: Uuid, kind: Kind, sealed: &[u8]) -> Option<String> {
    state.settings_key.as_ref()?.open(id, kind, sealed)
}

async fn listed(
    state: &AppState,
    kind: Kind,
    address: Option<(&str, bool)>,
    key: Option<&str>,
) -> ApiResult<Vec<Model>> {
    if kind.native() && key.is_none() {
        return Err(refused(Refusal::KeyNeeded));
    }
    let asking = Asking { kind, address, key };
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
