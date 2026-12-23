//! Each signed-in person sees and manages only their own Prusa connections.
//! Ownership comes from the session, never a caller-supplied profile ID.

use axum::extract::{DefaultBodyLimit, FromRequestParts, Query, State, rejection::QueryRejection};
use axum::http::{HeaderValue, Method, StatusCode, header, request::Parts};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router, middleware};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::Failure;
use super::discovery::Verified;
use super::discovery::printers::DetailTarget;
use super::store::{self, Accounts, Action, Check, Destination, NO_KEY, STALE};
use crate::ai::key_check;
use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};
use crate::sign_in::current_profile;

mod fleet;
mod local;
mod photo;
mod poll;
pub(crate) use fleet::buddy_camera;

pub(crate) fn routes() -> Router<AppState> {
    let base = "/api/connected-accounts/prusa";
    Router::new()
        .route(base, get(status))
        .route(&format!("{base}/connect"), post(connect))
        .route(&format!("{base}/callback"), get(callback))
        .route(&format!("{base}/test"), post(test))
        .route(&format!("{base}/printers"), post(printers))
        .route(&format!("{base}/cancel"), post(cancel))
        .route(&format!("{base}/disconnect"), post(disconnect))
        .route("/api/printers/prusa-connect/poll", post(poll::poll))
        .route("/api/printers/prusa-connect/snapshot", post(photo::get))
        .layer(DefaultBodyLimit::max(1024))
        .merge(fleet::routes(base))
        .route(
            "/api/printers/prusa-connect/add-local",
            post(local::add).layer(DefaultBodyLimit::max(8192)),
        )
        .merge(crate::printers::buddy_camera_routes())
        .layer(middleware::map_response(private))
}

async fn private(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

struct Profile(Uuid);

impl FromRequestParts<AppState> for Profile {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let profile = current_profile(state, &parts.headers)
            .await
            .ok_or(ApiError::Status(StatusCode::UNAUTHORIZED))?;
        if parts.method == Method::POST
            && parts
                .headers
                .get(header::ORIGIN)
                .and_then(|v| v.to_str().ok())
                != Some(state.public_url.as_str())
        {
            return Err(ApiError::Status(StatusCode::FORBIDDEN));
        }
        Ok(Self(profile))
    }
}

pub(super) fn provider_error(failure: Failure) -> ApiError {
    match failure {
        Failure::Limited(_) => ApiError::Status(StatusCode::TOO_MANY_REQUESTS),
        Failure::Reconnect => ApiError::CodedConflict {
            code: "prusa_reconnect",
            reason: "Reconnect your Prusa account.",
        },
        Failure::Rejected => ApiError::Upstream {
            code: "prusa_rejected",
            reason: "Prusa rejected access to its MCP service.",
        },
        Failure::InvalidCallback => ApiError::Refused("Invalid Prusa sign-in."),
        Failure::InvalidOrigin | Failure::Registration => {
            ApiError::Unavailable("Check the Prusa application registration.")
        }
        Failure::Unavailable => ApiError::Upstream {
            code: "prusa_unavailable",
            reason: "Could not check Prusa. Try again later.",
        },
    }
}

async fn enabled(state: &AppState) -> ApiResult<bool> {
    let Some(key) = &state.settings_key else {
        return Ok(false);
    };
    key_check::keeps_keys(&state.pool, key)
        .await
        .map_err(internal("check settings key"))
}

async fn accounts(state: &AppState, profile: Uuid, register: bool) -> ApiResult<Accounts<'_>> {
    if !enabled(state).await? {
        return Err(NO_KEY);
    }
    Ok(Accounts {
        profile,
        pool: &state.pool,
        key: state.settings_key.as_deref().ok_or(NO_KEY)?,
        app: state
            .prusa
            .registration(&state.pool, &state.public_url, register)
            .await?,
    })
}

async fn status(
    State(state): State<AppState>,
    Profile(profile): Profile,
) -> ApiResult<Json<Value>> {
    let saved = store::list(&state.pool, profile).await?;
    let enabled = enabled(&state).await?;
    // A changed workshop origin needs fresh consent, not a new registration
    // during a status read. Keep every connection available for removal.
    let access = if enabled && !saved.is_empty() {
        match accounts(&state, profile, false).await {
            Ok(access) => Some(access),
            Err(ApiError::Unavailable(_)) => None,
            Err(error) => return Err(error),
        }
    } else {
        None
    };
    let connections: Vec<_> = saved
        .iter()
        .map(|row| {
            let status = if !enabled {
                "unavailable"
            } else if access.as_ref().is_some_and(|w| w.connected(row)) {
                "connected"
            } else {
                "expired"
            };
            json!({
                "id": row.id, "name": row.name, "status": status, "revision": row.revision,
                "checked_at": row.checked_at,
                "prusa_connect_verified": status == "connected" && row.has_printers, "printables_verified": false,
            })
        })
        .collect();
    Ok(Json(json!({"enabled":enabled,"connections":connections})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    name: String,
    id: Option<Uuid>,
    revision: Option<Uuid>,
    return_to: Destination,
}

async fn connect(
    State(state): State<AppState>,
    Profile(profile): Profile,
    Json(start): Json<Start>,
) -> ApiResult<Json<Value>> {
    let name = start.name.trim();
    if !(1..=60).contains(&name.chars().count()) || start.name.chars().any(char::is_control) {
        return Err(ApiError::Refused(
            "Choose a connection name of 1 to 60 characters.",
        ));
    }
    let target = match (start.id, start.revision) {
        (None, None) => None,
        (Some(id), Some(revision)) if !id.is_nil() && !revision.is_nil() => {
            let action = Action { id, revision };
            store::require_target(&state.pool, profile, action).await?;
            Some(action)
        }
        _ => {
            return Err(ApiError::Refused(
                "A replacement needs both a connection ID and its revision.",
            ));
        }
    };
    let access = accounts(&state, profile, true).await?;
    let url = access
        .begin(name.to_owned(), target, start.return_to)
        .await?;
    Ok(Json(json!({"authorization_url": url.as_str()})))
}

#[derive(Deserialize)]
struct Callback {
    state: String,
    iss: Option<String>,
    code: Option<String>,
    error: Option<String>,
}

async fn callback(
    State(state): State<AppState>,
    Profile(profile): Profile,
    params: Result<Query<Callback>, QueryRejection>,
) -> Redirect {
    // Never reflect query data, provider messages or arbitrary return URLs.
    let mut destination = Destination::General;
    let outcome = async {
        let Query(reply) = params.map_err(|_rejection| ApiError::Refused("Invalid callback."))?;
        let access = accounts(&state, profile, false).await?;
        let attempt = access.claim(reply.state.clone()).await?;
        destination = attempt.destination;
        if reply.error.as_deref() == Some("access_denied") {
            return Ok(None);
        }
        let code = reply
            .code
            .filter(|_| reply.error.is_none())
            .ok_or(ApiError::Refused("No authorization code."))?;
        let mut grant = attempt
            .pending
            .finish(
                profile,
                &reply.state,
                reply.iss.as_deref().unwrap_or_default(),
                &code,
            )
            .await
            .map_err(provider_error)?;
        let subject = grant.verify_identity().await.map_err(provider_error)?;
        access.install(attempt.save, grant, subject).await.map(Some)
    }
    .await;
    let notice = match outcome {
        // This is the opaque Prism3D connection id, never the provider's
        // identity. The browser still needs an owned, current revision.
        Ok(Some(id)) => return consent_return(destination, &format!("connected&prusa_id={id}")),
        Ok(None) => "cancelled",
        Err(ApiError::Conflict(_)) => "stale",
        Err(ApiError::CodedConflict {
            code: "prusa_duplicate",
            ..
        }) => "duplicate",
        Err(
            ApiError::CodedConflict {
                code: "prusa_reconnect",
                ..
            }
            | ApiError::Upstream {
                code: "prusa_rejected",
                ..
            },
        ) => "rejected",
        Err(ApiError::Status(StatusCode::TOO_MANY_REQUESTS)) => "limited",
        Err(_) => "failed",
    };
    consent_return(destination, notice)
}

fn consent_return(destination: Destination, notice: &str) -> Redirect {
    let location = match destination {
        Destination::General => {
            format!("/settings?category=general&prusa={notice}#connected-accounts")
        }
        Destination::Library => {
            format!("/settings?category=projects&prusa={notice}#community-accounts")
        }
        Destination::Printers => format!("/?prusa={notice}"),
    };
    Redirect::to(&location)
}

async fn test(
    State(state): State<AppState>,
    Profile(profile): Profile,
    Json(action): Json<Action>,
) -> ApiResult {
    check(&state, profile, action, None).await
}

async fn printers(
    State(state): State<AppState>,
    Profile(profile): Profile,
    Json(action): Json<Action>,
) -> ApiResult {
    check(&state, profile, action, Some(fleet::Request::Discover)).await
}

// Storage failures stop the request. Provider failures must still go
// through checked() to release the lease and persist credential changes.
async fn verified(
    account: &Accounts<'_>,
    saved: &store::Saved,
    check: Uuid,
    grant: &mut super::Grant,
) -> ApiResult<Result<Verified, Failure>> {
    match grant.ensure_current().await {
        Ok(true) => {
            // Rotation can invalidate the old credential immediately.
            // Persist the new one before a slow probe or browser disconnect.
            let tx = account
                .checked(saved, check, Some(&grant.tokens), Check::Renewed)
                .await?;
            store::commit(tx).await?;
        }
        Ok(false) => (),
        Err(error) => return Ok(Err(error)),
    }
    Ok(grant.verified_for(&saved.subject_hash).await)
}

async fn check(
    state: &AppState,
    profile: Uuid,
    action: Action,
    request: Option<fleet::Request<'_>>,
) -> ApiResult {
    let account = accounts(state, profile, false).await?;
    let check = Uuid::new_v4();
    let saved = account.checkout(action, check).await?;
    run_check(&account, action, check, saved, request).await
}

async fn run_check(
    account: &Accounts<'_>,
    action: Action,
    check: Uuid,
    saved: store::Saved,
    request: Option<fleet::Request<'_>>,
) -> ApiResult {
    let mut grant = account.open(&saved).ok_or(STALE)?;
    let session = verified(account, &saved, check, &mut grant).await?;
    let result = match (session, &request) {
        (Ok(session), Some(current)) => {
            let active = |target: Option<DetailTarget>| async move {
                account.active(action.id, check).await?;
                if let fleet::Request::Poll(poll) = current {
                    return poll.active(account, action, target).await;
                }
                Ok(true)
            };
            let selection = current.selection();
            session.printers(&selection, active).await.map(Some)
        }
        (Ok(_), None) => Ok(None),
        (Err(failure), _) => Err(failure),
    };
    poll::confirm_viewer(request.as_ref(), account, action, check).await?;
    let tokens = (!matches!(result, Err(Failure::Reconnect))).then_some(&grant.tokens);
    let outcome = match &result {
        Err(error) => Check::Failed(error),
        Ok(_) if matches!(request, Some(fleet::Request::Poll(_))) => Check::Polled,
        Ok(_) => Check::Verified,
    };
    let tx = account.checked(&saved, check, tokens, outcome).await?;
    match (request, result) {
        (Some(request), Ok(Some(page))) => request.finish(account, &saved, check, page, tx).await,
        (_, result) => {
            store::commit(tx).await?;
            result.map_err(provider_error)?;
            Ok(StatusCode::NO_CONTENT.into_response())
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    state: String,
}

async fn cancel(
    State(state): State<AppState>,
    Profile(profile): Profile,
    Json(action): Json<Cancel>,
) -> ApiResult<StatusCode> {
    store::cancel(&state.pool, profile, &action.state).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn disconnect(
    State(state): State<AppState>,
    Profile(profile): Profile,
    Json(action): Json<Action>,
) -> ApiResult<StatusCode> {
    store::disconnect(&state.pool, profile, action).await?;
    Ok(StatusCode::NO_CONTENT)
}
