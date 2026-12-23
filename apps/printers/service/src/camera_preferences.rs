//! The fleet's camera display settings are saved independently of its default view.

mod store;

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use serde::Deserialize;
use serde::Serialize;

use super::profile_preferences::ScopedPreference;
use super::profile_preferences::SignedInProfile;
use super::profile_preferences::save_response;
use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};

pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/api/printers/camera-preferences", get(read).put(save))
}

#[derive(Deserialize, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase", no_pg_array)]
enum LiveFeeds {
    All,
    Limited,
    Paused,
}

#[derive(Deserialize, Serialize, sqlx::FromRow)]
struct Preferences {
    live_feeds: LiveFeeds,
    max_live_feeds: i16,
    snapshot_interval_seconds: i16,
    show_without_camera: bool,
    #[serde(
        default,
        deserialize_with = "sent_fps",
        skip_serializing_if = "Option::is_none"
    )]
    max_fps: Option<i16>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            live_feeds: LiveFeeds::All,
            max_live_feeds: 2,
            snapshot_interval_seconds: 10,
            show_without_camera: true,
            max_fps: None,
        }
    }
}

// Only an omitted field preserves the saved limit. Explicit null is not an integer.
fn sent_fps<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<i16>, D::Error> {
    i16::deserialize(input).map(Some)
}

/// Frame rate caps accepted by both the saved preference and camera streams.
pub fn valid_camera_frame_rate(fps: u8) -> bool {
    matches!(fps, 1 | 2 | 5 | 10 | 15)
}

async fn read(State(state): State<AppState>, profile: SignedInProfile) -> ApiResult {
    let _grant = profile.hold(&state).await?;
    let preferences = store::read(&state.pool, profile.id.into())
        .await
        .map_err(internal("read camera preferences"))?;
    profile.read_response(preferences)
}

async fn save(
    State(state): State<AppState>,
    profile: SignedInProfile,
    Json(input): Json<ScopedPreference<Preferences>>,
) -> ApiResult<StatusCode> {
    let preferences = profile.require_scope(input)?;
    validate(&preferences)?;
    let _grant = profile.hold(&state).await?;
    let saved = store::save(&state.pool, profile.id.into(), preferences)
        .await
        .map_err(internal("save camera preferences"))?;
    save_response(saved)
}

fn validate(preferences: &Preferences) -> ApiResult<()> {
    if !(1..=16).contains(&preferences.max_live_feeds) {
        return Err(ApiError::Refused("max_live_feeds must be from 1 to 16"));
    }
    if !matches!(
        preferences.snapshot_interval_seconds,
        5 | 10 | 15 | 30 | 60 | 120
    ) {
        return Err(ApiError::Refused(
            "snapshot_interval_seconds must be 5, 10, 15, 30, 60, or 120",
        ));
    }
    if let Some(fps) = preferences.max_fps
        && fps != 0
        && !u8::try_from(fps).is_ok_and(valid_camera_frame_rate)
    {
        return Err(ApiError::Refused("max_fps must be 0, 1, 2, 5, 10, or 15"));
    }
    Ok(())
}
