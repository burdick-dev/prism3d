//! Manual release checks for a local installation. No worker, timer or startup request.

mod inventory;
mod store;
mod transport;

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, TimeDelta, Utc};
use prism3d_identity::error::{ApiError, ApiResult, internal};
use prism3d_identity::sign_in::permissions::admin_write;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::{Host, Product};
use inventory::Update;

// Only a boolean preference or an empty JSON object is accepted.
const INPUT_LIMIT: usize = 1024;
const CHANGED: ApiError = ApiError::CodedConflict {
    code: "release_updates_changed",
    reason: "Release update settings changed. Reload Settings and try again.",
};

#[derive(Clone)]
struct Settings {
    host: Host,
    installed: Option<&'static str>,
    checking: Arc<Mutex<()>>,
    source: transport::Source,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Consent {
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {}

#[derive(Serialize)]
struct Snapshot {
    enabled: bool,
    installed: Option<&'static str>,
    result: Option<ResultView>,
}

#[derive(Serialize)]
struct ResultView {
    checked_at: DateTime<Utc>,
    stale: bool,
    update: Option<Update>,
}

#[derive(Serialize, Deserialize)]
struct Checked {
    product: String,
    installed: String,
    checked_at: DateTime<Utc>,
    update: Option<Update>,
}

impl Checked {
    fn view(self, now: DateTime<Utc>) -> ResultView {
        let age = now - self.checked_at;
        // A clock correction must not make an old check look current.
        let stale = age < TimeDelta::zero() || age >= TimeDelta::days(7);
        ResultView {
            checked_at: self.checked_at,
            stale,
            update: if stale { None } else { self.update },
        }
    }
}

impl Settings {
    fn product(&self) -> &'static str {
        match self.host.product {
            Product::Prism3D => "workshop",
            Product::Filament => "filament",
        }
    }

    fn version(&self) -> ApiResult<&'static str> {
        self.installed.ok_or(ApiError::CodedRefusal {
            code: "release_build_unknown",
            reason: "Release checks require a published build.",
        })
    }

    fn snapshot(&self, saved: Option<store::Saved>) -> ApiResult<Json<Snapshot>> {
        let enabled = saved.is_some();
        let result = saved
            .and_then(|row| row.result)
            .map(|value| serde_json::from_str::<Checked>(&value))
            .transpose()
            .map_err(internal("read last release check"))?
            .filter(|last| {
                Some(last.installed.as_str()) == self.installed && last.product == self.product()
            })
            .map(|last| last.view(Utc::now()));
        Ok(Json(Snapshot {
            enabled,
            installed: self.installed,
            result,
        }))
    }
}

fn published(flag: Option<&str>, version: Option<&'static str>) -> Option<&'static str> {
    version.filter(|value| flag == Some("true") && inventory::supported(value))
}

pub(super) fn routes(host: Host) -> Router {
    router(Settings {
        host,
        installed: published(
            option_env!("VITE_PRISM3D_PUBLISHED"),
            option_env!("VITE_PRISM3D_VERSION"),
        ),
        checking: Arc::default(),
        source: transport::Source::GitHub,
    })
}

fn router(state: Settings) -> Router {
    Router::new()
        .route("/api/settings/release-updates", get(show).put(change))
        .route("/api/settings/release-updates/check", post(check))
        .layer(DefaultBodyLimit::max(INPUT_LIMIT))
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        ))
        .with_state(state)
}

async fn show(State(state): State<Settings>, headers: HeaderMap) -> ApiResult<Json<Snapshot>> {
    let mut tx = admin_write(&state.host, &headers).await?;
    let saved = store::read(&mut tx)
        .await
        .map_err(internal("read release updates"))?;
    state.snapshot(saved)
}

async fn change(
    State(state): State<Settings>,
    headers: HeaderMap,
    Json(consent): Json<Consent>,
) -> ApiResult<Json<Snapshot>> {
    let mut tx = admin_write(&state.host, &headers).await?;
    let saved = if consent.enabled {
        state.version()?;
        Some(
            store::enable(&mut tx)
                .await
                .map_err(internal("enable release checks"))?,
        )
    } else {
        store::disable(&mut tx)
            .await
            .map_err(internal("remove release checks"))?;
        None
    };
    tx.commit()
        .await
        .map_err(internal("save release update consent"))?;
    state.snapshot(saved)
}

async fn check(
    State(state): State<Settings>,
    headers: HeaderMap,
    Json(Check {}): Json<Check>,
) -> ApiResult<Json<Snapshot>> {
    let mut tx = admin_write(&state.host, &headers).await?;
    let installed = state.version()?;
    let saved = store::read(&mut tx)
        .await
        .map_err(internal("read release consent"))?
        .ok_or(CHANGED)?;
    let Ok(_checking) = state.checking.try_lock() else {
        return Err(ApiError::CodedConflict {
            code: "release_check_in_progress",
            reason: "A release check is already running.",
        });
    };
    tx.commit()
        .await
        .map_err(internal("finish consent check"))?;

    let update = state
        .source
        .check(state.host.product, installed)
        .await
        .map_err(|error| {
            tracing::warn!(%error, "release check failed");
            ApiError::Upstream {
                code: "release_check_failed",
                reason: "Could not verify the public release list. Try again later.",
            }
        })?;
    let checked = Checked {
        product: state.product().to_owned(),
        installed: installed.to_owned(),
        checked_at: Utc::now(),
        update,
    };
    let result = serde_json::to_string(&checked).map_err(internal("encode release result"))?;
    // No database transaction spans the network. Both the signed-in Admin and
    // the exact consent must still exist, even after an off/on cycle.
    let mut tx = admin_write(&state.host, &headers).await?;
    if !store::save(&mut tx, saved.revision, &result)
        .await
        .map_err(internal("record release check"))?
    {
        return Err(CHANGED);
    }
    tx.commit()
        .await
        .map_err(internal("commit release check"))?;
    Ok(Json(Snapshot {
        enabled: true,
        installed: Some(installed),
        result: Some(checked.view(Utc::now())),
    }))
}

#[cfg(test)]
mod tests;
