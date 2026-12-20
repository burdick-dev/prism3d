//! Each person's preferred and backup model for reading invoices (ADR 0027). A choice is picked
//! from the list of a provider the person may use, their own or the workshop's, and kept by the
//! provider's kind, address and whether it is the workshop's, so it stays, marked unavailable,
//! while that provider is not connected. It is never served by another profile's connection, nor
//! by the workshop's in place of the person's own at the same address, or the other way round.

mod store;

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use super::provider::Kind;
use super::store as providers;
use super::store::Saved;
use crate::app::AppState;
use crate::error;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::sign_in::current_profile;
use store::Chosen;
use store::Feature;

/// The longest model name kept, as the table allows.
const MOST_MODEL: usize = 200;

const NOT_CONNECTED: &str = "This provider is not connected. Choose a model from a connected one.";
const MODEL: &str = "Choose a model from the provider's list.";
const SAME: &str = "Choose a different backup model.";

pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/api/ai/models/invoice", get(read).put(choose))
}

/// A model chosen from the provider `provider`'s list.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pick {
    provider: Uuid,
    model: String,
}

/// A change to the choices: a role left out keeps what was chosen, so a choice that is unavailable
/// now stays while the other one changes; null clears it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Picks {
    #[serde(default, deserialize_with = "sent")]
    preferred: Option<Option<Pick>>,
    #[serde(default, deserialize_with = "sent")]
    backup: Option<Option<Pick>>,
}

/// A role that was sent, as a pick or null.
fn sent<'de, D: serde::Deserializer<'de>>(sent: D) -> Result<Option<Option<Pick>>, D::Error> {
    Option::<Pick>::deserialize(sent).map(Some)
}

/// A choice as Settings shows it: `provider` is the connection it is on now, or null while no
/// connected provider has its kind and address.
#[derive(Debug, Serialize)]
struct Shown {
    kind: Kind,
    address: Option<String>,
    /// Whether the choice is on the workshop's provider rather than the person's own.
    shared: bool,
    model: String,
    provider: Option<Uuid>,
}

#[derive(Debug, Serialize)]
struct Choices {
    preferred: Option<Shown>,
    backup: Option<Shown>,
}

async fn signed_in(state: &AppState, headers: &HeaderMap) -> ApiResult<Uuid> {
    current_profile(state, headers)
        .await
        .ok_or(ApiError::Status(StatusCode::UNAUTHORIZED))
}

async fn read(State(state): State<AppState>, headers: HeaderMap) -> ApiResult {
    let profile = signed_in(&state, &headers).await?;
    shown(&state, profile).await
}

async fn choose(
    State(state): State<AppState>,
    headers: HeaderMap,
    picks: Result<Json<Picks>, JsonRejection>,
) -> ApiResult {
    let profile = signed_in(&state, &headers).await?;
    let Json(picks) = picks.map_err(|_| ApiError::Status(StatusCode::BAD_REQUEST))?;
    let connected = providers::list(&state.pool, profile)
        .await
        .map_err(error::internal("read AI providers"))?;
    let (kept_preferred, kept_backup) = store::read(&state.pool, profile, Feature::Invoice)
        .await
        .map_err(error::internal("read model choices"))?;
    let preferred = changed(&connected, picks.preferred, kept_preferred)?;
    let backup = changed(&connected, picks.backup, kept_backup)?;
    let (preferred, backup) = promoted(preferred, backup);
    if preferred.is_some() && preferred == backup {
        return Err(ApiError::Refused(SAME));
    }
    store::save(&state.pool, profile, Feature::Invoice, preferred, backup)
        .await
        .map_err(error::internal("save model choices"))?;
    shown(&state, profile).await
}

/// A role's choice after a change: `kept` when the role was left out, else what was sent.
fn changed(
    connected: &[Saved],
    sent: Option<Option<Pick>>,
    kept: Option<Chosen>,
) -> ApiResult<Option<Chosen>> {
    match sent {
        None => Ok(kept),
        Some(pick) => pick.map(|pick| chosen(connected, pick)).transpose(),
    }
}

/// A backup without a preferred model becomes the preferred one.
fn promoted(preferred: Option<Chosen>, backup: Option<Chosen>) -> (Option<Chosen>, Option<Chosen>) {
    match preferred {
        Some(preferred) => (Some(preferred), backup),
        None => (backup, None),
    }
}

/// The choice `pick` names, on a connected provider, with a model name the table keeps.
fn chosen(connected: &[Saved], pick: Pick) -> ApiResult<Chosen> {
    let provider = connected
        .iter()
        .find(|saved| saved.id == pick.provider)
        .ok_or(ApiError::Refused(NOT_CONNECTED))?;
    Ok(Chosen {
        kind: provider.kind,
        address: provider.address.clone(),
        shared: provider.owner.is_none(),
        model: model_name(&pick.model)?,
    })
}

/// A model's name as the provider lists it: one line, no longer than the table keeps.
fn model_name(sent: &str) -> ApiResult<String> {
    let model = sent.trim();
    let fits = !model.is_empty() && model.len() <= MOST_MODEL;
    (fits && !model.chars().any(char::is_control))
        .then(|| model.to_string())
        .ok_or(ApiError::Refused(MODEL))
}

async fn shown(state: &AppState, profile: Uuid) -> ApiResult {
    let (preferred, backup) = store::read(&state.pool, profile, Feature::Invoice)
        .await
        .map_err(error::internal("read model choices"))?;
    let connected = providers::list(&state.pool, profile)
        .await
        .map_err(error::internal("read AI providers"))?;
    let show = |chosen: Chosen| Shown {
        provider: connection(&connected, &chosen),
        kind: chosen.kind,
        address: chosen.address,
        shared: chosen.shared,
        model: chosen.model,
    };
    let choices = Choices {
        preferred: preferred.map(show),
        backup: backup.map(show),
    };
    Ok(Json(choices).into_response())
}

/// The connection a choice is on now: the provider of its kind at its address, the workshop's or
/// the person's own as it was chosen, if connected.
fn connection(connected: &[Saved], chosen: &Chosen) -> Option<Uuid> {
    connected
        .iter()
        .find(|saved| {
            saved.kind == chosen.kind
                && saved.address == chosen.address
                && saved.owner.is_none() == chosen.shared
        })
        .map(|saved| saved.id)
}
