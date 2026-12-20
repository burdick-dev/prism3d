//! Settings → AI providers' routes: listing the providers a profile may use, connecting one, and
//! changing or removing one. Only a signed-in profile reaches them, only for its own connections and
//! the workshop's, and none answers a key.

use axum::Json;
use axum::Router;
use axum::extract::FromRequestParts;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header;
use axum::http::request::Parts;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use axum::routing::put;
use serde::Serialize;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

use super::check;
use super::check::Target;
use super::key_check;
use super::provider;
use super::provider::Edit;
use super::provider::Form;
use super::provider::Kind;
use super::provider::Refusal;
use super::store;
use super::store::Outcome;
use super::store::Saved;
use super::store::Writing;
use super::vault::Bound;
use crate::app::AppState;
use crate::error;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::sign_in::current_profile;

const UNAUTHORIZED: ApiError = ApiError::Status(StatusCode::UNAUTHORIZED);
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

pub(super) const NO_SETTINGS_KEY: &str = "This server cannot keep a provider key: it has no settings key, or \
                               not the one saved keys were sealed with. Its log says which.";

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

/// The caller's profile, checked before a body is read. In a workshop open without sign-in, a
/// caller with no profile may not see or change the providers.
pub(super) struct SignedIn(pub Uuid);

impl FromRequestParts<AppState> for SignedIn {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        current_profile(state, &parts.headers)
            .await
            .map(Self)
            .ok_or(UNAUTHORIZED)
    }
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

async fn read(State(state): State<AppState>, SignedIn(profile): SignedIn) -> ApiResult {
    let saved = store::list(&state.pool, profile)
        .await
        .map_err(error::internal("read AI providers"))?;
    let keeps_keys = match state.settings_key.as_deref() {
        Some(key) => key_check::keeps_keys(&state.pool, key)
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
    SignedIn(profile): SignedIn,
    form: Result<Json<Form>, JsonRejection>,
) -> ApiResult {
    let Json(form) = form.map_err(|_| ApiError::Status(StatusCode::BAD_REQUEST))?;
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
    let owner = checked.owner(profile, sent_key(sent.key).is_some());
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
    let outcome = store::add(&state.pool, bound.id, &writing)
        .await
        .map_err(error::internal("add an AI provider"))?;
    Ok((StatusCode::CREATED, Json(saved(outcome)?)).into_response())
}

async fn change(
    State(state): State<AppState>,
    SignedIn(profile): SignedIn,
    Path(id): Path<Uuid>,
    form: Result<Json<Edit>, JsonRejection>,
) -> ApiResult {
    let Json(form) = form.map_err(|_| ApiError::Status(StatusCode::BAD_REQUEST))?;
    let current = editable(&state, profile, id, form.revision).await?;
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
    let outcome = store::change(&state.pool, profile, id, form.revision, &writing)
        .await
        .map_err(error::internal("change an AI provider"))?;
    Ok(Json(saved(outcome)?).into_response())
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
    SignedIn(profile): SignedIn,
    Path(id): Path<Uuid>,
) -> ApiResult {
    let saved = store::one(&state.pool, profile, id)
        .await
        .map_err(error::internal("read an AI provider"))?
        .ok_or(NOT_FOUND)?;
    let models = check::saved(&state, &saved).await?;
    Ok(Json(Offered { models }).into_response())
}

async fn remove(
    State(state): State<AppState>,
    SignedIn(profile): SignedIn,
    Path(id): Path<Uuid>,
) -> ApiResult {
    let removed = store::remove(&state.pool, profile, id)
        .await
        .map_err(error::internal("remove an AI provider"))?
        .ok_or(NOT_FOUND)?;
    if removed.kind.signs_in() {
        super::chatgpt::revoke(&state, &removed).await;
    }
    Ok(StatusCode::NO_CONTENT.into_response())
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

/// What a form sent, with the provider's kind.
struct Sent<'a> {
    kind: Kind,
    address: Option<&'a str>,
    confirmed_host: Option<&'a str>,
    key: Option<&'a str>,
}

/// A form whose kind and address met the rules.
struct Checked {
    kind: Kind,
    address: Option<provider::Address>,
}

impl Checked {
    fn of(sent: &Sent<'_>) -> ApiResult<Self> {
        let address =
            provider::address_for(sent.kind, sent.address, sent.confirmed_host).map_err(refused)?;
        Ok(Self {
            kind: sent.kind,
            address,
        })
    }

    /// Whom the connection belongs to: the workshop, for a confirmed local service with no key,
    /// else `profile`.
    fn owner(&self, profile: Uuid, keyed: bool) -> Option<Uuid> {
        (!self.shared(keyed)).then_some(profile)
    }

    /// Whether the connection would be the workshop's: a confirmed local service with no key.
    fn shared(&self, keyed: bool) -> bool {
        let confirmed = self
            .address
            .as_ref()
            .and_then(|address| address.confirmed.as_deref());
        store::for_workshop(self.kind, confirmed, keyed)
    }

    fn url(&self) -> Option<&str> {
        self.address.as_ref().map(|address| address.url.as_str())
    }

    fn target(&self) -> Target<'_> {
        Target {
            kind: self.kind,
            address: self
                .address
                .as_ref()
                .map(|address| (address.url.as_str(), address.confirmed.is_some())),
        }
    }

    fn writing<'a>(&'a self, state: &'a AppState, sealed: Option<&'a [u8]>) -> Writing<'a> {
        Writing {
            owner: None,
            kind: self.kind,
            address: self.url(),
            confirmed_host: self
                .address
                .as_ref()
                .and_then(|address| address.confirmed.as_deref()),
            sealed_key: sealed,
            sealed_by: sealed.and(state.settings_key.as_deref()),
            keeps_key: false,
        }
    }
}

/// The key an edit is checked with: the saved one when it keeps it, else the one it sent.
fn edit_key(
    state: &AppState,
    current: &Saved,
    sent: &Sent<'_>,
    keeps_key: bool,
) -> ApiResult<Option<String>> {
    if keeps_key {
        check::saved_key(state, current)
    } else {
        new_key(sent)
    }
}

/// The form's new key, as the provider is sent it; none when it sent none.
fn new_key(sent: &Sent<'_>) -> ApiResult<Option<String>> {
    sent_key(sent.key)
        .map(provider::key)
        .transpose()
        .map_err(refused)
}

/// The form's new key, sealed for the connection `bound`; none when it sent none.
fn sealed(state: &AppState, bound: Bound, sent: &Sent<'_>) -> ApiResult<Option<Vec<u8>>> {
    sent_key(sent.key)
        .map(|new| seal(state, bound, new))
        .transpose()
}

pub(super) fn saved(outcome: Outcome) -> ApiResult<Summary> {
    match outcome {
        Outcome::Saved(saved) => Ok(Summary::from(saved)),
        Outcome::Missing => Err(NOT_FOUND),
        Outcome::Duplicate => Err(ApiError::Conflict(DUPLICATE)),
        Outcome::KeyNeeded => Err(refused(Refusal::KeyNeeded)),
        Outcome::KeyMismatch => Err(ApiError::Conflict(NO_SETTINGS_KEY)),
        Outcome::Changed => Err(CHANGED),
    }
}

fn seal(state: &AppState, bound: Bound, new: &str) -> ApiResult<Vec<u8>> {
    let key = provider::key(new).map_err(refused)?;
    let vault = state
        .settings_key
        .as_ref()
        .ok_or(ApiError::Conflict(NO_SETTINGS_KEY))?;
    vault.seal(bound, &key).ok_or_else(|| {
        tracing::error!("sealing an AI provider key failed");
        ApiError::Internal
    })
}
