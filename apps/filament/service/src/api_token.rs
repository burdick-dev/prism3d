//! `POST /api/filament/v1/token`: the OAuth 2.0 client-credentials grant (RFC 6749 section 4.4)
//! that gives a registered client a short-lived access token for the public API (ADR 0021).
//!
//! Its answers and refusals are OAuth's, not the problem format the rest of the public API uses.
//! A token is a random value kept only as a hash, so revoking a client ends its tokens at once.
//! While the workshop runs without sign-in, the proxy answers for this route and nothing
//! reaches it.

use axum::Form;
use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::extract::rejection::FormRejection;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header::CACHE_CONTROL;
use axum::http::header::PRAGMA;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::post;
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::api_clients::parse_scopes;
use crate::api_clients::secret;
use crate::api_clients::store;

/// How long a token works, in seconds.
const LIFETIME: i64 = 60 * 60;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/filament/v1/token", post(token))
}

#[derive(Deserialize)]
struct TokenRequest {
    grant_type: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
    scope: Option<String>,
}

/// An OAuth refusal (RFC 6749 section 5.2).
#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    InvalidRequest(&'static str),
    UnsupportedGrantType,
    InvalidClient,
    InvalidScope(WrongScope),
}

/// What is wrong with the scopes a grant asks for.
#[derive(Debug, PartialEq, Eq)]
enum WrongScope {
    /// It names something that is not a scope.
    Unknown(String),
    /// It asks for none.
    Empty,
    /// It names a scope the client does not have.
    NotAllowed(String),
}

impl WrongScope {
    fn description(&self) -> String {
        match self {
            Self::Unknown(unknown) => format!("{unknown} is not a scope."),
            Self::Empty => "Ask for at least one scope, or leave scope out.".into(),
            Self::NotAllowed(scope) => format!("This client may not ask for {scope}."),
        }
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let (status, error, description) = match self {
            Self::InvalidRequest(description) => (
                StatusCode::BAD_REQUEST,
                "invalid_request",
                Some(description.to_string()),
            ),
            Self::UnsupportedGrantType => (
                StatusCode::BAD_REQUEST,
                "unsupported_grant_type",
                Some("Only the client_credentials grant is offered.".to_string()),
            ),
            Self::InvalidClient => (StatusCode::UNAUTHORIZED, "invalid_client", None),
            Self::InvalidScope(wrong) => (
                StatusCode::BAD_REQUEST,
                "invalid_scope",
                Some(wrong.description()),
            ),
        };
        let body = json!({ "error": error, "error_description": description });
        unstored((status, Json(body)).into_response())
    }
}

/// A token answer, or a refusal, must not be kept by any cache (RFC 6749 section 5.1).
fn unstored(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(PRAGMA, HeaderValue::from_static("no-cache"));
    response
}

async fn token(
    State(state): State<AppState>,
    request: Result<Form<TokenRequest>, FormRejection>,
) -> Result<Response, Failure> {
    let request = match checked(request) {
        Ok(request) => request,
        Err(refusal) => return Ok(refusal.into_response()),
    };
    match issue(&state, request).await? {
        Ok(response) => Ok(response),
        Err(refusal) => Ok(refusal.into_response()),
    }
}

/// A client-credentials grant with every field it needs.
struct Grant {
    client_id: String,
    client_secret: String,
    scope: Option<String>,
}

fn checked(request: Result<Form<TokenRequest>, FormRejection>) -> Result<Grant, Refusal> {
    let Ok(Form(request)) = request else {
        return Err(Refusal::InvalidRequest(
            "Send the grant as application/x-www-form-urlencoded, each field once.",
        ));
    };
    match request.grant_type.as_deref() {
        None => return Err(Refusal::InvalidRequest("grant_type is missing.")),
        Some("client_credentials") => {}
        Some(_) => return Err(Refusal::UnsupportedGrantType),
    }
    let (Some(client_id), Some(client_secret)) = (request.client_id, request.client_secret) else {
        return Err(Refusal::InvalidRequest(
            "client_id and client_secret are both needed.",
        ));
    };
    Ok(Grant {
        client_id,
        client_secret,
        scope: request.scope,
    })
}

/// The scopes the token carries: those asked for, or every scope the client has.
fn granted(asked: Option<&str>, allowed: Vec<String>) -> Result<Vec<String>, Refusal> {
    let Some(asked) = asked else {
        return Ok(allowed);
    };
    let scopes = parse_scopes(asked.split(' ').filter(|scope| !scope.is_empty()))
        .map_err(|unknown| Refusal::InvalidScope(WrongScope::Unknown(unknown)))?;
    if scopes.is_empty() {
        return Err(Refusal::InvalidScope(WrongScope::Empty));
    }
    match scopes.iter().find(|scope| !allowed.contains(scope)) {
        Some(scope) => Err(Refusal::InvalidScope(WrongScope::NotAllowed(scope.clone()))),
        None => Ok(scopes),
    }
}

async fn issue(state: &AppState, grant: Grant) -> Result<Result<Response, Refusal>, Failure> {
    let sent = secret::hash(&grant.client_secret);
    let Ok(client) = Uuid::parse_str(&grant.client_id) else {
        return Ok(Err(Refusal::InvalidClient));
    };
    let Some((stored, allowed)) = store::credentials(&state.pool, client).await? else {
        return Ok(Err(Refusal::InvalidClient));
    };
    if !secret::same(&sent, &stored) {
        return Ok(Err(Refusal::InvalidClient));
    }
    let scopes = match granted(grant.scope.as_deref(), allowed) {
        Ok(scopes) => scopes,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let (token, token_hash) = secret::fresh();
    let expires_at = Utc::now() + chrono::Duration::seconds(LIFETIME);
    if !store::issue(&state.pool, client, &scopes, &token_hash, expires_at).await? {
        // Revoked between reading its secret and keeping the token.
        return Ok(Err(Refusal::InvalidClient));
    }
    let body = json!({
        "access_token": token,
        "token_type": "Bearer",
        "expires_in": LIFETIME,
        "scope": scopes.join(" "),
    });
    Ok(Ok(unstored(Json(body).into_response())))
}

#[cfg(test)]
mod tests {
    use super::Refusal;
    use super::WrongScope;
    use super::granted;

    /// The refusal of a grant that asks for `asked`.
    fn refused(asked: &str, allowed: &[String]) -> Option<Refusal> {
        granted(Some(asked), allowed.to_vec()).err()
    }

    fn owned(scopes: &[&str]) -> Vec<String> {
        scopes.iter().map(|scope| (*scope).to_string()).collect()
    }

    #[test]
    fn a_token_carries_the_scopes_asked_for_or_every_scope_the_client_has() {
        let allowed = owned(&["spools:read", "condition:write"]);
        assert_eq!(granted(None, allowed.clone()).unwrap(), allowed);
        assert_eq!(
            granted(Some("condition:write"), allowed.clone()).unwrap(),
            owned(&["condition:write"])
        );
        assert_eq!(
            refused("places:write", &allowed),
            Some(Refusal::InvalidScope(WrongScope::NotAllowed(
                "places:write".to_string()
            )))
        );
        assert_eq!(
            refused("spools:admin", &allowed),
            Some(Refusal::InvalidScope(WrongScope::Unknown(
                "spools:admin".to_string()
            )))
        );
        assert_eq!(
            refused(" ", &allowed),
            Some(Refusal::InvalidScope(WrongScope::Empty))
        );
    }
}
