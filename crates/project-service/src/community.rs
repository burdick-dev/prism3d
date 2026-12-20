//! Optional account consent, independent of Discover and its search credentials.

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Query, State, rejection::QueryRejection};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect};
use axum::routing::{get, post};
use axum::{Json, Router, middleware};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{Profile, vault::Vault};
use myminifactory::Failure;

mod myminifactory;
mod registration;
mod store;
#[cfg(test)]
mod tests;

pub(crate) use registration::Registration;

const SERVICE: &str = "myminifactory";
const CALLBACK: &str = "/api/projects/community-accounts/myminifactory/callback";
type Api<T> = Result<T, StatusCode>;

#[derive(Clone)]
struct Accounts {
    pool: PgPool,
    registration: Option<Arc<Registration>>,
}

pub(crate) fn routes(pool: PgPool, registration: Option<Registration>) -> Router {
    let base = "/api/projects/community-accounts/myminifactory";
    Router::new()
        .route(base, get(status))
        .route(&format!("{base}/connect"), post(connect))
        .route(&format!("{base}/test"), post(test_connection))
        .route(&format!("{base}/disconnect"), post(disconnect))
        .route(CALLBACK, get(callback))
        .layer(DefaultBodyLimit::max(1024))
        .layer(middleware::from_fn(crate::no_store))
        .with_state(Accounts {
            pool,
            registration: registration.map(Arc::new),
        })
}

#[derive(Serialize)]
struct Summary {
    enabled: bool,
    status: &'static str,
    revision: String,
    checked_at: Option<i64>,
}

async fn status(State(accounts): State<Accounts>, Profile(profile): Profile) -> Api<Json<Summary>> {
    let saved = store::read(&accounts.pool, profile)
        .await
        .map_err(database_failed)?;
    let enabled = accounts.registration.is_some();
    let status = match &saved {
        None => "not_connected",
        Some(grant) if accounts.open(profile, grant).is_some() => "connected",
        Some(_) => "expired",
    };
    Ok(Json(Summary {
        enabled,
        status,
        revision: saved
            .as_ref()
            .map_or_else(|| "0".into(), |g| g.revision.to_string()),
        checked_at: saved.map(|g| g.checked_at),
    }))
}

impl Accounts {
    fn configured(&self) -> Api<&Registration> {
        self.registration
            .as_deref()
            .ok_or(StatusCode::SERVICE_UNAVAILABLE)
    }

    fn open(&self, profile: Uuid, saved: &store::Saved) -> Option<String> {
        let app = self.registration.as_deref()?;
        app.vault.open(
            profile,
            &app.purpose(saved.revision),
            saved.credential.as_deref()?,
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    revision: String,
}

impl Action {
    fn saved_revision(&self) -> Api<Uuid> {
        self.revision.parse().map_err(|_| StatusCode::CONFLICT)
    }
}

#[derive(Serialize)]
struct Consent {
    authorization_url: String,
}

async fn connect(
    State(accounts): State<Accounts>,
    Profile(profile): Profile,
    headers: HeaderMap,
    Json(action): Json<Action>,
) -> Api<Json<Consent>> {
    let app = accounts.configured()?;
    if headers.get(header::ORIGIN).and_then(|h| h.to_str().ok()) != Some(&app.origin) {
        return Err(StatusCode::FORBIDDEN);
    }
    let revision = match action.revision.as_str() {
        "0" => None,
        _ => Some(action.saved_revision()?),
    };
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let state = hex::encode(random);
    let hash = app.state_hash(&state);
    require_current(store::begin(&accounts.pool, profile, revision, &hash).await)?;
    Ok(Json(Consent {
        authorization_url: app.client.authorization_url(&state),
    }))
}

#[derive(Deserialize)]
struct Callback {
    state: String,
    code: Option<String>,
    error: Option<String>,
}

async fn callback(
    State(accounts): State<Accounts>,
    Profile(profile): Profile,
    params: Result<Query<Callback>, QueryRejection>,
) -> impl IntoResponse {
    // Never reflect the query, provider text or a caller-controlled return path.
    let outcome = match params {
        Ok(Query(reply)) => finish(&accounts, profile, reply).await,
        Err(_) => Err(StatusCode::BAD_REQUEST),
    };
    let notice = match outcome {
        Ok(()) => "connected",
        Err(StatusCode::CONFLICT) => "stale",
        Err(StatusCode::FORBIDDEN) => "cancelled",
        Err(StatusCode::TOO_MANY_REQUESTS) => "limited",
        Err(_) => "failed",
    };
    let location = format!("/settings?category=projects&community={notice}#community-accounts");
    (
        [(header::REFERRER_POLICY, "no-referrer")],
        Redirect::to(&location),
    )
}

async fn finish(accounts: &Accounts, profile: Uuid, reply: Callback) -> Api<()> {
    let app = accounts.configured()?;
    let hash = app.state_hash(&reply.state);
    require_current(store::claim(&accounts.pool, profile, &hash).await)?;
    if reply.error.as_deref() == Some("access_denied") {
        return Err(StatusCode::FORBIDDEN);
    }
    let code = reply
        .code
        .filter(|_| reply.error.is_none())
        .ok_or(StatusCode::BAD_REQUEST)?;
    let grant = app.client.exchange(&code).await.map_err(provider_failed)?;
    let revision = Uuid::new_v4();
    let sealed = app
        .vault
        .seal(profile, &app.purpose(revision), &grant.token)
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    require_current(
        store::install(
            &accounts.pool,
            profile,
            &hash,
            revision,
            sealed,
            grant.expires_at,
        )
        .await,
    )
}

async fn test_connection(
    State(accounts): State<Accounts>,
    Profile(profile): Profile,
    Json(action): Json<Action>,
) -> Api<StatusCode> {
    let app = accounts.configured()?;
    let revision = action.saved_revision()?;
    let saved = store::read(&accounts.pool, profile)
        .await
        .map_err(database_failed)?
        .filter(|saved| saved.revision == revision)
        .ok_or(StatusCode::CONFLICT)?;
    let token = accounts.open(profile, &saved).ok_or(StatusCode::GONE)?;
    let expiry = match app.client.check(&token).await {
        Ok(expiry) => Some(expiry),
        Err(Failure::Invalid) => None,
        Err(other) => return Err(provider_failed(other)),
    };
    require_current(store::checked(&accounts.pool, profile, revision, expiry).await)?;
    expiry
        .map(|_| StatusCode::NO_CONTENT)
        .ok_or(StatusCode::GONE)
}

async fn disconnect(
    State(accounts): State<Accounts>,
    Profile(profile): Profile,
    Json(action): Json<Action>,
) -> Api<StatusCode> {
    // No documented web revocation endpoint. Removal must also work without a vault.
    require_current(store::disconnect(&accounts.pool, profile, action.saved_revision()?).await)?;
    Ok(StatusCode::NO_CONTENT)
}

fn require_current(result: Result<bool, sqlx::Error>) -> Api<()> {
    result
        .map_err(database_failed)?
        .then_some(())
        .ok_or(StatusCode::CONFLICT)
}

fn database_failed(_: sqlx::Error) -> StatusCode {
    tracing::error!("Community account database operation failed");
    StatusCode::INTERNAL_SERVER_ERROR
}

fn provider_failed(failure: Failure) -> StatusCode {
    match failure {
        Failure::Invalid => StatusCode::GONE,
        Failure::Limited => StatusCode::TOO_MANY_REQUESTS,
        Failure::Unavailable => StatusCode::BAD_GATEWAY,
    }
}
