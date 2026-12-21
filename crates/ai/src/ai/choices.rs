//! Each person's preferred and backup model for reading invoices (ADR 0027). A choice is picked
//! from the list of a connection the person may use, their own or the workshop's, and belongs to
//! that connection: removing it, or moving it to another address, removes the choices on it.

pub(super) mod store;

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
use sqlx::PgConnection;
use uuid::Uuid;

use super::provider::Kind;
use crate::app::AppState;
use crate::error;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::permissions::{self, Action};
use crate::sign_in::current_profile;
use store::Chosen;
use store::Feature;
use store::Held;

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

/// A change to the choices: a role left out keeps what was chosen, so one role changes without
/// the other being sent again; null clears it.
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

/// A choice as Settings shows it, with the connection `provider` it is on.
#[derive(Debug, Serialize)]
struct Shown {
    kind: Kind,
    address: Option<String>,
    /// Whether the choice is on the workshop's provider rather than the person's own.
    shared: bool,
    model: String,
    provider: Uuid,
}

impl From<Held> for Shown {
    fn from(held: Held) -> Self {
        Self {
            kind: held.kind,
            address: held.address,
            shared: held.shared,
            model: held.model,
            provider: held.provider,
        }
    }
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
    let mut change = store::begin(&state.pool, profile, Feature::Invoice)
        .await
        .map_err(error::internal("start changing model choices"))?;
    // Another tab may have held the choice lock past revocation. Serialize
    // this save with removal of the profile or its exact sign-in credential.
    if !permissions::recheck(&state, &headers, &mut change, Action::Personal(profile))
        .await
        .map_err(error::internal("authorize model choices"))?
    {
        return Err(ApiError::Status(StatusCode::UNAUTHORIZED));
    }
    let (preferred, backup) = merged(&mut change, profile, picks).await?;
    store::save(&mut change, profile, Feature::Invoice, preferred, backup)
        .await
        .map_err(error::internal("save model choices"))?;
    change
        .commit()
        .await
        .map_err(error::internal("save model choices"))?;
    shown(&state, profile).await
}

/// The choices after `picks`: each role sent on a connection the person may use, the rest kept.
async fn merged(
    change: &mut PgConnection,
    profile: Uuid,
    picks: Picks,
) -> ApiResult<(Option<Chosen>, Option<Chosen>)> {
    store::hold(change, profile, Feature::Invoice)
        .await
        .map_err(error::internal("read model choices"))?;
    let (kept_preferred, kept_backup) = store::read(change, profile, Feature::Invoice)
        .await
        .map_err(error::internal("read model choices"))?;
    let sent: Vec<Uuid> = [&picks.preferred, &picks.backup]
        .into_iter()
        .filter_map(|pick| pick.as_ref()?.as_ref().map(|pick| pick.provider))
        .collect();
    let usable = store::usable(change, profile, &sent)
        .await
        .map_err(error::internal("read AI providers"))?;
    let preferred = changed(&usable, picks.preferred, kept_preferred)?;
    let backup = changed(&usable, picks.backup, kept_backup)?;
    let (preferred, backup) = store::promoted(preferred, backup);
    if preferred.is_some() && preferred == backup {
        return Err(ApiError::Refused(SAME));
    }
    Ok((preferred, backup))
}

/// A role's choice after a change: `kept` when the role was left out, else what was sent.
fn changed(
    usable: &[Uuid],
    sent: Option<Option<Pick>>,
    kept: Option<Held>,
) -> ApiResult<Option<Chosen>> {
    match sent {
        None => Ok(kept.as_ref().map(Held::chosen)),
        Some(pick) => pick.map(|pick| chosen(usable, pick)).transpose(),
    }
}

/// The choice `pick` names, on a connection the person may use, with a model name the table keeps.
fn chosen(usable: &[Uuid], pick: Pick) -> ApiResult<Chosen> {
    if !usable.contains(&pick.provider) {
        return Err(ApiError::Refused(NOT_CONNECTED));
    }
    Ok(Chosen {
        provider: pick.provider,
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
    let mut connection = state
        .pool
        .acquire()
        .await
        .map_err(error::internal("read model choices"))?;
    let (preferred, backup) = store::read(&mut connection, profile, Feature::Invoice)
        .await
        .map_err(error::internal("read model choices"))?;
    let choices = Choices {
        preferred: preferred.map(Shown::from),
        backup: backup.map(Shown::from),
    };
    Ok(Json(choices).into_response())
}
