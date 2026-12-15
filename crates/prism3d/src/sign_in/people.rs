//! The people section of settings: who has a profile, invite codes, and removing a profile
//! (ADR 0004). Every route here needs a session while sign-in is required; the router checks that.
//! Inviting and removing need a profile too, so they wait until sign-in is on.

use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::routing::delete;
use axum::routing::get;
use axum::routing::post;
use serde::Serialize;
use sqlx::PgPool;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

use super::profiles::new_code;
use super::session::signed_in_profile;
use crate::app::AppState;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::error::internal;

const INVITE_DAYS: i32 = 7;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/people", get(people))
        .route("/api/people/{id}", delete(remove_profile))
        .route("/api/people/invites", post(create_invite))
        .route("/api/people/invites/{id}", delete(withdraw_invite))
}

#[derive(Serialize)]
struct People {
    /// The caller's own profile, or `None` while sign-in is off, even with a session from before.
    you: Option<Uuid>,
    people: Vec<Person>,
    invites: Vec<Invite>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Person {
    id: Uuid,
    name: String,
    /// The providers this person signs in with.
    sign_ins: Vec<String>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Invite {
    id: Uuid,
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
}

async fn people(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<People>> {
    let people = sqlx::query_as(
        "select p.id, p.name, \
         coalesce(array_agg(s.provider_name order by s.created_at) \
         filter (where s.provider_name is not null), '{}') as sign_ins \
         from profiles p left join profile_sign_ins s on s.profile_id = p.id \
         group by p.id order by p.created_at, p.id",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(internal("people"))?;
    let invites = sqlx::query_as(
        "select id, created_at, expires_at from join_codes \
         where kind = 'invite' and expires_at > now() order by created_at, id",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(internal("invites"))?;
    Ok(Json(People {
        you: signed_in_profile(&state, &headers).await,
        people,
        invites,
    }))
}

#[derive(Serialize)]
struct NewInvite {
    id: Uuid,
    /// Shown once. Only its hash is kept.
    code: String,
    expires_at: DateTime<Utc>,
}

/// The caller's profile. Without one, sign-in is off and anyone who can reach the workshop could
/// let someone in or put them out, so these changes are refused.
async fn someone(state: &AppState, headers: &HeaderMap) -> ApiResult<Uuid> {
    signed_in_profile(state, headers)
        .await
        .ok_or(ApiError::Status(StatusCode::FORBIDDEN))
}

async fn create_invite(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<(StatusCode, Json<NewInvite>)> {
    someone(&state, &headers).await?;
    let id = Uuid::new_v4();
    let code = new_code();
    let expires_at = sqlx::query_scalar(
        "insert into join_codes (id, code_hash, kind, expires_at) \
         values ($1, $2, 'invite', now() + make_interval(days => $3)) returning expires_at",
    )
    .bind(id)
    .bind(super::profiles::code_hash(&code))
    .bind(INVITE_DAYS)
    .fetch_one(&state.pool)
    .await
    .map_err(internal("invite"))?;
    Ok((
        StatusCode::CREATED,
        Json(NewInvite {
            id,
            code,
            expires_at,
        }),
    ))
}

async fn withdraw_invite(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    someone(&state, &headers).await?;
    let withdrawn = sqlx::query("delete from join_codes where id = $1 and kind = 'invite'")
        .bind(id)
        .execute(&state.pool)
        .await
        .map_err(internal("withdraw invite"))?;
    if withdrawn.rows_affected() == 0 {
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    someone(&state, &headers).await?;
    match remove(&state.pool, id)
        .await
        .map_err(internal("remove profile"))?
    {
        Removal::Removed => Ok(StatusCode::NO_CONTENT),
        Removal::Missing => Err(ApiError::Status(StatusCode::NOT_FOUND)),
        Removal::Last => Err(ApiError::Conflict(
            "No one else could sign in after this. Invite someone before removing it.",
        )),
    }
}

enum Removal {
    Removed,
    Missing,
    Last,
}

/// Removes a profile and its linked sign-ins, which ends its sessions. A profile stays while no
/// other profile can sign in with an enabled provider, so a workshop is never left with no one who
/// can.
async fn remove(pool: &PgPool, id: Uuid) -> Result<Removal, sqlx::Error> {
    let mut change = pool.begin().await?;
    let everyone: Vec<Uuid> = sqlx::query_scalar("select id from profiles for update")
        .fetch_all(&mut *change)
        .await?;
    if !everyone.contains(&id) {
        return Ok(Removal::Missing);
    }
    let others: i64 = sqlx::query_scalar(
        "select count(distinct s.profile_id) from profile_sign_ins s \
         join identity_providers p on p.enabled and rtrim(s.issuer, '/') = \
         rtrim(case p.protocol when 'oidc' then p.issuer_url else p.user_url end, '/') \
         where s.profile_id <> $1",
    )
    .bind(id)
    .fetch_one(&mut *change)
    .await?;
    if others == 0 {
        return Ok(Removal::Last);
    }
    sqlx::query("delete from profiles where id = $1")
        .bind(id)
        .execute(&mut *change)
        .await?;
    change.commit().await?;
    Ok(Removal::Removed)
}
