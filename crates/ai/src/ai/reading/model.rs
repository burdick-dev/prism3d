//! One model reading one file: the chosen connection, read again as the caller may use it, its key
//! or ChatGPT sign-in, the provider's own request, and why it failed when it did.

use axum::response::IntoResponse;
use axum::response::Response;
use filament::invoice::ai::Content;
use filament::invoice::ai::Found;
use reqwest::StatusCode;
use serde_json::Value;
use uuid::Uuid;

use super::asks;
use crate::ai::check::Target;
use crate::ai::check::saved_key;
use crate::ai::choices::store::Held;
use crate::ai::models::headers;
use crate::ai::models::plan_refusal;
use crate::ai::provider::Kind;
use crate::ai::reach::Answer;
use crate::ai::reach::Destination;
use crate::ai::reach::Failure;
use crate::ai::reach::Network;
use crate::ai::reach::Sending;
use crate::ai::store;
use crate::ai::store::Saved;
use crate::app::AppState;
use crate::error::ApiError;

/// Words in a refusal that say the model did not take the file itself.
const ABOUT_THE_FILE: [&str; 8] = [
    "image",
    "vision",
    "pdf",
    "document",
    "file",
    "media",
    "multimodal",
    "unsupported_capability",
];

/// Why a model did not read the file.
#[derive(Debug)]
pub enum Failed {
    /// The provider was not reached, refused, or answered with no invoice shape.
    Model(Failure),
    /// The key or sign-in could not be used, for a reason the screen shows.
    Coded {
        code: &'static str,
        reason: &'static str,
    },
    /// Anything else, answered as it is.
    Stopped(Response),
}

impl From<Failure> for Failed {
    fn from(failure: Failure) -> Self {
        Self::Model(failure)
    }
}

impl From<ApiError> for Failed {
    fn from(error: ApiError) -> Self {
        match error {
            ApiError::Upstream { code, reason } => Self::Coded { code, reason },
            ApiError::Conflict(reason) => Self::Coded {
                code: "no_settings_key",
                reason,
            },
            other => Self::Stopped(other.into_response()),
        }
    }
}

/// What `chosen` found in `content`, asked on its connection as `profile` may use it.
pub async fn read(
    state: &AppState,
    profile: Uuid,
    session: &axum::http::HeaderMap,
    chosen: &Held,
    content: &Content,
) -> Result<Found, Failed> {
    let saved = store::one(&state.pool, profile, chosen.provider)
        .await
        .map_err(|error| ApiError::internal("read an AI provider", error))?;
    let saved = selected_provider(chosen, saved)?;
    let key = key(state, &saved).await?;
    // A plan refresh can wait on a database lock or an external exchange.
    if saved.kind.signs_in()
        && crate::sign_in::current_profile(state, session).await != Some(profile)
    {
        return Err(ApiError::Status(StatusCode::UNAUTHORIZED).into());
    }
    let text = ask(state, &saved, &chosen.model, key.as_deref(), content).await?;
    found(&text).ok_or(Failed::Model(Failure::Reply))
}

/// Moving a connection clears choices but preserves its ID. Never send the
/// file to a replacement address on a selection read before the move.
fn selected_provider(chosen: &Held, saved: Option<Saved>) -> Result<Saved, Failed> {
    saved
        .filter(|saved| saved.address == chosen.address)
        .ok_or_else(|| Failed::Stopped(super::no_model()))
}

/// The connection's key, or ChatGPT's access token; a native provider has one.
async fn key(state: &AppState, saved: &Saved) -> Result<Option<String>, Failed> {
    let key = match saved.kind.signs_in() {
        true => Some(crate::ai::chatgpt::access_token(state, saved).await?),
        false => saved_key(state, saved)?,
    };
    match (saved.kind.native(), &key) {
        (true, None) => Err(Failed::Model(Failure::Key)),
        _ => Ok(key),
    }
}

/// The text of the model's answer.
async fn ask(
    state: &AppState,
    saved: &Saved,
    model: &str,
    key: Option<&str>,
    content: &Content,
) -> Result<String, Failure> {
    let reach = &state.ai_reach;
    let target = Target::of(saved);
    let (url, allow_private) = asks::url(&reach.endpoints, saved.kind, target.address, model)?;
    let body = asks::body(saved.kind, model, content)?;
    let to = Destination {
        url: &url,
        network: Network::provider(allow_private, key),
    };
    let answer = reach
        .ask_reading(&to, headers(saved.kind, key)?, Sending::Json(&body))
        .await?;
    refused(saved.kind, content, &answer)?;
    asks::text(saved.kind, &answer.body).ok_or(Failure::Reply)
}

/// Why the provider refused, if it did: what a ChatGPT plan says, a refused key, a file the model
/// does not take, or another failure.
pub fn refused(kind: Kind, content: &Content, answer: &Answer) -> Result<(), Failure> {
    if let Some(failure) = plan_refusal(answer).filter(|_| kind.signs_in()) {
        return Err(failure);
    }
    match answer.status {
        status if status.is_success() => Ok(()),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(Failure::Key),
        status => Err(failed(status, content, &answer.body)),
    }
}

/// A file the model did not take, or another failure.
fn failed(status: StatusCode, content: &Content, body: &Value) -> Failure {
    match file_refused(status, content, body) {
        true => Failure::FileRefused,
        false => Failure::Status,
    }
}

/// A file sent as itself that the provider refused, saying it was about the file.
fn file_refused(status: StatusCode, content: &Content, body: &Value) -> bool {
    let client_error = matches!(status.as_u16(), 400 | 413 | 415 | 422);
    let about = body.to_string().to_lowercase();
    client_error
        && !matches!(content, Content::Text(_))
        && ABOUT_THE_FILE.iter().any(|word| about.contains(word))
}

/// The answer as the invoice schema shapes it, its JSON found even inside a code fence.
pub fn found(text: &str) -> Option<Found> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    serde_json::from_str(text.get(start..=end)?).ok()
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
