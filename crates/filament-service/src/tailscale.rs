//! Tailscale in Settings (ADR 0025): the credential that reads the tailnet's devices, the devices
//! as last read, and the refresh that moves the allowlist entries following a device to its
//! current addresses. The only code that writes `tailscale_connection` and `tailnet_devices`.
//! Tailscale's API is asked only while a credential is saved: every five minutes, and whenever
//! Settings opens.

pub mod api;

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
use sqlx::{PgConnection, PgPool};

use crate::AppState;
use crate::Failure;
use crate::access::Admin;
use api::Api;
use api::Credential;
use api::ReadFailure;
use api::Tailnet;

/// How often the tailnet is read while a credential is saved.
const EVERY: Duration = Duration::from_secs(5 * 60);

/// Settings opening reads the tailnet again only when it was last asked longer ago than this, so a
/// reload or two sections reading at once don't each ask Tailscale.
const FRESH_FOR: &str = "30 seconds";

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
    addresses: Vec<String>,
    online: bool,
    last_seen: Option<DateTime<Utc>>,
    /// The name its allowlist entries have, when it is listed.
    listed_as: Option<String>,
}

/// The saved credential, read again first when the last read is stale, or `{"connection": null}`.
async fn connection(State(state): State<AppState>, admin: Admin) -> Result<Response, Failure> {
    let stale: Option<bool> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "select tried_at is null or tried_at < now() - interval '{FRESH_FOR}' \
         from tailscale_connection"
    )))
    .fetch_optional(&state.pool)
    .await?;
    if stale == Some(true)
        && let Some(credential) = saved_credential(&state.pool).await?
    {
        // A settings read can move allowlist entries, just like the periodic refresh.
        let read = state.tailscale.tailnet(&credential).await;
        let mut tx = admin.begin().await?;
        record(&mut tx, read).await?;
        admin.commit(tx).await?;
    }
    Ok(Json(json!({ "connection": shown(&state.pool).await? })).into_response())
}

async fn shown(pool: &PgPool) -> Result<Option<Connection>, sqlx::Error> {
    sqlx::query_as(
        "select case when client_id is null then 'access_token' else 'oauth_client' end as kind, \
         saved_at, tailnet, read_at, read_failure, read_failure_code, \
         (select count(*) from tailnet_devices where gone_since is null) as devices \
         from tailscale_connection",
    )
    .fetch_optional(pool)
    .await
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
    sqlx::query(
        "insert into tailscale_connection (only_one, client_id, secret) values (true, $1, $2) \
         on conflict (only_one) do update set client_id = excluded.client_id, \
         secret = excluded.secret, saved_at = now()",
    )
    .bind(&credential.client_id)
    .bind(&credential.secret)
    .execute(&mut *transaction)
    .await?;
    store(&mut transaction, &tailnet).await?;
    transaction.commit().await?;
    Ok(Json(json!({ "connection": shown(&state.pool).await? })).into_response())
}

/// Forgets the credential and the devices. Entries that followed a device stay at their last
/// addresses as ordinary entries.
async fn forget(admin: Admin) -> Result<Response, Failure> {
    let mut transaction = admin.begin().await?;
    sqlx::query("delete from tailscale_connection")
        .execute(&mut *transaction)
        .await?;
    sqlx::query("delete from tailnet_devices")
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// The devices on the tailnet at the last read, by name, each with the entries that follow it.
async fn devices(State(state): State<AppState>) -> Result<Response, Failure> {
    let saved: Option<bool> = sqlx::query_scalar("select true from tailscale_connection")
        .fetch_optional(&state.pool)
        .await?;
    if saved.is_none() {
        return Err(Failure::NotFound(
            "No Tailscale credential is saved. Add one under Tailscale first.".into(),
        ));
    }
    let devices: Vec<Offered> = sqlx::query_as(
        "select d.id, d.name, d.os, array(select host(a) from unnest(d.addresses) a) as addresses, \
         d.online, d.last_seen, \
         (select s.name from spoolman_addresses s where s.tailnet_device = d.id limit 1) \
         as listed_as \
         from tailnet_devices d where d.gone_since is null order by lower(d.name), d.id",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(json!({ "devices": devices })).into_response())
}

async fn saved_credential(pool: &PgPool) -> Result<Option<Credential>, sqlx::Error> {
    let saved: Option<(Option<String>, String)> =
        sqlx::query_as("select client_id, secret from tailscale_connection")
            .fetch_optional(pool)
            .await?;
    Ok(saved.map(|(client_id, secret)| Credential { client_id, secret }))
}

async fn record(
    transaction: &mut PgConnection,
    read: Result<Tailnet, ReadFailure>,
) -> Result<(), sqlx::Error> {
    match read {
        Ok(tailnet) => store(transaction, &tailnet).await?,
        Err(failure) => {
            sqlx::query(
                "update tailscale_connection set read_failure = $1, read_failure_code = $2, \
                 tried_at = now()",
            )
            .bind(failure.to_string())
            .bind(failure.code())
            .execute(transaction)
            .await?;
        }
    }
    Ok(())
}

async fn refresh(pool: &PgPool, tailscale: &Api) -> Result<(), sqlx::Error> {
    if let Some(credential) = saved_credential(pool).await? {
        let read = tailscale.tailnet(&credential).await;
        let mut tx = pool.begin().await?;
        record(&mut tx, read).await?;
        tx.commit().await?;
    }
    Ok(())
}

/// Reads the tailnet every five minutes, whether or not anyone has Settings open.
pub async fn watch(pool: PgPool, tailscale: Api) {
    let mut every = tokio::time::interval(EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        if let Err(error) = refresh(&pool, &tailscale).await {
            tracing::warn!(%error, "the tailnet's devices could not be stored");
        }
    }
}

/// Stores the devices read, marks those no longer listed as gone, and moves each followed
/// device's allowlist entries to its current addresses and name. An address that would overlap
/// another entry or a trusted proxy is left out rather than refusing the whole read.
async fn store(transaction: &mut PgConnection, tailnet: &Tailnet) -> Result<(), sqlx::Error> {
    // The lock the allowlist's and trusted proxies' overlap trigger takes, so the checks below
    // can't race an entry or a proxy being added.
    sqlx::query("select pg_advisory_xact_lock(hashtext('trusted_proxies and spoolman_addresses'))")
        .execute(&mut *transaction)
        .await?;
    let devices: Vec<serde_json::Value> = tailnet
        .devices
        .iter()
        .map(|device| {
            json!({
                "id": device.id,
                "name": device.name,
                "os": device.os,
                "addresses": device.addresses.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "online": device.online,
                "last_seen": device.last_seen,
            })
        })
        .collect();
    sqlx::query(
        "insert into tailnet_devices (id, name, os, addresses, online, last_seen, gone_since) \
         select d.id, d.name, d.os, \
         array(select jsonb_array_elements_text(d.addresses)::inet), d.online, d.last_seen, null \
         from jsonb_to_recordset($1) as d(id text, name text, os text, addresses jsonb, \
         online boolean, last_seen timestamptz) \
         on conflict (id) do update set name = excluded.name, os = excluded.os, \
         addresses = excluded.addresses, online = excluded.online, \
         last_seen = excluded.last_seen, gone_since = null",
    )
    .bind(serde_json::Value::Array(devices))
    .execute(&mut *transaction)
    .await?;
    let listed: Vec<&str> = tailnet
        .devices
        .iter()
        .map(|device| device.id.as_str())
        .collect();
    sqlx::query(
        "update tailnet_devices set gone_since = now(), online = false \
         where gone_since is null and id <> all($1::text[])",
    )
    .bind(&listed)
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "update spoolman_addresses s set name = d.name from tailnet_devices d \
         where s.tailnet_device = d.id and s.name <> d.name",
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "insert into spoolman_addresses (id, network, name, tailnet_device) \
         select gen_random_uuid(), network(a), d.name, d.id \
         from tailnet_devices d cross join unnest(d.addresses) a \
         where d.gone_since is null \
         and exists (select 1 from spoolman_addresses f where f.tailnet_device = d.id) \
         and not exists (select 1 from spoolman_addresses s where s.network && network(a)) \
         and not exists (select 1 from trusted_proxies t where t.network && network(a))",
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "delete from spoolman_addresses s using tailnet_devices d \
         where s.tailnet_device = d.id and d.gone_since is null \
         and s.network <> all (array(select network(a) from unnest(d.addresses) a))",
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "update tailscale_connection \
         set tailnet = $1, read_at = now(), tried_at = now(), read_failure = null, read_failure_code = null",
    )
    .bind(&tailnet.name)
    .execute(transaction)
    .await?;
    Ok(())
}
