//! The fleet's camera display settings are saved independently of its default view.

mod store;

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use super::profile_preferences::SignedInProfile;
use super::profile_preferences::UNAUTHORIZED;
use super::profile_preferences::no_store_json;
use crate::app::AppState;
use crate::error;
use crate::error::ApiError;
use crate::error::ApiResult;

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
}

#[derive(Deserialize, Serialize)]
struct ScopedPreferences {
    #[serde(flatten)]
    preferences: Preferences,
    profile_scope: Uuid,
}

async fn read(
    State(state): State<AppState>,
    SignedInProfile(profile): SignedInProfile,
) -> ApiResult {
    let preferences = store::read(&state.pool, profile)
        .await
        .map_err(error::internal("read camera preferences"))?
        .ok_or(UNAUTHORIZED)?;
    Ok(no_store_json(ScopedPreferences {
        preferences,
        profile_scope: profile,
    }))
}

async fn save(
    State(state): State<AppState>,
    profile: SignedInProfile,
    Json(input): Json<ScopedPreferences>,
) -> ApiResult<StatusCode> {
    profile.require_scope(input.profile_scope)?;
    let preferences = input.preferences;
    validate(&preferences)?;
    let saved = store::save(&state.pool, profile.0, preferences)
        .await
        .map_err(error::internal("save camera preferences"))?;
    if !saved {
        return Err(UNAUTHORIZED);
    }
    Ok(StatusCode::NO_CONTENT)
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
    Ok(())
}
