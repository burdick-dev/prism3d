//! Settings → AI provider's routes: reading the server default and your own, and saving or
//! removing either. Only a signed-in profile reaches them, and none answers a key.

use axum::Json;
use axum::Router;
use axum::extract::FromRequestParts;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::http::header;
use axum::http::request::Parts;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::routing::put;
use serde::Serialize;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

use super::provider;
use super::provider::Address;
use super::provider::Form;
use super::provider::Kind;
use super::provider::Refusal;
use super::store;
use super::store::Saved;
use super::store::Scope;
use super::store::Writing;
use crate::app::AppState;
use crate::error;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::sign_in::current_profile;

const UNAUTHORIZED: ApiError = ApiError::Status(StatusCode::UNAUTHORIZED);

const NO_SETTINGS_KEY: &str = "This server has no settings key, so it cannot keep a provider key. \
                               Set PRISM3D_SETTINGS_KEY_FILE.";

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/ai/providers", get(read))
        .route(
            "/api/ai/providers/server",
            put(save_server).delete(remove_server),
        )
        .route("/api/ai/providers/mine", put(save_mine).delete(remove_mine))
}

/// The caller's profile, checked before a body is read. In a workshop open without sign-in, a
/// caller with no profile has no provider of their own and may not set the server's.
struct SignedInProfile(Uuid);

impl FromRequestParts<AppState> for SignedInProfile {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        current_profile(state, &parts.headers)
            .await
            .map(Self)
            .ok_or(UNAUTHORIZED)
    }
}

/// A saved provider as Settings shows it: never its key, only whether it has one.
#[derive(Serialize)]
struct Summary {
    kind: Kind,
    model: String,
    address: Option<String>,
    confirmed_host: Option<String>,
    has_key: bool,
    updated_at: DateTime<Utc>,
}

impl From<Saved> for Summary {
    fn from(saved: Saved) -> Self {
        Self {
            kind: saved.kind,
            model: saved.model,
            address: saved.address,
            confirmed_host: saved.confirmed_host,
            has_key: saved.sealed_key.is_some(),
            updated_at: saved.updated_at,
        }
    }
}

#[derive(Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Used {
    Mine,
    Server,
}

#[derive(Serialize)]
struct Providers {
    server: Option<Summary>,
    mine: Option<Summary>,
    /// Which one your requests use: your own, else the server default; none turns AI off.
    used: Option<Used>,
    /// Whether this server can keep a key: it has a settings key.
    keeps_keys: bool,
}

async fn read(
    State(state): State<AppState>,
    SignedInProfile(profile): SignedInProfile,
) -> ApiResult {
    answer(&state, profile).await
}

async fn answer(state: &AppState, profile: Uuid) -> ApiResult {
    let server = store::read(&state.pool, Scope::Server)
        .await
        .map_err(error::internal("read the server's AI provider"))?;
    let mine = store::read(&state.pool, Scope::Profile(profile))
        .await
        .map_err(error::internal("read a profile's AI provider"))?;
    let used = match (&mine, &server) {
        (Some(_), _) => Some(Used::Mine),
        (None, Some(_)) => Some(Used::Server),
        (None, None) => None,
    };
    let providers = Providers {
        server: server.map(Summary::from),
        mine: mine.map(Summary::from),
        used,
        keeps_keys: state.settings_key.is_some(),
    };
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(providers)).into_response())
}

async fn save_server(
    State(state): State<AppState>,
    SignedInProfile(profile): SignedInProfile,
    form: Result<Json<Form>, JsonRejection>,
) -> ApiResult {
    save(&state, Scope::Server, form).await?;
    answer(&state, profile).await
}

async fn save_mine(
    State(state): State<AppState>,
    SignedInProfile(profile): SignedInProfile,
    form: Result<Json<Form>, JsonRejection>,
) -> ApiResult {
    save(&state, Scope::Profile(profile), form).await?;
    answer(&state, profile).await
}

async fn remove_server(
    State(state): State<AppState>,
    SignedInProfile(profile): SignedInProfile,
) -> ApiResult {
    remove(&state, Scope::Server).await?;
    answer(&state, profile).await
}

async fn remove_mine(
    State(state): State<AppState>,
    SignedInProfile(profile): SignedInProfile,
) -> ApiResult {
    remove(&state, Scope::Profile(profile)).await?;
    answer(&state, profile).await
}

async fn remove(state: &AppState, scope: Scope) -> ApiResult<()> {
    store::remove(&state.pool, scope)
        .await
        .map_err(error::internal("remove AI provider"))?;
    Ok(())
}

/// A host on the network the person has not confirmed is a conflict the page answers by asking;
/// any other refusal is shown as it is.
fn refused(refusal: Refusal) -> ApiError {
    match refusal {
        Refusal::ConfirmHost => ApiError::CodedConflict {
            code: "confirm_host",
            reason: refusal.message(),
        },
        other => ApiError::Refused(other.message()),
    }
}

async fn save(
    state: &AppState,
    scope: Scope,
    form: Result<Json<Form>, JsonRejection>,
) -> ApiResult<()> {
    let Json(form) = form.map_err(|_| ApiError::Status(StatusCode::BAD_REQUEST))?;
    let model = provider::model(&form.model).map_err(refused)?;
    let address = provider::address_for(
        form.kind,
        form.address.as_deref(),
        form.confirmed_host.as_deref(),
    )
    .map_err(refused)?;
    let saved = store::read(&state.pool, scope)
        .await
        .map_err(error::internal("read AI provider"))?;
    let sealed = sealed_key(state, scope, &form, kept(saved, &form, address.as_ref()))?;
    let writing = Writing {
        kind: form.kind,
        model: &model,
        address: address.as_ref().map(|address| address.url.as_str()),
        confirmed_host: address
            .as_ref()
            .and_then(|address| address.confirmed.as_deref()),
        sealed_key: sealed.as_deref(),
    };
    store::save(&state.pool, scope, &writing)
        .await
        .map_err(error::internal("save AI provider"))
}

/// The saved key, when it still applies: the same kind of provider at the same address, so a key
/// is never sent somewhere it was not saved for.
fn kept(saved: Option<Saved>, form: &Form, address: Option<&Address>) -> Option<Vec<u8>> {
    let saved = saved?;
    let address = address.map(|address| address.url.as_str());
    let same = saved.kind == form.kind && saved.address.as_deref() == address;
    same.then_some(saved.sealed_key).flatten()
}

/// The key to keep: a new one sealed, or the saved one. A native provider needs one.
fn sealed_key(
    state: &AppState,
    scope: Scope,
    form: &Form,
    kept: Option<Vec<u8>>,
) -> ApiResult<Option<Vec<u8>>> {
    let sealed = match &form.key {
        Some(new) => Some(seal(state, scope, form.kind, new)?),
        None => kept,
    };
    if form.kind != Kind::OpenaiCompatible && sealed.is_none() {
        return Err(refused(Refusal::KeyNeeded));
    }
    Ok(sealed)
}

fn seal(state: &AppState, scope: Scope, kind: Kind, new: &str) -> ApiResult<Vec<u8>> {
    let key = provider::key(new).map_err(refused)?;
    let vault = state
        .settings_key
        .as_ref()
        .ok_or(ApiError::Conflict(NO_SETTINGS_KEY))?;
    vault.seal(scope, kind, &key).ok_or_else(|| {
        tracing::error!("sealing an AI provider key failed");
        ApiError::Internal
    })
}
