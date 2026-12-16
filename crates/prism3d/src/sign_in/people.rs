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
use sqlx::PgConnection;
use sqlx::PgPool;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

use super::cookie::Session;
use super::passkey_store::hold_way;
use super::profiles::new_code;
use super::session::signed_in_session;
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
    let mut people: Vec<Person> = sqlx::query_as(
        "select p.id, p.name, \
         coalesce(array_agg(s.provider_name order by s.created_at) \
         filter (where s.provider_name is not null), '{}') as sign_ins \
         from profiles p left join profile_sign_ins s on s.profile_id = p.id \
         group by p.id order by p.created_at, p.id",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(internal("people"))?;
    let passkeys: Vec<PasskeyView> = sqlx::query_as(
        "select id, profile_id, label, created_at, last_used_at from passkeys \
         order by created_at, id",
    )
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
         where kind = 'invite' and expires_at > now() order by created_at, id",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(internal("invites"))?;
    Ok(Json(People {
        you: signed_in_session(&state, &headers)
            .await
            .map(|session| session.profile_id),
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
pub(super) async fn someone(state: &AppState, headers: &HeaderMap) -> ApiResult<Session> {
    signed_in_session(state, headers)
        .await
        .ok_or(ApiError::Status(StatusCode::FORBIDDEN))
}

/// Holds the caller's profile, then the sign-in policy, then the caller's way in, until `change`
/// ends, and says whether the caller may still change who is in. Removing the caller or their
/// passkey, or turning sign-in off, waits for the change, or the change sees it, so none slips
/// between the first check and the write. Every writer takes profiles first, then the policy, then
/// passkeys, so no two wait on each other.
pub(super) async fn still_in(
    change: &mut PgConnection,
    caller: &Session,
) -> Result<bool, sqlx::Error> {
    let profile: Option<Uuid> =
        sqlx::query_scalar("select id from profiles where id = $1 for share")
            .bind(caller.profile_id)
            .fetch_optional(&mut *change)
            .await?;
    let required: bool = sqlx::query_scalar("select required from sign_in_policy for share")
        .fetch_one(&mut *change)
        .await?;
    let way_in = hold_way(change, caller.way, caller.profile_id).await?;
    Ok(profile.is_some() && required && way_in)
}

pub(super) const GONE: ApiError = ApiError::Status(StatusCode::FORBIDDEN);

async fn create_invite(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<(StatusCode, Json<NewInvite>)> {
    let caller = someone(&state, &headers).await?;
    let mut change = state.pool.begin().await.map_err(internal("invite"))?;
    if !still_in(&mut change, &caller)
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
    if !still_in(&mut change, &caller)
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
    match remove(&state.pool, &issuers(&state.providers), &caller, id)
        .await
        .map_err(internal("remove profile"))?
    {
        Removal::Removed => Ok(StatusCode::NO_CONTENT),
        Removal::Refused => Err(GONE),
        Removal::Missing => Err(ApiError::Status(StatusCode::NOT_FOUND)),
        Removal::Last => Err(ApiError::Conflict(
            "No one else could sign in after this. Invite someone before removing it.",
        )),
    }
}

enum Removal {
    Removed,
    /// The caller was removed, or sign-in turned off, before this could go ahead.
    Refused,
    Missing,
    Last,
}

/// Removes a profile with its passkeys, linked sign-ins and the invites it made, which ends its
/// sessions. A profile stays while no other profile has a passkey or a sign-in with a provider the
/// deployment lists, so a workshop is never left with no one who can sign in. The caller must still be in, with sign-in still required, once every profile is held.
async fn remove(
    pool: &PgPool,
    issuers: &[String],
    caller: &Session,
    id: Uuid,
) -> Result<Removal, sqlx::Error> {
    let mut change = pool.begin().await?;
    let everyone: Vec<Uuid> = sqlx::query_scalar("select id from profiles order by id for update")
        .fetch_all(&mut *change)
        .await?;
    if !still_in(&mut change, caller).await? {
        return Ok(Removal::Refused);
    }
    if !everyone.contains(&id) {
        return Ok(Removal::Missing);
    }
    let others: i64 = sqlx::query_scalar(
        "select count(*) from profiles f where f.id <> $1 and (\
           exists (select 1 from passkeys k where k.profile_id = f.id) \
           or exists (select 1 from profile_sign_ins s \
             where s.profile_id = f.id and rtrim(s.issuer, '/') = any($2)))",
    )
    .bind(id)
    .bind(issuers)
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

/// Who vouches for each provider the deployment lists, as sign-ins are linked by.
fn issuers(providers: &[super::provider::Provider]) -> Vec<String> {
    providers
        .iter()
        .map(|provider| provider.issuer().to_string())
        .collect()
}
