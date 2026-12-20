//! Workshop policy, independent of project membership and device safety checks.
//! The existing admission gate is not a substitute for an action check.
mod bootstrap;
mod grants;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::{Json, Router, routing::get};
use serde::Serialize;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{cookie::Session, passkey_store, policy, session};
use crate::app::AppState;
use crate::error::{ApiError, internal};

pub(super) use bootstrap::confirm;
pub use bootstrap::{nominate, recovery_code, roster};
pub(super) use grants::can_remove;
pub use grants::{Grant, change};

/// Only the server constructs an access decision. Neither a cookie nor an
/// inbound profile header carries a role or printer scope.
#[derive(Debug, PartialEq, Eq, Serialize)]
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
    MaintainInventory,
    Submit,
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
        match action {
            Action::ViewWorkshop | Action::MaintainInventory | Action::Submit => true,
            Action::Personal(owner) => owner == profile,
            Action::ManageRequest { submitter } => admin || submitter == profile,
            Action::Operate { printer, job } => {
                let own = match job {
                    Job::Idle => true,
                    Job::SubmittedBy(owner) => owner == profile,
                    Job::Observed => false,
                };
                (admin || own) && printers.is_none_or(|ids| ids.contains(&printer))
            }
            Action::Administer => admin,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("this profile is not authorized")]
    Denied,
    #[error("the profile or workshop changed; review it again")]
    Conflict,
    #[error("keep at least one Admin who can sign in")]
    LastAdmin,
    #[error("workshop permissions unavailable")]
    Database(#[from] sqlx::Error),
}

pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/api/session/permissions", get(preview))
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
    let Some(session) = session::current_session(state, headers).await else {
        return Ok((!policy::required(&state.pool).await?).then_some(Access::Guest));
    };
    let mut db = state.pool.acquire().await?;
    access(&mut db, session.profile_id, session.version).await
}

/// Recheck an authenticated request's admin rights on the write transaction.
/// Don't take another pool connection while this one is held.
pub(crate) async fn hold_admin(
    state: &AppState,
    headers: &HeaderMap,
    db: &mut PgConnection,
) -> Result<bool, sqlx::Error> {
    let Some(caller) = session::named_cookie(headers, session::SESSION_COOKIE)
        .and_then(|value| super::cookie::open_session(&state.session_key, &value))
    else {
        return Ok(false);
    };
    hold(db, &caller, Action::Administer).await
}

/// Profile first, then the exact credential. Both locks outlive the
/// decision so the write and a concurrent revocation are serialized.
pub(super) async fn hold(
    db: &mut PgConnection,
    caller: &Session,
    action: Action,
) -> Result<bool, sqlx::Error> {
    if caller.expired() {
        return Ok(false);
    }
    let Some(actor) = access(db, caller.profile_id, caller.version).await? else {
        return Ok(false);
    };
    Ok(actor.allows(action)
        && passkey_store::hold_way(db, caller.way, caller.profile_id).await?
        && !caller.expired())
}

pub(crate) async fn hold_observed_print(
    db: &mut PgConnection,
    caller: &Session,
    printer: Uuid,
) -> Result<bool, sqlx::Error> {
    hold(db, caller, observed_print(printer)).await
}

/// The first check rejects unauthorized operators before their request can reach a printer
/// session. A write also holds this same operation's authorization through enqueue.
pub(crate) async fn observed_print_caller(
    state: &AppState,
    headers: &HeaderMap,
    printer: Uuid,
) -> Result<Session, ApiError> {
    let caller = session::current_session(state, headers)
        .await
        .ok_or(ApiError::Status(StatusCode::UNAUTHORIZED))?;
    let mut db = state
        .pool
        .acquire()
        .await
        .map_err(internal("recovery permission"))?;
    let actor = access(&mut db, caller.profile_id, caller.version)
        .await
        .map_err(internal("recovery permission"))?;
    if actor.is_some_and(|actor| actor.allows(observed_print(printer))) {
        Ok(caller)
    } else {
        Err(ApiError::Status(StatusCode::FORBIDDEN))
    }
}

fn observed_print(printer: Uuid) -> Action {
    Action::Operate {
        printer,
        job: Job::Observed,
    }
}

async fn access(
    db: &mut PgConnection,
    profile: Uuid,
    version: i64,
) -> Result<Option<Access>, sqlx::Error> {
    let row: Option<(String, Option<Vec<Uuid>>)> = sqlx::query_as(
        "select workshop_role, printer_ids from profiles
         where id=$1 and access_version=$2 and not suspended for share",
    )
    .bind(profile)
    .bind(version)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(role, printer_ids)| match role.as_str() {
        "admin" => Access::Admin { profile, version },
        _ => Access::Member {
            profile,
            version,
            printer_ids,
        },
    }))
}

pub(super) async fn version(pool: &PgPool, profile: Uuid) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar("select access_version from profiles where id=$1 and not suspended")
        .bind(profile)
        .fetch_optional(pool)
        .await
}

#[cfg(test)]
mod tests;
