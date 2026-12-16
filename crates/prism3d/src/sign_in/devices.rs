//! Passkeys in the people section of settings (ADR 0004): an "Add a device" code for your own
//! profile, a recovery code for someone else's, renaming your own passkeys and removing anyone's
//! lost one. Like inviting, these wait until sign-in is on and need someone signed in.

use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::routing::patch;
use axum::routing::post;
use serde::Deserialize;
use serde::Serialize;
use sqlx::PgConnection;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

use super::device_codes;
use super::device_codes::Kind;
use super::people::GONE;
use super::people::someone;
use super::people::still_in;
use super::profiles::profile_name;
use crate::app::AppState;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::error::internal;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/people/device-code", post(device_code))
        .route("/api/people/{id}/recovery-code", post(recovery_code))
        .route(
            "/api/people/passkeys/{id}",
            patch(rename_passkey).delete(remove_passkey),
        )
}

#[derive(Serialize)]
struct NewCode {
    /// Shown once. Only its hash is kept.
    code: String,
    expires_at: DateTime<Utc>,
}

/// A code that adds a passkey on another device to the caller's own profile.
async fn device_code(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<(StatusCode, Json<NewCode>)> {
    let caller = someone(&state, &headers).await?;
    let mut change = state.pool.begin().await.map_err(internal("device code"))?;
    if !still_in(&mut change, &caller)
        .await
        .map_err(internal("device code"))?
    {
        return Err(GONE);
    }
    let made = device_codes::make(
        &mut change,
        Kind::Device,
        caller.profile_id,
        caller.profile_id,
    )
    .await
    .map_err(internal("device code"))?;
    change.commit().await.map_err(internal("device code"))?;
    Ok(created(made))
}

/// A code that adds a passkey to someone else's profile, for when they have lost every passkey.
async fn recovery_code(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> ApiResult<(StatusCode, Json<NewCode>)> {
    let caller = someone(&state, &headers).await?;
    if id == caller.profile_id {
        return Err(ApiError::Conflict(
            "Use Add a device to add a passkey to your own profile.",
        ));
    }
    let mut change = state
        .pool
        .begin()
        .await
        .map_err(internal("recovery code"))?;
    let held = both(&mut change, caller.profile_id, id, Lock::Share)
        .await
        .map_err(internal("recovery code"))?;
    if !still_in(&mut change, &caller)
        .await
        .map_err(internal("recovery code"))?
    {
        return Err(GONE);
    }
    if !held.contains(&id) {
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    let made = device_codes::make(&mut change, Kind::Recovery, id, caller.profile_id)
        .await
        .map_err(internal("recovery code"))?;
    change.commit().await.map_err(internal("recovery code"))?;
    Ok(created(made))
}

fn created(made: device_codes::Made) -> (StatusCode, Json<NewCode>) {
    (
        StatusCode::CREATED,
        Json(NewCode {
            code: made.code,
            expires_at: made.expires_at,
        }),
    )
}

#[derive(Deserialize)]
struct Rename {
    label: String,
}

/// Renames one of the caller's own passkeys.
async fn rename_passkey(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<Rename>,
) -> ApiResult<StatusCode> {
    let caller = someone(&state, &headers).await?;
    let label = profile_name(&body.label).ok_or(ApiError::Status(StatusCode::BAD_REQUEST))?;
    let mut change = state
        .pool
        .begin()
        .await
        .map_err(internal("rename passkey"))?;
    if !still_in(&mut change, &caller)
        .await
        .map_err(internal("rename passkey"))?
    {
        return Err(GONE);
    }
    let renamed = sqlx::query("update passkeys set label = $3 where id = $1 and profile_id = $2")
        .bind(id)
        .bind(caller.profile_id)
        .bind(label)
        .execute(&mut *change)
        .await
        .map_err(internal("rename passkey"))?;
    change.commit().await.map_err(internal("rename passkey"))?;
    if renamed.rows_affected() == 0 {
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    Ok(StatusCode::NO_CONTENT)
}

enum Lock {
    Share,
    Update,
}

/// Locks profiles `a` and `b`, in id order as removing a profile locks
/// every one, so two people acting on each other's profiles at once never wait on each other.
/// Returns those still there.
async fn both(
    change: &mut PgConnection,
    a: Uuid,
    b: Uuid,
    lock: Lock,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let sql = match lock {
        Lock::Share => "select id from profiles where id = any($1) order by id for share",
        Lock::Update => "select id from profiles where id = any($1) order by id for update",
    };
    sqlx::query_scalar(sql)
        .bind(vec![a, b])
        .fetch_all(change)
        .await
}

/// Removes a passkey from any profile, such as one on a lost phone, which ends the sessions it
/// signed in. A profile's last passkey stays: remove the profile instead.
async fn remove_passkey(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let caller = someone(&state, &headers).await?;
    let owner: Option<Uuid> = sqlx::query_scalar("select profile_id from passkeys where id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await
        .map_err(internal("remove passkey"))?;
    let Some(owner) = owner else {
        return Ok(StatusCode::NO_CONTENT);
    };
    let mut change = state
        .pool
        .begin()
        .await
        .map_err(internal("remove passkey"))?;
    // The owner for update, so two removals from one profile take turns and the second counts
    // what the first left.
    both(&mut change, owner, caller.profile_id, Lock::Update)
        .await
        .map_err(internal("remove passkey"))?;
    if !still_in(&mut change, &caller)
        .await
        .map_err(internal("remove passkey"))?
    {
        return Err(GONE);
    }
    let counted: (bool, i64) = sqlx::query_as(
        "select coalesce(bool_or(id = $2), false), count(*) from passkeys where profile_id = $1",
    )
    .bind(owner)
    .bind(id)
    .fetch_one(&mut *change)
    .await
    .map_err(internal("remove passkey"))?;
    let (still_there, left) = counted;
    if !still_there {
        return Ok(StatusCode::NO_CONTENT);
    }
    if left <= 1 {
        return Err(ApiError::Conflict(
            "This is the last passkey on the profile. Remove the profile instead.",
        ));
    }
    sqlx::query("delete from passkeys where id = $1 and profile_id = $2")
        .bind(id)
        .bind(owner)
        .execute(&mut *change)
        .await
        .map_err(internal("remove passkey"))?;
    change.commit().await.map_err(internal("remove passkey"))?;
    Ok(StatusCode::NO_CONTENT)
}
