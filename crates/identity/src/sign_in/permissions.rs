//! Workshop policy, independent of project membership and device safety checks.
//! The existing admission gate is not a substitute for an action check.
mod grants;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::{
    Json, Router,
    routing::{get, put},
};
use prism3d_host_db::{Pool, Read, Transaction, query_pool, query_read};
use sea_query::{Expr, ExprTrait, LockType, Query};
use serde::{Deserialize, Serialize};
use sqlx::types::Json as StoredJson;
use uuid::Uuid;

use super::{cookie::Session, passkey_store, policy, session};
use crate::app::AppState;
use crate::database::{lock, printer_ids};
use crate::error::{ApiError, ApiResult, internal};

pub use crate::PermissionError as Error;
pub(super) use crate::bootstrap::confirm;
pub use crate::bootstrap::{nominate, recovery_code, roster};
pub(super) use grants::can_remove;
pub use grants::{Grant, change};
pub use policy::hold_sign_in_required;

/// Only the server constructs an access decision. Neither a cookie nor an
/// inbound profile header carries a role or printer scope.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Access {
    Guest,
    Member {
        profile: Uuid,
        version: i64,
        printer_ids: Option<Vec<Uuid>>,
    },
    Admin {
        profile: Uuid,
        version: i64,
    },
}

/// Owners and current printer assignments must be resolved by the server.
/// An unowned, observed job is not an idle printer.
#[derive(Clone, Copy)]
pub enum Action {
    ViewWorkshop,
    ViewProduction,
    MaintainInventory,
    Submit,
    Assign { printer: Uuid },
    Personal(Uuid),
    ManageRequest { submitter: Uuid },
    Operate { printer: Uuid, job: Job },
    Administer,
}

#[derive(Clone, Copy)]
pub enum Job {
    Idle,
    SubmittedBy(Uuid),
    Observed,
}

impl Access {
    pub fn allows(&self, action: Action) -> bool {
        let (profile, printers) = match self {
            Self::Guest => return matches!(action, Action::ViewWorkshop),
            Self::Member {
                profile,
                printer_ids,
                ..
            } => (*profile, printer_ids.as_deref()),
            Self::Admin { profile, .. } => (*profile, None),
        };
        let admin = matches!(self, Self::Admin { .. });
        let permitted_printer = |printer| printers.is_none_or(|ids| ids.contains(&printer));
        match action {
            Action::ViewWorkshop
            | Action::ViewProduction
            | Action::MaintainInventory
            | Action::Submit => true,
            Action::Assign { printer } => permitted_printer(printer),
            Action::Personal(owner) => owner == profile,
            Action::ManageRequest { submitter } => admin || submitter == profile,
            Action::Operate { printer, job } => {
                let own = match job {
                    Job::Idle => true,
                    Job::SubmittedBy(owner) => owner == profile,
                    Job::Observed => false,
                };
                (admin || own) && permitted_printer(printer)
            }
            Action::Administer => admin,
        }
    }
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/session/permissions", get(preview))
        .route("/api/people/{id}/access", put(update))
}

#[derive(Deserialize)]
#[serde(tag = "role", rename_all = "lowercase", deny_unknown_fields)]
enum Assignment {
    Admin {
        version: i64,
    },
    Member {
        version: i64,
        // Missing scope must not silently grant every printer.
        #[serde(deserialize_with = "Option::deserialize")]
        printer_ids: Option<Vec<Uuid>>,
    },
    Suspended {
        version: i64,
    },
}

async fn update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(target): Path<Uuid>,
    Json(body): Json<Assignment>,
) -> ApiResult<StatusCode> {
    if session::current_session(&state, &headers).await.is_none() {
        return Err(ApiError::Status(StatusCode::UNAUTHORIZED));
    }
    let (version, grant) = match body {
        Assignment::Admin { version } => (version, Grant::Admin),
        Assignment::Member {
            version,
            printer_ids,
        } => (version, Grant::Member(printer_ids)),
        Assignment::Suspended { version } => (version, Grant::Suspended),
    };
    let result = change(&state, &headers, target, version, grant).await;
    match result {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(Error::Denied) => Err(ApiError::Status(StatusCode::FORBIDDEN)),
        Err(Error::LastAdmin) => Err(ApiError::Conflict(
            "Keep at least one Admin who can sign in.",
        )),
        Err(Error::Conflict) => Err(ApiError::Conflict(
            "Access changed. Review the latest settings.",
        )),
        Err(Error::Database(error)) => Err(ApiError::internal("change workshop access", error)),
    }
}

pub async fn begin(
    state: &AppState,
    headers: &HeaderMap,
    action: Action,
) -> ApiResult<Transaction<'static>> {
    let caller = session::current_session(state, headers)
        .await
        .ok_or(ApiError::Status(StatusCode::UNAUTHORIZED))?;
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(internal("check permissions"))?;
    if !hold(&mut tx, &caller, action)
        .await
        .map_err(internal("hold permission"))?
    {
        return Err(ApiError::Status(StatusCode::FORBIDDEN));
    }
    Ok(tx)
}

async fn preview(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    let access = current(&state, &headers)
        .await
        .map_err(internal("read workshop permissions"))?
        .ok_or(ApiError::Status(StatusCode::UNAUTHORIZED))?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(access)))
}

/// A signed-out visitor is a guest only in an open workshop.
pub async fn current(state: &AppState, headers: &HeaderMap) -> Result<Option<Access>, sqlx::Error> {
    let Some(session) = session::checked_session(state, headers).await? else {
        return guest_access(state).await;
    };
    access(&state.pool, session.profile_id, session.version).await
}

/// Read whether the installation admits an anonymous Guest.
///
/// # Errors
/// Returns the database error if the sign-in policy cannot be read.
pub async fn guest_access(state: &AppState) -> Result<Option<Access>, sqlx::Error> {
    Ok((!policy::required((&state.pool).into()).await?).then_some(Access::Guest))
}

/// Equipment probes and configuration locks can outlast the Admin's grant.
/// Start this only after those waits, and write through the returned transaction.
pub async fn admin_write(state: &AppState, headers: &HeaderMap) -> ApiResult<Transaction<'static>> {
    let mut tx = match &state.pool {
        Pool::Postgres(pool) => pool
            .begin_with("begin isolation level read committed")
            .await
            .map(Transaction::Postgres),
        Pool::Sqlite(_) => state.pool.begin().await,
    }
    .map_err(internal("begin equipment change"))?;
    if !recheck(state, headers, &mut tx, Action::Administer)
        .await
        .map_err(internal("authorize equipment change"))?
    {
        return Err(ApiError::Status(StatusCode::FORBIDDEN));
    }
    Ok(tx)
}

/// Recheck an already authenticated request on the write transaction.
/// Don't take another pool connection while this one is held.
pub async fn recheck(
    state: &AppState,
    headers: &HeaderMap,
    db: &mut Transaction<'_>,
    action: Action,
) -> Result<bool, sqlx::Error> {
    let Some(caller) = session::named_cookie(headers, session::SESSION_COOKIE)
        .and_then(|value| super::cookie::open_session(&state.session_key, &value))
    else {
        return Ok(false);
    };
    hold(db, &caller, action).await
}

/// Profile first, then the exact credential. Both locks outlive the
/// decision so the write and a concurrent revocation are serialized.
pub async fn hold(
    db: &mut Transaction<'_>,
    caller: &Session,
    action: Action,
) -> Result<bool, sqlx::Error> {
    Ok(hold_grant(db, caller, action).await?.is_some())
}

/// Workers can see newer job state at dispatch. Keep the verified grant
/// available for that decision without another database lookup.
pub async fn hold_grant(
    db: &mut Transaction<'_>,
    caller: &Session,
    action: Action,
) -> Result<Option<Access>, sqlx::Error> {
    check_grant(db.into(), caller, action).await
}

/// Read admission from the exact grant and credential without holding it for
/// another operation. SQLite reads both from one committed snapshot.
pub async fn read_session_access(
    pool: &Pool,
    caller: &Session,
) -> Result<Option<Access>, sqlx::Error> {
    let mut snapshot = pool.read_snapshot().await?;
    let access = check_grant(snapshot.read(), caller, Action::ViewWorkshop).await?;
    snapshot.finish().await?;
    Ok(access)
}

async fn check_grant(
    mut db: Read<'_, '_>,
    caller: &Session,
    action: Action,
) -> Result<Option<Access>, sqlx::Error> {
    if caller.expired() {
        return Ok(None);
    }
    let Some(actor) = read_grant(db.reborrow(), caller.profile_id, caller.version).await? else {
        return Ok(None);
    };
    Ok((actor.allows(action)
        && passkey_store::check_way(db, caller.way, caller.profile_id).await?
        && !caller.expired())
    .then_some(actor))
}

/// Read the exact current grant without providing a fence for a later write.
pub async fn access(
    pool: &Pool,
    profile: Uuid,
    version: i64,
) -> Result<Option<Access>, sqlx::Error> {
    read_grant(pool.into(), profile, version).await
}

async fn read_grant(
    db: Read<'_, '_>,
    profile: Uuid,
    version: i64,
) -> Result<Option<Access>, sqlx::Error> {
    let mut select = Query::select()
        .column("workshop_role")
        .expr(printer_ids(db.engine(), "printer_ids"))
        .from("profiles")
        .and_where(Expr::col("id").eq(profile))
        .and_where(Expr::col("access_version").eq(version))
        .and_where(Expr::col("suspended").not())
        .take();
    lock(&mut select, db.engine(), LockType::Share);
    let row: Option<(String, Option<StoredJson<Vec<Uuid>>>)> =
        query_read!(db, select, query_as_with, fetch_optional)?;
    Ok(row.map(|(role, printer_ids)| match role.as_str() {
        "admin" => Access::Admin { profile, version },
        _ => Access::Member {
            profile,
            version,
            printer_ids: printer_ids.map(|ids| ids.0),
        },
    }))
}

/// The saved grant version for an active profile, if it still exists.
///
/// # Errors
/// Returns a database error if the profile cannot be read.
pub async fn version(pool: &Pool, profile: Uuid) -> Result<Option<i64>, sqlx::Error> {
    let select = Query::select()
        .column("access_version")
        .from("profiles")
        .and_where(Expr::col("id").eq(profile))
        .and_where(Expr::col("suspended").not())
        .take();
    query_pool!(pool, select, query_scalar_with, fetch_optional)
}
