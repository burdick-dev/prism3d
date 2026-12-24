//! Settings → AI providers' routes: listing the providers a profile may use, connecting one, and
//! changing or removing one. Only a signed-in profile reaches them, only for its own connections and
//! the workshop's, and none answers a key.

use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use axum::routing::put;
use serde::Serialize;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

use super::check;
use super::key_check;
use super::provider::Edit;
use super::provider::Form;
use super::provider::Kind;
use super::provider::Refusal;
use super::store;
use super::store::Outcome;
use super::store::Saved;
use super::store::Writing;
use super::vault::Bound;
use crate::app::{AppState, SignedIn};
use crate::error;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::permissions::Action;
use sent::Checked;
use sent::Sent;
use sent::edit_key;
use sent::new_key;
use sent::sealed;

mod sent;

const NOT_FOUND: ApiError = ApiError::Status(StatusCode::NOT_FOUND);

const CHANGED: ApiError = ApiError::CodedConflict {
    code: "provider_changed",
    reason: "This provider was changed while you were editing it. Check it and save again.",
};

const DUPLICATE: &str = "This provider is already connected at this address.";

/// Who may use a connection is fixed when it is connected.
const SCOPE: ApiError = ApiError::Refused(
    "This would change who can use the connection. Connect a new one instead: a local service with \
     no key is shared with the workshop, and any other connection is yours alone.",
);

/// ChatGPT is connected, and changed, by signing in; never by a form with a key.
const SIGNS_IN: ApiError = ApiError::Refused("Connect ChatGPT by signing in with ChatGPT.");

const NO_SETTINGS_KEY: &str = "This server cannot keep a provider key: it has no settings key, or \
    not the one saved keys were sealed with. An Admin can fix this; the server’s log says which. \
    A shared local service that needs no key still works.";

pub(super) const NO_SETTINGS_KEY_CODE: &str = "no_settings_key";
pub(super) const NO_SETTINGS_KEY_ERROR: ApiError = ApiError::CodedConflict {
    code: NO_SETTINGS_KEY_CODE,
    reason: NO_SETTINGS_KEY,
};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/ai/providers", get(read).post(add))
        .route("/api/ai/providers/{id}", put(change).delete(remove))
        .route("/api/ai/providers/{id}/models", get(saved_models))
}

/// No reply about providers or models is cached, a refusal included.
pub(super) async fn no_store(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// A key the form sent; a blank one, like one left out, keeps the saved key.
pub(super) fn sent_key(key: Option<&str>) -> Option<&str> {
    key.filter(|key| !key.trim().is_empty())
}

/// A provider as Settings shows it: never its key, only whether it has one.
#[derive(Serialize)]
pub(super) struct Summary {
    id: Uuid,
    kind: Kind,
    address: Option<String>,
    confirmed_host: Option<String>,
    has_key: bool,
    /// Whether it is the workshop's, for every profile, rather than the caller's own.
    shared: bool,
    updated_at: DateTime<Utc>,
}

impl From<Saved> for Summary {
    fn from(saved: Saved) -> Self {
        Self {
            id: saved.id,
            kind: saved.kind,
            address: saved.address,
            confirmed_host: saved.confirmed_host,
            has_key: saved.sealed_key.is_some(),
            shared: saved.owner.is_none(),
            updated_at: saved.updated_at,
        }
    }
}

#[derive(Serialize)]
struct Providers {
    providers: Vec<Summary>,
    /// Whether this server can keep a key now: it has the settings key saved keys were sealed with.
    keeps_keys: bool,
}

async fn read(State(state): State<AppState>, caller: SignedIn) -> ApiResult {
    let saved = store::list(&state.pool, caller.profile())
        .await
        .map_err(error::internal("read AI providers"))?;
    let keeps_keys = match state.settings_key.as_deref() {
        Some(key) => key_check::keeps_host_keys(&state.pool, key)
            .await
            .map_err(error::internal("check the settings key"))?,
        None => false,
    };
    let providers = Providers {
        providers: saved.into_iter().map(Summary::from).collect(),
        keeps_keys,
    };
    Ok(Json(providers).into_response())
}

async fn add(
    State(state): State<AppState>,
    caller: SignedIn,
    form: Result<Json<Form>, JsonRejection>,
) -> ApiResult {
    let Json(form) = form.map_err(error::unread_body)?;
    if form.kind.signs_in() {
        return Err(SIGNS_IN);
    }
    let sent = Sent {
        kind: form.kind,
        address: form.address.as_deref(),
        confirmed_host: form.confirmed_host.as_deref(),
        key: form.key.as_deref(),
    };
    let checked = Checked::of(&sent)?;
    let owner = checked.owner(caller.profile(), sent_key(sent.key).is_some());
    let action = provider_write(owner);
    let mut permission = caller.begin(&state.pool, action).await?;
    let bound = Bound {
        id: Uuid::new_v4(),
        owner,
        kind: sent.kind,
    };
    let sealed = sealed(&state, bound, &sent)?;
    let key = new_key(&sent)?;
    check::connects(&state, &checked.target(), key.as_deref()).await?;
    let writing = Writing {
        owner,
        ..checked.writing(&state, sealed.as_deref())
    };
    let outcome = store::add(&mut permission, bound.id, &writing)
        .await
        .map_err(error::internal("add an AI provider"))?;
    let summary = saved(outcome)?;
    caller.commit(permission, action).await?;
    Ok((StatusCode::CREATED, Json(summary)).into_response())
}

async fn change(
    State(state): State<AppState>,
    caller: SignedIn,
    Path(id): Path<Uuid>,
    form: Result<Json<Edit>, JsonRejection>,
) -> ApiResult {
    let Json(form) = form.map_err(error::unread_body)?;
    let profile = caller.profile();
    let current = editable(&state, profile, id, form.revision).await?;
    let action = provider_write(current.owner);
    let mut permission = caller.begin(&state.pool, action).await?;
    let sent = Sent {
        kind: current.kind,
        address: form.address.as_deref(),
        confirmed_host: form.confirmed_host.as_deref(),
        key: form.key.as_deref(),
    };
    let checked = Checked::of(&sent)?;
    let sealed = sealed(&state, current.bound(), &sent)?;
    let keeps_key = sealed.is_none() && current.address.as_deref() == checked.url();
    same_scope(&checked, &current, sealed.is_some(), keeps_key)?;
    let key = edit_key(&state, &current, &sent, keeps_key)?;
    check::connects(&state, &checked.target(), key.as_deref()).await?;
    let writing = Writing {
        keeps_key,
        ..checked.writing(&state, sealed.as_deref())
    };
    let outcome = store::change(&mut permission, profile, id, form.revision, &writing)
        .await
        .map_err(error::internal("change an AI provider"))?;
    let summary = saved(outcome)?;
    caller.commit(permission, action).await?;
    Ok(Json(summary).into_response())
}

/// An edit leaves a connection with whoever could use it: the workshop's stays a local service with
/// no key, and a profile's own never becomes one.
fn same_scope(checked: &Checked, current: &Saved, new_key: bool, keeps_key: bool) -> ApiResult<()> {
    let keyed = new_key || (keeps_key && current.sealed_key.is_some());
    match checked.shared(keyed) == current.owner.is_none() {
        true => Ok(()),
        false => Err(SCOPE),
    }
}

/// The provider an edit changes, if the form was read from it as it is now.
async fn editable(
    state: &AppState,
    profile: Uuid,
    id: Uuid,
    revision: DateTime<Utc>,
) -> ApiResult<Saved> {
    let current = store::one(&state.pool, profile, id)
        .await
        .map_err(error::internal("read an AI provider"))?
        .ok_or(NOT_FOUND)?;
    match current {
        current if current.kind.signs_in() => Err(SIGNS_IN),
        current if current.updated_at == revision => Ok(current),
        _ => Err(CHANGED),
    }
}

/// The models a provider offers, as Settings lists them to choose from.
#[derive(Serialize)]
struct Offered {
    models: Vec<super::models::Model>,
}

/// The models a connected provider offers.
async fn saved_models(
    State(state): State<AppState>,
    caller: SignedIn,
    Path(id): Path<Uuid>,
) -> ApiResult {
    let saved = store::one(&state.pool, caller.profile(), id)
        .await
        .map_err(error::internal("read an AI provider"))?
        .ok_or(NOT_FOUND)?;
    let models = check::saved(&state, &caller, &saved).await?;
    Ok(Json(Offered { models }).into_response())
}

async fn remove(
    State(state): State<AppState>,
    caller: SignedIn,
    Path(id): Path<Uuid>,
) -> ApiResult {
    let profile = caller.profile();
    let current = store::one(&state.pool, profile, id)
        .await
        .map_err(error::internal("read AI provider ownership"))?
        .ok_or(NOT_FOUND)?;
    let action = provider_write(current.owner);
    let mut permission = caller.begin(&state.pool, action).await?;
    let removed = store::remove(&mut permission, profile, id)
        .await
        .map_err(error::internal("remove an AI provider"))?
        .ok_or(NOT_FOUND)?;
    caller.commit(permission, action).await?;
    if removed.kind.signs_in() {
        super::chatgpt::revoke(&state, &removed).await;
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// A shared service can be used by Members but only configured by Admins.
/// The owner is immutable; personal connections remain filtered by the store.
fn provider_write(owner: Option<Uuid>) -> Action {
    owner.map_or(Action::Administer, Action::Personal)
}

/// A host on the network the person has not confirmed is a conflict the page answers by asking;
/// any other refusal is shown as it is.
pub(super) fn refused(refusal: Refusal) -> ApiError {
    match refusal {
        Refusal::ConfirmHost => ApiError::CodedConflict {
            code: "confirm_host",
            reason: refusal.message(),
        },
        other => ApiError::Refused(other.message()),
    }
}

pub(super) fn saved(outcome: Outcome) -> ApiResult<Summary> {
    match outcome {
        Outcome::Saved(saved) => Ok(Summary::from(saved)),
        Outcome::Missing => Err(NOT_FOUND),
        Outcome::Duplicate => Err(ApiError::Conflict(DUPLICATE)),
        Outcome::KeyNeeded => Err(refused(Refusal::KeyNeeded)),
        Outcome::KeyMismatch => Err(NO_SETTINGS_KEY_ERROR),
        Outcome::Changed => Err(CHANGED),
    }
}
