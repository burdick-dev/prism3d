//! Who is calling the public API: a registered client, by the bearer token it got from `/token`
//! (ADR 0021). A token sent in the address is refused, even a good one, since addresses are logged.
//! Each request notes on its client when it called and from where, as the trusted proxies pass
//! the address on (ADR 0025); the token alone decides what the client may do.

use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use uuid::Uuid;

use super::problem::Problem;
use crate::AppState;
use crate::api_clients::secret;
use crate::api_clients::store;
use crate::caller_address;

/// A client with a token that works, and the scopes the token carries.
#[derive(Debug)]
pub struct Caller {
    /// Print ids and report ids are scoped to it.
    #[allow(dead_code, reason = "usage reports read it once they are served")]
    pub client: Uuid,
    scopes: Vec<String>,
}

impl Caller {
    /// Refuses the request unless the token carries `scope`.
    pub fn needs(&self, scope: &str) -> Result<(), Problem> {
        if self.scopes.iter().any(|held| held == scope) {
            Ok(())
        } else {
            Err(Problem::scope(scope))
        }
    }
}

/// The token in `Authorization: Bearer <token>`. The scheme is read without regard to case.
fn bearer(parts: &Parts) -> Option<&str> {
    let value = parts.headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

/// Whether the address carries a token, as RFC 6750's `access_token` query parameter would.
fn in_address(parts: &Parts) -> bool {
    parts.uri.query().is_some_and(|query| {
        url::form_urlencoded::parse(query.as_bytes()).any(|(name, _)| name == "access_token")
    })
}

impl FromRequestParts<AppState> for Caller {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Problem> {
        if in_address(parts) {
            return Err(Problem::unauthorized(
                "Send the token in the Authorization header, never in the address.",
            ));
        }
        let Some(token) = bearer(parts) else {
            return Err(Problem::unauthorized(
                "Send Authorization: Bearer with a token from /api/filament/v1/token.",
            ));
        };
        let (client, scopes) = store::bearer(&state.pool, &secret::hash(token))
            .await?
            .ok_or_else(|| {
                Problem::unauthorized(
                    "The token has expired or its client was revoked. Get another from /token.",
                )
            })?;
        // Noting where the client called from is bookkeeping: a failure there is logged, and the
        // authorised request is still served.
        let noted = match caller_address::caller(&state.pool, &parts.headers).await {
            Ok(address) => store::seen(&state.pool, client, address).await,
            Err(error) => Err(error),
        };
        if let Err(error) = noted {
            tracing::warn!(%error, "an API client's last request could not be noted");
        }
        Ok(Self { client, scopes })
    }
}

#[cfg(test)]
mod tests {
    use axum::http::Request;

    use super::bearer;
    use super::in_address;

    fn parts(uri: &str, authorization: Option<&str>) -> axum::http::request::Parts {
        let mut request = Request::builder().uri(uri);
        if let Some(value) = authorization {
            request = request.header("authorization", value);
        }
        request.body(()).expect("request").into_parts().0
    }

    #[test]
    fn the_token_comes_only_from_a_bearer_header() {
        assert_eq!(bearer(&parts("/", Some("Bearer abc"))), Some("abc"));
        assert_eq!(bearer(&parts("/", Some("bearer  abc "))), Some("abc"));
        assert_eq!(bearer(&parts("/", Some("Basic abc"))), None);
        assert_eq!(bearer(&parts("/", Some("Bearer "))), None);
        assert_eq!(bearer(&parts("/", None)), None);
        assert!(in_address(&parts("/?q=pla&access_token=abc", None)));
        assert!(!in_address(&parts("/?q=access_token", None)));
    }
}
