//! How the public API refuses a request: an RFC 9457 problem, every property present (ADR 0021).

use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::http::header::WWW_AUTHENTICATE;
use axum::response::IntoResponse;
use axum::response::Response;
use serde_json::Value;
use serde_json::json;

use crate::Failure;

/// A refusal, in the problem format.
#[derive(Debug)]
pub struct Problem {
    status: StatusCode,
    /// The last part of its type, such as `not-found` in `urn:prism3d:problem:not-found`.
    kind: &'static str,
    title: &'static str,
    detail: Option<String>,
    /// Each field's problem on a 422.
    errors: Option<Vec<FieldError>>,
    /// The missing permission to name in an insufficient-scope challenge.
    required_scope: Option<Box<str>>,
}

/// One value that is not right: a JSON Pointer to it in the request, or `#/<parameter>` for a query
/// parameter, and what is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    pub pointer: String,
    pub detail: String,
}

impl FieldError {
    /// A request body value's problem, at the JSON Pointer `pointer`, such as `/remaining/unit`;
    /// `""` is the whole body.
    pub fn body(pointer: &str, detail: impl Into<String>) -> Self {
        Self {
            pointer: format!("#{pointer}"),
            detail: detail.into(),
        }
    }

    /// A query parameter's problem.
    pub fn parameter(name: &str, detail: impl Into<String>) -> Self {
        Self {
            pointer: format!("#/{name}"),
            detail: detail.into(),
        }
    }
}

impl Problem {
    pub fn unauthorized(detail: &str) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            kind: "unauthorized",
            title: "A valid access token is needed.",
            detail: Some(detail.into()),
            errors: None,
            required_scope: None,
        }
    }

    /// The token's scopes do not include `scope`.
    pub fn scope(scope: &str) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            kind: "scope",
            title: "The token's scopes do not allow this.",
            detail: Some(format!("This needs {scope}.")),
            errors: None,
            required_scope: Some(scope.into()),
        }
    }

    pub fn not_found(detail: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            kind: "not-found",
            title: "Nothing has this code or id.",
            detail: Some(detail.into()),
            errors: None,
            required_scope: None,
        }
    }

    pub fn invalid(errors: Vec<FieldError>) -> Self {
        Self {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            kind: "invalid",
            title: "A value is not right.",
            detail: None,
            errors: Some(errors),
            required_scope: None,
        }
    }

    /// The resource's state does not allow the request, such as marking a used-up spool used up.
    pub fn conflict(detail: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            kind: "state",
            title: "The spool's state does not allow this.",
            detail: Some(detail.into()),
            errors: None,
            required_scope: None,
        }
    }

    /// The spool changed since the version the client named in `If-Match`.
    pub fn changed() -> Self {
        Self {
            status: StatusCode::PRECONDITION_FAILED,
            kind: "changed",
            title: "The spool changed since you read it.",
            detail: None,
            errors: None,
            required_scope: None,
        }
    }

    fn internal() -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            kind: "internal",
            title: "The filament service could not answer.",
            detail: None,
            errors: None,
            required_scope: None,
        }
    }

    pub(super) fn body(&self) -> Value {
        let errors = self.errors.as_ref().map(|errors| {
            errors
                .iter()
                .map(|error| json!({ "pointer": error.pointer, "detail": error.detail }))
                .collect::<Vec<_>>()
        });
        json!({
            "type": format!("urn:prism3d:problem:{}", self.kind),
            "title": self.title,
            "status": self.status.as_u16(),
            "detail": self.detail,
            "instance": null,
            "errors": errors,
        })
    }
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let mut response = (self.status, self.body().to_string()).into_response();
        let headers = response.headers_mut();
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        // RFC 6750 section 3: say how to authorize the next request.
        if self.status == StatusCode::UNAUTHORIZED {
            headers.insert(
                WWW_AUTHENTICATE,
                HeaderValue::from_static("Bearer error=\"invalid_token\""),
            );
        } else if let Some(scope) = self.required_scope
            && let Ok(challenge) = HeaderValue::try_from(format!(
                "Bearer error=\"insufficient_scope\", scope=\"{scope}\""
            ))
        {
            headers.insert(WWW_AUTHENTICATE, challenge);
        }
        response
    }
}

/// What the app's API would refuse, in the public API's format. The details of a 500 go to the
/// log, as they do for the app.
impl From<Failure> for Problem {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::NotFound(detail) => Self::not_found(detail),
            Failure::Conflict(detail) => Self::conflict(detail),
            // The service's own check of the request, which names no one value.
            Failure::Refused(detail) => Self::invalid(vec![FieldError::body("", detail)]),
            Failure::Catalog(filament::catalog::Error::Refused(detail)) => {
                Self::invalid(vec![FieldError::parameter("q", detail)])
            }
            other => {
                tracing::error!(?other, "public API request failed");
                Self::internal()
            }
        }
    }
}

impl From<sqlx::Error> for Problem {
    fn from(error: sqlx::Error) -> Self {
        Failure::Database(error).into()
    }
}

impl From<filament::catalog::Error> for Problem {
    fn from(error: filament::catalog::Error) -> Self {
        Failure::Catalog(error).into()
    }
}

#[cfg(test)]
mod tests {
    use axum::response::IntoResponse;

    use super::FieldError;
    use super::Problem;
    use crate::Failure;

    #[test]
    fn every_property_is_present_and_a_401_names_the_bearer_scheme() {
        let problem = Problem::invalid(vec![FieldError::parameter("limit", "At most 200.")]);
        assert_eq!(
            problem.body(),
            serde_json::json!({
                "type": "urn:prism3d:problem:invalid",
                "title": "A value is not right.",
                "status": 422,
                "detail": null,
                "instance": null,
                "errors": [{ "pointer": "#/limit", "detail": "At most 200." }],
            })
        );
        let response = Problem::unauthorized("No token.").into_response();
        assert_eq!(response.status(), 401);
        assert_eq!(
            response.headers()["content-type"],
            "application/problem+json"
        );
        assert!(response.headers().contains_key("www-authenticate"));
    }

    #[test]
    fn a_database_failure_is_a_500_without_its_details() {
        let problem: Problem = sqlx::Error::PoolTimedOut.into();
        let body = problem.body();
        assert_eq!(body["status"], 500);
        assert!(body["detail"].is_null());
        let refused: Problem = filament::catalog::Error::Refused("Too many words.".into()).into();
        assert_eq!(refused.body()["status"], 422);
        assert_eq!(refused.body()["errors"][0]["pointer"], "#/q");
        let missing: Problem = Failure::NotFound("No such spool.".into()).into();
        assert_eq!(missing.body()["status"], 404);
    }
}
