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
use prism3d_host_db::{Engine, Pool, now, query_pool, query_tx};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use serde::Serialize;
use sqlx::types::Json as StoredJson;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

use super::cookie::Session;
use super::permissions::{self, Access, Action};
use super::profiles::{locked_roster, new_code};
use super::session::current_session;
use crate::app::AppState;
use crate::database::{printer_ids, sqlite_expiry};
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::error::internal;

#[cfg(test)]
mod tests;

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
    printer_ids: Option<StoredJson<Vec<Uuid>>>,
    /// The providers this person signs in with.
    sign_ins: StoredJson<Vec<String>>,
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
    let mut people = visible_people(&state.pool, you, admin)
        .await
        .map_err(internal("people"))?;
    let select = Query::select()
        .columns(["id", "profile_id", "label", "created_at", "last_used_at"])
        .from("passkeys")
        .and_where(Expr::col("profile_id").eq(you))
        .order_by("created_at", Order::Asc)
        .order_by("id", Order::Asc)
        .take();
    let passkeys: Vec<PasskeyView> =
        query_pool!(&state.pool, select, query_as_with, fetch_all).map_err(internal("passkeys"))?;
    for passkey in passkeys {
        if let Some(person) = people
            .iter_mut()
            .find(|person| person.id == passkey.profile_id)
        {
            person.passkeys.push(passkey);
        }
    }
    let select = Query::select()
        .columns(["id", "created_at", "expires_at"])
        .from("join_codes")
        .and_where(Expr::val(admin))
        .and_where(Expr::col("kind").eq("invite"))
        .and_where(Expr::col("expires_at").gt(now(state.pool.engine())))
        .order_by("created_at", Order::Asc)
        .order_by("id", Order::Asc)
        .take();
    let invites =
        query_pool!(&state.pool, select, query_as_with, fetch_all).map_err(internal("invites"))?;
    Ok(Json(People {
        you,
        people,
        invites,
    }))
}

async fn visible_people(pool: &Pool, you: Option<Uuid>, admin: bool) -> sqlx::Result<Vec<Person>> {
    let select = Query::select()
        .columns([
            ("p", "id"),
            ("p", "name"),
            ("p", "workshop_role"),
            ("p", "suspended"),
            ("p", "access_version"),
        ])
        .expr_as(
            printer_ids(pool.engine(), ("p", "printer_ids")),
            "printer_ids",
        )
        .expr_as(provider_names(pool.engine()), "sign_ins")
        .from_as("profiles", "p")
        .join_as(
            JoinType::LeftJoin,
            "profile_sign_ins",
            "s",
            Expr::col(("s", "profile_id")).eq(Expr::col(("p", "id"))),
        )
        .and_where(Expr::val(admin).or(Expr::col(("p", "id")).eq(you)))
        .group_by_col(("p", "id"))
        .order_by(("p", "created_at"), Order::Asc)
        .order_by(("p", "id"), Order::Asc)
        .take();
    query_pool!(pool, select, query_as_with, fetch_all)
}

fn provider_names(engine: Engine) -> Expr {
    // The outer join must yield an empty sign-in list, not a null array entry.
    let name = Expr::col(("s", "provider_name"));
    let created = Expr::col(("s", "created_at"));
    match engine {
        Engine::Postgres => Expr::cust_with_exprs(
            "coalesce(json_agg($1 ORDER BY $2) FILTER (WHERE $1 IS NOT NULL), '[]')",
            [name, created],
        ),
        Engine::Sqlite => Expr::cust_with_exprs(
            "json_group_array(? ORDER BY ?) FILTER (WHERE ? IS NOT NULL)",
            [name.clone(), created, name],
        ),
    }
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
    let expires_at = match change.engine() {
        Engine::Postgres => Expr::cust_with_expr(
            "CURRENT_TIMESTAMP + make_interval(days => $1)",
            Expr::val(INVITE_DAYS),
        ),
        Engine::Sqlite => sqlite_expiry(change.now(), &format!("+{INVITE_DAYS} days")),
    };
    let insert = Query::insert()
        .into_table("join_codes")
        .columns(["id", "code_hash", "kind", "expires_at", "created_by"])
        .values_panic([
            Expr::val(id),
            Expr::val(super::profiles::code_hash(&code)),
            Expr::val("invite"),
            expires_at,
            Expr::val(caller.profile_id),
        ])
        .returning_col("expires_at")
        .take();
    let expires_at =
        query_tx!(&mut change, insert, query_scalar_with, fetch_one).map_err(internal("invite"))?;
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
    let delete = Query::delete()
        .from_table("join_codes")
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("kind").eq("invite"))
        .take();
    let withdrawn =
        query_tx!(&mut change, delete, query_with, execute).map_err(internal("withdraw invite"))?;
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
    let passkeys = super::relying_party::relying_party(&state).is_some();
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
    pool: &Pool,
    issuers: &[String],
    passkeys: bool,
    caller: &Session,
    id: Uuid,
) -> Result<Removal, sqlx::Error> {
    let mut change = pool.begin().await?;
    let roster = locked_roster(change.engine());
    let everyone: Vec<Uuid> = query_tx!(&mut change, roster, query_scalar_with, fetch_all)?;
    if !permissions::hold(&mut change, caller, Action::Administer).await? {
        return Ok(Removal::Refused);
    }
    if !everyone.contains(&id) {
        return Ok(Removal::Missing);
    }
    if !super::permissions::can_remove(&mut change, id, passkeys, issuers).await? {
        return Ok(Removal::Last);
    }
    let delete = Query::delete()
        .from_table("profiles")
        .and_where(Expr::col("id").eq(id))
        .take();
    query_tx!(&mut change, delete, query_with, execute)?;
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
