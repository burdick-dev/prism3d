//! The sign-in section of settings: identity providers and whether sign-in is required.
//! Every route here needs a session while sign-in is required; the router checks that.

use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::routing::get;
use axum::routing::post;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use super::cookie::Session;
use super::passkey_store::hold_way;
use super::policy;
use super::preset::Preset;
use super::preset::presets;
use super::provider::NewProvider;
use super::provider::Provider;
use super::provider::all_providers;
use super::provider::insert_provider_on;
use super::provider::provider;
use super::provider::save_provider;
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
        .route(
            "/api/identity-providers",
            get(list_providers).post(create_provider),
        )
        .route("/api/identity-providers/{id}", post(change_provider))
        .route("/api/identity-presets", get(identity_presets))
        .route(
            "/api/sign-in-policy",
            get(sign_in_policy).post(change_sign_in_policy),
        )
}

async fn identity_presets() -> Json<&'static [Preset]> {
    Json(presets())
}

async fn list_providers(State(state): State<AppState>) -> ApiResult<Json<Vec<ProviderView>>> {
    let providers = all_providers(&state.pool)
        .await
        .map_err(internal("provider list"))?;
    Ok(Json(
        providers.into_iter().map(ProviderView::from).collect(),
    ))
}

#[derive(Deserialize)]
struct ProviderBody {
    name: String,
    protocol: String,
    issuer_url: Option<String>,
    authorize_url: Option<String>,
    token_url: Option<String>,
    user_url: Option<String>,
    scope: Option<String>,
    response_mode: Option<String>,
    client_id: String,
    client_secret: String,
    enabled: Option<bool>,
}

#[derive(Serialize)]
struct Created {
    id: Uuid,
}

/// The caller is held first, so a creation already under way when its caller is removed is refused.
async fn create_provider(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ProviderBody>,
) -> ApiResult<(StatusCode, Json<Created>)> {
    let provider = NewProvider {
        name: body.name,
        protocol: body.protocol,
        issuer_url: body.issuer_url,
        authorize_url: body.authorize_url,
        token_url: body.token_url,
        user_url: body.user_url,
        scope: body.scope,
        response_mode: body.response_mode.unwrap_or_else(|| "query".to_string()),
        client_id: body.client_id,
        client_secret: body.client_secret,
        enabled: body.enabled.unwrap_or(true),
    };
    provider
        .validate()
        .map_err(|_| ApiError::Status(StatusCode::BAD_REQUEST))?;
    let caller = current_session(&state, &headers).await;
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(internal("provider insert"))?;
    hold_caller(&mut tx, caller.as_ref()).await?;
    let id = insert_provider_on(&mut tx, &provider)
        .await
        .map_err(internal("provider insert"))?;
    tx.commit().await.map_err(internal("provider insert"))?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

/// A field left out keeps its saved value. A nullable field sent as `null` is cleared.
#[derive(Deserialize)]
struct ProviderChange {
    name: Option<String>,
    protocol: Option<String>,
    #[serde(default, deserialize_with = "present")]
    issuer_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    authorize_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    token_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    user_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    scope: Option<Option<String>>,
    response_mode: Option<String>,
    client_id: Option<String>,
    enabled: Option<bool>,
    client_secret: Option<String>,
}

impl ProviderChange {
    fn apply(self, saved: Provider) -> NewProvider {
        NewProvider {
            name: self.name.unwrap_or(saved.name),
            protocol: self.protocol.unwrap_or(saved.protocol),
            issuer_url: changed(self.issuer_url, saved.issuer_url),
            authorize_url: changed(self.authorize_url, saved.authorize_url),
            token_url: changed(self.token_url, saved.token_url),
            user_url: changed(self.user_url, saved.user_url),
            scope: changed(self.scope, saved.scope),
            response_mode: self.response_mode.unwrap_or(saved.response_mode),
            client_id: self.client_id.unwrap_or(saved.client_id),
            client_secret: self.client_secret.unwrap_or(saved.client_secret),
            enabled: self.enabled.unwrap_or(saved.enabled),
        }
    }
}

/// Tells a field sent as `null` (`Some(None)`) apart from one left out (`None`).
fn present<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

fn changed(sent: Option<Option<String>>, saved: Option<String>) -> Option<String> {
    match sent {
        Some(value) => value.filter(|value| !value.trim().is_empty()),
        None => saved,
    }
}

/// Holds the caller and the policy lock while it checks and saves, so two changes cannot together
/// leave sign-in required with no enabled provider and no passkey, and a change already under way when its
/// caller is removed is refused.
async fn change_provider(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<ProviderChange>,
) -> ApiResult<StatusCode> {
    let saved = provider(&state.pool, id)
        .await
        .map_err(internal("provider lookup"))?
        .ok_or(ApiError::Status(StatusCode::NOT_FOUND))?;
    let merged = body.apply(saved);
    merged
        .validate()
        .map_err(|_| ApiError::Status(StatusCode::BAD_REQUEST))?;
    let caller = current_session(&state, &headers).await;
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(internal("provider change"))?;
    let required = hold_caller(&mut tx, caller.as_ref()).await?.required;
    if !merged.enabled {
        check_turn_off(&mut tx, required, id).await?;
    }
    let found = save_provider(&mut *tx, id, &merged)
        .await
        .map_err(internal("provider save"))?;
    if !found {
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    tx.commit().await.map_err(internal("provider change"))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct SignInPolicy {
    required: bool,
}

async fn sign_in_policy(State(state): State<AppState>) -> ApiResult<Json<SignInPolicy>> {
    let required = policy::required(&state.pool)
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
    let passkeys = relying_party(&state.public_url).is_some();
    check_policy_change(&mut tx, caller.as_ref(), body.required, passkeys).await?;
    policy::set_required(&mut tx, body.required)
        .await
        .map_err(internal("sign-in policy change"))?;
    tx.commit()
        .await
        .map_err(internal("sign-in policy change"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Sign-in can be required only where browsers offer passkeys, and only by someone signed in.
async fn check_policy_change(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    caller: Option<&Session>,
    require: bool,
    passkeys: bool,
) -> ApiResult<()> {
    let signed_in = hold_caller(tx, caller).await?.signed_in;
    refuse(rules::require_sign_in(require, passkeys, signed_in))
}

/// Turning a provider off is refused while it is the last way anyone signs in.
async fn check_turn_off(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    required: bool,
    id: Uuid,
) -> ApiResult<()> {
    let others = policy::enabled_providers(tx, Some(id))
        .await
        .map_err(internal("provider count"))?;
    let passkeys = policy::any_passkey(tx)
        .await
        .map_err(internal("passkey count"))?;
    refuse(rules::turn_off_provider(required, others, passkeys))
}

fn refuse(refusal: Option<Refusal>) -> ApiResult<()> {
    match refusal {
        None => Ok(()),
        Some(Refusal::NotSignedIn) => Err(ApiError::Status(StatusCode::FORBIDDEN)),
        Some(Refusal::LastWayIn) => Err(ApiError::Status(StatusCode::CONFLICT)),
        Some(Refusal::NoPasskeys) => Err(ApiError::Conflict(
            "Passkeys need the workshop at an https address with a domain name, or at localhost.",
        )),
    }
}

/// Holds the caller's profile, then the sign-in policy, then the caller's way in, until the
/// transaction ends, and says whether sign-in is required. While it is, a caller removed, or whose
/// passkey or provider went, after their request was let in is refused, so a change already under
/// way cannot outlast their access. Every writer takes profiles, then the policy, then passkeys and
/// providers, so none waits on another.
async fn hold_caller(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    caller: Option<&Session>,
) -> ApiResult<Held> {
    let held: Option<Uuid> = sqlx::query_scalar("select id from profiles where id = $1 for share")
        .bind(caller.map(|session| session.profile_id))
        .fetch_optional(&mut **tx)
        .await
        .map_err(internal("sign-in caller"))?;
    let required = policy::lock(tx)
        .await
        .map_err(internal("sign-in policy lock"))?;
    let signed_in = match (held, caller) {
        (Some(_), Some(session)) => hold_way(tx, session.way, session.profile_id)
            .await
            .map_err(internal("sign-in caller way in"))?,
        _ => false,
    };
    refuse(rules::caller(required, signed_in))?;
    Ok(Held {
        required,
        signed_in,
    })
}

/// What [`hold_caller`] holds: whether sign-in is required, and whether the caller is a profile
/// that still has its way in.
struct Held {
    required: bool,
    signed_in: bool,
}

/// A provider as settings shows it. The client secret is never sent back.
#[derive(Serialize)]
struct ProviderView {
    id: Uuid,
    name: String,
    protocol: String,
    enabled: bool,
    issuer_url: Option<String>,
    authorize_url: Option<String>,
    token_url: Option<String>,
    user_url: Option<String>,
    scope: Option<String>,
    response_mode: String,
    client_id: String,
}

impl From<Provider> for ProviderView {
    fn from(provider: Provider) -> Self {
        Self {
            id: provider.id,
            name: provider.name,
            protocol: provider.protocol,
            enabled: provider.enabled,
            issuer_url: provider.issuer_url,
            authorize_url: provider.authorize_url,
            token_url: provider.token_url,
            user_url: provider.user_url,
            scope: provider.scope,
            response_mode: provider.response_mode,
            client_id: provider.client_id,
        }
    }
}
