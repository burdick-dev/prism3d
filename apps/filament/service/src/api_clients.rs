//! The public filament API's clients, registered in the workshop's settings under Filament
//! (ADR 0021). A client has a name and the scopes it may have. Its secret is shown once, when it is
//! registered, and kept only as a hash. A client belongs to the workshop, not to whoever registered
//! it, and anyone who can change settings can revoke it.
//!
//! The proxy or standalone gate requires workshop-wide sign-in and the shared
//! administration middleware verifies the Admin identity for all three routes.

mod scope;
pub mod secret;
pub mod store;

use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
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
use crate::access::Admin;
pub use scope::SCOPES;
pub use scope::parse as parse_scopes;

/// The longest name a client may have.
const NAME_LIMIT: usize = 80;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/clients", get(list).post(register))
        .route("/api/filament/clients/{id}", delete(revoke))
}

async fn list(State(state): State<AppState>) -> Result<Response, Failure> {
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
    admin: Admin,
    registration: Result<Json<Registration>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(registration) = registration?;
    let (name, scopes) = checked(&registration)?;
    let (secret, secret_hash) = secret::fresh();
    let mut tx = admin.begin_clients().await?;
    let client = store::register(&mut tx, &name, &scopes, &secret_hash)
        .await?
        .ok_or_else(|| Failure::Conflict("A client already has that name.".into()))?;
    admin.commit(tx).await?;
    let mut answer = serde_json::to_value(client).expect("a client is JSON");
    answer["secret"] = secret.into();
    Ok((StatusCode::CREATED, Json(answer)).into_response())
}

async fn revoke(admin: Admin, Path(id): Path<Uuid>) -> Result<Response, Failure> {
    let mut tx = admin.begin_clients().await?;
    let revoked = store::revoke(&mut tx, id).await?;
    admin.commit(tx).await?;
    if revoked {
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        Err(Failure::NotFound("No client in use has that id.".into()))
    }
}
