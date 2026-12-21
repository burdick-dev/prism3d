//! Reading an invoice with the person's chosen model, for a file no parser reads (ADR 0026,
//! ADR 0027). The page sends the file here, naming which of the person's models reads it: the
//! preferred one, then the backup if the preferred one failed. Only the caller's own choices, on
//! connections they may use, are tried. What the model found is answered for the page to take to
//! the filament service's review. The file is read on a blocking thread and dropped with the
//! request: it is never stored or logged.

mod asks;
mod model;

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::DefaultBodyLimit;
use axum::extract::Query;
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::post;
use filament::invoice::MAX_FILE;
use filament::invoice::Refusal;
use filament::invoice::ai::Content;
use filament::invoice::ai::Found;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::choices::store as choices;
use super::choices::store::Feature;
use super::choices::store::Held;
use super::http::SignedIn;
use super::reach::Failure;
use crate::app::AppState;
use crate::error;
use crate::error::ApiError;
use model::Failed;

pub(super) fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/ai/invoices/read",
        post(read).layer(DefaultBodyLimit::max(MAX_FILE)),
    )
}

/// Which of the person's models reads the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    Preferred,
    Backup,
}

#[derive(Deserialize)]
struct Which {
    model: Role,
}

/// 200 with `found`, what the model found. 422 with `code` `no_purchase` or `no_items` when it
/// found no invoice, which the backup is not asked to read again. 409 with `code` `no_model` when
/// the person has no such model to use. 502 with the failure's `code`, and `backup`, whether the
/// person has a backup to try. 415 and 422 refuse the file as the review does: 422 with `code`
/// `too_large`, `not_supported` or `unreadable`.
async fn read(
    State(state): State<AppState>,
    SignedIn(profile): SignedIn,
    Query(which): Query<Which>,
    headers: HeaderMap,
    file: Result<Bytes, BytesRejection>,
) -> Response {
    answered(&state, profile, which.model, &headers, file)
        .await
        .unwrap_or_else(|stopped| stopped)
}

async fn answered(
    state: &AppState,
    profile: Uuid,
    role: Role,
    headers: &HeaderMap,
    file: Result<Bytes, BytesRejection>,
) -> Result<Response, Response> {
    octet_stream(headers)?;
    let content = content_of(file).await?;
    // The initial check precedes the upload. Don't spend a revoked profile's
    // credits if sign-in expired during upload or document conversion.
    if crate::sign_in::current_profile(state, headers).await != Some(profile) {
        return Err(StatusCode::UNAUTHORIZED.into_response());
    }
    let (chosen, backup) = chosen(state, profile, role).await?;
    let found = model::read(state, profile, headers, &chosen, &content)
        .await
        .map_err(|failed| failed.response(backup))?;
    Ok(found_response(&found))
}

/// The model `role` names among `profile`'s choices, and whether a backup is left to try after it.
async fn chosen(state: &AppState, profile: Uuid, role: Role) -> Result<(Held, bool), Response> {
    let mut connection = state
        .pool
        .acquire()
        .await
        .map_err(|error| ApiError::internal("read model choices", error).into_response())?;
    let (preferred, backup) = choices::read(&mut connection, profile, Feature::Invoice)
        .await
        .map_err(|error| ApiError::internal("read model choices", error).into_response())?;
    match role {
        Role::Preferred => preferred.map(|chosen| (chosen, backup.is_some())),
        Role::Backup => backup.map(|chosen| (chosen, false)),
    }
    .ok_or_else(no_model)
}

pub(super) fn no_model() -> Response {
    coded(
        StatusCode::CONFLICT,
        "no_model",
        "Choose a model for reading invoices in Settings → Filament.",
    )
}

fn found_response(found: &Found) -> Response {
    match found.invoice() {
        Ok(_) => Json(json!({ "found": found })).into_response(),
        Err(nothing) => {
            let code = serde_json::to_value(nothing).unwrap_or_default();
            let error = match code.as_str() {
                Some("no_purchase") => "No purchase was found in this file.",
                _ => "No items were found in this purchase.",
            };
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({ "code": code, "error": error })),
            )
                .into_response()
        }
    }
}

/// 415 unless the file comes as `application/octet-stream`, which a page on another site cannot
/// send without asking first.
fn octet_stream(headers: &HeaderMap) -> Result<(), Response> {
    let binary = headers
        .get(header::CONTENT_TYPE)
        .and_then(|kind| kind.to_str().ok())
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/octet-stream"));
    match binary {
        true => Ok(()),
        false => Err(coded(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "not_octet_stream",
            "Send the file as application/octet-stream.",
        )),
    }
}

/// What the model is sent for the file, worked out on a blocking thread.
async fn content_of(file: Result<Bytes, BytesRejection>) -> Result<Content, Response> {
    let file = file.map_err(|rejection| match rejection.status() {
        StatusCode::PAYLOAD_TOO_LARGE => refused(Refusal::TooLarge),
        status => (status, rejection.body_text()).into_response(),
    })?;
    tokio::task::spawn_blocking(move || filament::invoice::ai::content(&file))
        .await
        .map_err(error::internal("read an invoice"))
        .map_err(IntoResponse::into_response)?
        .map_err(refused)
}

fn refused(refusal: Refusal) -> Response {
    let code = serde_json::to_value(refusal).unwrap_or_default();
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "error": refusal.message(), "code": code })),
    )
        .into_response()
}

fn coded(status: StatusCode, code: &str, error: &str) -> Response {
    (status, Json(json!({ "code": code, "error": error }))).into_response()
}

impl Failed {
    /// 502 with why the model failed, and whether a backup is left to try.
    fn response(self, backup: bool) -> Response {
        match self {
            Self::Model(failure) => model_failed(failure, backup),
            Self::Coded { code, reason } => failed(code, reason, backup),
            Self::Stopped(stopped) => stopped,
        }
    }
}

fn model_failed(failure: Failure, backup: bool) -> Response {
    failed(failure.code(), failure.message(), backup)
}

fn failed(code: &str, reason: &str, backup: bool) -> Response {
    let body = json!({ "code": code, "error": reason, "backup": backup });
    (StatusCode::BAD_GATEWAY, Json(body)).into_response()
}
