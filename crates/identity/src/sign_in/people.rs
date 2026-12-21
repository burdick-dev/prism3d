//! People (ADR 0004). The open-workshop switch never grants management rights.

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

use super::cookie::Session;
use super::permissions::{self, Access, Action};
use super::profiles::new_code;
use super::session::current_session;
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
    /// The caller's own profile, or `None` for guests.
    you: Option<Uuid>,
    people: Vec<Person>,
    invites: Vec<Invite>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Person {
    id: Uuid,
    name: String,
    workshop_role: String,
    suspended: bool,
    access_version: i64,
    printer_ids: Option<Vec<Uuid>>,
    /// The providers this person signs in with.
    sign_ins: Vec<String>,
    /// The passkeys on this profile, oldest first.
    #[sqlx(skip)]
    passkeys: Vec<PasskeyView>,
}

#[derive(Serialize, sqlx::FromRow)]
struct PasskeyView {
    id: Uuid,
    #[serde(skip)]
    profile_id: Uuid,
    label: String,
    created_at: DateTime<Utc>,
    last_used_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Invite {
    id: Uuid,
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
}

async fn people(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<People>> {
    let (you, admin) = match permissions::current(&state, &headers)
        .await
        .map_err(internal("people access"))?
    {
        Some(Access::Admin { profile, .. }) => (Some(profile), true),
        Some(Access::Member { profile, .. }) => (Some(profile), false),
        Some(Access::Guest) => (None, false),
        None => return Err(ApiError::Status(StatusCode::UNAUTHORIZED)),
    };
    let mut people: Vec<Person> = sqlx::query_as(
        "select p.id, p.name, p.workshop_role, p.suspended, p.access_version, p.printer_ids, \
         coalesce(array_agg(s.provider_name order by s.created_at) \
         filter (where s.provider_name is not null), '{}') as sign_ins \
         from profiles p left join profile_sign_ins s on s.profile_id = p.id \
         where $1 or p.id=$2 group by p.id order by p.created_at, p.id",
    )
    .bind(admin)
    .bind(you)
    .fetch_all(&state.pool)
    .await
    .map_err(internal("people"))?;
    let passkeys: Vec<PasskeyView> = sqlx::query_as(
        "select id, profile_id, label, created_at, last_used_at from passkeys \
         where profile_id=$1 order by created_at, id",
    )
    .bind(you)
    .fetch_all(&state.pool)
    .await
    .map_err(internal("passkeys"))?;
    for passkey in passkeys {
        if let Some(person) = people
            .iter_mut()
            .find(|person| person.id == passkey.profile_id)
        {
            person.passkeys.push(passkey);
        }
    }
    let invites = sqlx::query_as(
        "select id, created_at, expires_at from join_codes \
         where $1 and kind = 'invite' and expires_at > now() order by created_at, id",
    )
    .bind(admin)
    .fetch_all(&state.pool)
    .await
    .map_err(internal("invites"))?;
    Ok(Json(People {
        you,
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

async fn someone(state: &AppState, headers: &HeaderMap) -> ApiResult<Session> {
    current_session(state, headers)
        .await
        .ok_or(ApiError::Status(StatusCode::FORBIDDEN))
}

pub(super) const GONE: ApiError = ApiError::Status(StatusCode::FORBIDDEN);

async fn create_invite(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<(StatusCode, Json<NewInvite>)> {
    let caller = someone(&state, &headers).await?;
    let mut change = state.pool.begin().await.map_err(internal("invite"))?;
    if !permissions::hold(&mut change, &caller, Action::Administer)
        .await
        .map_err(internal("invite"))?
    {
        return Err(GONE);
    }
    let id = Uuid::new_v4();
    let code = new_code();
    let expires_at = sqlx::query_scalar(
        "insert into join_codes (id, code_hash, kind, expires_at, created_by) \
         values ($1, $2, 'invite', now() + make_interval(days => $3), $4) returning expires_at",
    )
    .bind(id)
    .bind(super::profiles::code_hash(&code))
    .bind(INVITE_DAYS)
    .bind(caller.profile_id)
    .fetch_one(&mut *change)
    .await
    .map_err(internal("invite"))?;
    change.commit().await.map_err(internal("invite"))?;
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
    let caller = someone(&state, &headers).await?;
    let mut change = state
        .pool
        .begin()
        .await
        .map_err(internal("withdraw invite"))?;
    if !permissions::hold(&mut change, &caller, Action::Administer)
        .await
        .map_err(internal("withdraw invite"))?
    {
        return Err(GONE);
    }
    let withdrawn = sqlx::query("delete from join_codes where id = $1 and kind = 'invite'")
        .bind(id)
        .execute(&mut *change)
        .await
        .map_err(internal("withdraw invite"))?;
    change.commit().await.map_err(internal("withdraw invite"))?;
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
    let caller = someone(&state, &headers).await?;
    let passkeys = super::relying_party::relying_party(&state.public_url).is_some();
    match remove(
        &state.pool,
        &issuers(&state.providers),
        passkeys,
        &caller,
        id,
    )
    .await
    .map_err(internal("remove profile"))?
    {
        Removal::Removed => Ok(StatusCode::NO_CONTENT),
        Removal::Refused => Err(GONE),
        Removal::Missing => Err(ApiError::Status(StatusCode::NOT_FOUND)),
        Removal::Last => Err(ApiError::Conflict(
            "Keep a workshop administrator who can sign in.",
        )),
    }
}

enum Removal {
    Removed,
    /// The caller no longer has authority.
    Refused,
    Missing,
    Last,
}

/// Serialize removal with grant changes. The caller must still be an Admin,
/// and at least one usable Admin must remain after the removal.
async fn remove(
    pool: &PgPool,
    issuers: &[String],
    passkeys: bool,
    caller: &Session,
    id: Uuid,
) -> Result<Removal, sqlx::Error> {
    let mut change = pool.begin().await?;
    let everyone: Vec<Uuid> = sqlx::query_scalar("select id from profiles order by id for update")
        .fetch_all(&mut *change)
        .await?;
    if !permissions::hold(&mut change, caller, Action::Administer).await? {
        return Ok(Removal::Refused);
    }
    if !everyone.contains(&id) {
        return Ok(Removal::Missing);
    }
    if !super::permissions::can_remove(&mut change, id, passkeys, issuers).await? {
        return Ok(Removal::Last);
    }
    sqlx::query("delete from profiles where id = $1")
        .bind(id)
        .execute(&mut *change)
        .await?;
    change.commit().await?;
    Ok(Removal::Removed)
}

/// Who vouches for each provider the deployment lists, as sign-ins are linked by.
pub(super) fn issuers(providers: &[super::provider::Provider]) -> Vec<String> {
    providers
        .iter()
        .map(|provider| provider.issuer().to_string())
        .collect()
}
