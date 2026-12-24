//! Tailscale in Settings (ADR 0025): the credential that reads the tailnet's devices, the devices
//! as last read, and the refresh that moves the allowlist entries following a device to its
//! current addresses. The only code that writes `tailscale_connection` and `tailnet_devices`.
//! Tailscale's API is asked only while a credential is saved: every five minutes, and whenever
//! Settings opens.

pub mod api;
mod store;

use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use chrono::DateTime;
use chrono::Utc;
use serde::Deserialize;
use serde::Serialize;
use serde_json::json;

use crate::AppState;
use crate::Failure;
use crate::access::Admin;
use crate::database::{Pool, Transaction};
use api::Api;
use api::Credential;
use api::ReadFailure;
use api::Tailnet;

/// How often the tailnet is read while a credential is saved.
const EVERY: Duration = Duration::from_secs(5 * 60);

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/filament/tailscale",
            get(connection).put(save).delete(forget),
        )
        .route("/api/filament/tailscale/devices", get(devices))
}

/// The saved credential, as Settings shows it: never the secret itself.
#[derive(Debug, Serialize, sqlx::FromRow)]
struct Connection {
    /// `access_token` or `oauth_client`.
    kind: String,
    saved_at: DateTime<Utc>,
    tailnet: Option<String>,
    read_at: Option<DateTime<Utc>>,
    read_failure: Option<String>,
    read_failure_code: Option<String>,
    /// The devices on the tailnet at the last read.
    devices: i64,
}

/// A device as the allowlist offers it.
#[derive(Debug, Serialize, sqlx::FromRow)]
struct Offered {
    id: String,
    name: String,
    os: String,
    #[sqlx(json)]
    addresses: Vec<String>,
    online: bool,
    last_seen: Option<DateTime<Utc>>,
    /// The name its allowlist entries have, when it is listed.
    listed_as: Option<String>,
}

/// The saved credential, read again first when the last read is stale, or `{"connection": null}`.
async fn connection(State(state): State<AppState>, admin: Admin) -> Result<Response, Failure> {
    if store::stale(&state.pool).await?
        && let Some(credential) = store::saved_credential(&state.pool).await?
    {
        // A settings read can move allowlist entries, just like the periodic refresh.
        let read = state.tailscale.tailnet(&credential).await;
        let mut tx = admin.begin().await?;
        record(&mut tx, read).await?;
        admin.commit(tx).await?;
    }
    Ok(Json(json!({ "connection": store::shown(&state.pool).await? })).into_response())
}

#[derive(Deserialize)]
struct Saving {
    secret: String,
    #[serde(default)]
    client_id: Option<String>,
}

/// Saves a credential once Tailscale accepts it, replacing any saved before, and stores the
/// devices it read. A credential Tailscale refuses is not saved, and 422 says why.
async fn save(
    State(state): State<AppState>,
    admin: Admin,
    saving: Result<Json<Saving>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(saving) = saving?;
    let secret = saving.secret.trim().to_string();
    if secret.is_empty() {
        return Err(Failure::Refused(
            "Paste an API access token, or an OAuth client's secret.".into(),
        ));
    }
    let client_id = saving
        .client_id
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty());
    let credential = Credential { client_id, secret };
    let tailnet = state
        .tailscale
        .tailnet(&credential)
        .await
        .map_err(Failure::TailscaleRead)?;
    let mut transaction = admin.begin().await?;
    store::save_credential(&mut transaction, &credential).await?;
    store::save_tailnet(&mut transaction, &tailnet).await?;
    transaction.commit().await?;
    Ok(Json(json!({ "connection": store::shown(&state.pool).await? })).into_response())
}

/// Forgets the credential and the devices. Entries that followed a device stay at their last
/// addresses as ordinary entries.
async fn forget(admin: Admin) -> Result<Response, Failure> {
    let mut transaction = admin.begin().await?;
    store::forget(&mut transaction).await?;
    transaction.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// The devices on the tailnet at the last read, by name, each with the entries that follow it.
async fn devices(State(state): State<AppState>) -> Result<Response, Failure> {
    if !store::has_credential(&state.pool).await? {
        return Err(Failure::NotFound(
            "No Tailscale credential is saved. Add one under Tailscale first.".into(),
        ));
    }
    let devices = store::devices(&state.pool).await?;
    Ok(Json(json!({ "devices": devices })).into_response())
}

async fn record(
    transaction: &mut Transaction<'_>,
    read: Result<Tailnet, ReadFailure>,
) -> Result<(), sqlx::Error> {
    match read {
        Ok(tailnet) => store::save_tailnet(transaction, &tailnet).await,
        Err(failure) => store::record_failure(transaction, &failure).await,
    }
}

async fn refresh(pool: &Pool, tailscale: &Api) -> Result<(), sqlx::Error> {
    if let Some(credential) = store::saved_credential(pool).await? {
        let read = tailscale.tailnet(&credential).await;
        let mut tx = pool.begin().await?;
        record(&mut tx, read).await?;
        tx.commit().await?;
    }
    Ok(())
}

/// Reads the tailnet every five minutes, whether or not anyone has Settings open.
pub async fn watch(pool: Pool, tailscale: Api) {
    let mut every = tokio::time::interval(EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        if let Err(error) = refresh(&pool, &tailscale).await {
            tracing::warn!(%error, "the tailnet's devices could not be stored");
        }
    }
}
