//! The public filament API's clients, registered in the workshop's settings under Filament
//! (ADR 0021). A client has a name and the scopes it may have. Its secret is shown once, when it is
//! registered, and kept only as a hash. A client belongs to the workshop, not to whoever registered
//! it, and anyone who can change settings can revoke it.
//!
//! While the workshop runs without sign-in there are no clients to register or list: the proxy
//! lets these routes through only with a signed-in person's profile, and this service refuses a
//! request that arrives without one.

mod scope;
pub mod secret;
pub mod store;

use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::delete;
use axum::routing::get;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
pub use scope::SCOPES;
pub use scope::parse as parse_scopes;

/// The header the proxy sets to the signed-in person's profile, after removing any the caller sent.
const PROFILE: &str = "x-prism3d-profile";

/// The longest name a client may have.
const NAME_LIMIT: usize = 80;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/clients", get(list).post(register))
        .route("/api/filament/clients/{id}", delete(revoke))
}

/// Refuses a request the proxy did not let through for a signed-in person.
fn signed_in(headers: &HeaderMap) -> Result<(), Response> {
    let profile = headers
        .get(PROFILE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| Uuid::parse_str(value).ok());
    match profile {
        Some(_) => Ok(()),
        None => Err((
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Turn on sign-in to register API clients." })),
        )
            .into_response()),
    }
}

async fn list(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, Failure> {
    if let Err(refused) = signed_in(&headers) {
        return Ok(refused);
    }
    let clients = store::list(&state.pool).await?;
    Ok(Json(json!({ "clients": clients, "scopes": SCOPES })).into_response())
}

#[derive(Deserialize)]
struct Registration {
    name: String,
    scopes: Vec<String>,
}

/// The name, trimmed, and the scopes, or what is wrong with them.
fn checked(registration: &Registration) -> Result<(String, Vec<String>), Failure> {
    let name = registration.name.trim();
    if name.is_empty() {
        return Err(Failure::Refused("Give the client a name.".into()));
    }
    if name.chars().count() > NAME_LIMIT {
        return Err(Failure::Refused(format!(
            "A client's name is at most {NAME_LIMIT} characters."
        )));
    }
    let scopes = parse_scopes(registration.scopes.iter().map(String::as_str))
        .map_err(|unknown| Failure::Refused(format!("{unknown} is not a scope.")))?;
    if scopes.is_empty() {
        return Err(Failure::Refused("Choose what the client may do.".into()));
    }
    Ok((name.to_string(), scopes))
}

async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    registration: Result<Json<Registration>, JsonRejection>,
) -> Result<Response, Failure> {
    if let Err(refused) = signed_in(&headers) {
        return Ok(refused);
    }
    let Json(registration) = registration?;
    let (name, scopes) = checked(&registration)?;
    let (secret, secret_hash) = secret::fresh();
    let client = store::register(&state.pool, &name, &scopes, &secret_hash)
        .await?
        .ok_or_else(|| Failure::Conflict("A client already has that name.".into()))?;
    let mut answer = serde_json::to_value(client).expect("a client is JSON");
    answer["secret"] = secret.into();
    Ok((StatusCode::CREATED, Json(answer)).into_response())
}

async fn revoke(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Response, Failure> {
    if let Err(refused) = signed_in(&headers) {
        return Ok(refused);
    }
    if store::revoke(&state.pool, id).await? {
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        Err(Failure::NotFound("No client in use has that id.".into()))
    }
}
