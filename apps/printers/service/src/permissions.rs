//! Private HTTP and dispatch bridge for the existing shared Postgres layout.
//! Host v1 provides decisions, not the grant locks that a physical command
//! and a concurrent revocation must share.

use std::{future::Future, pin::Pin, sync::Arc};

use axum::http::{HeaderMap, StatusCode};
use prism3d_contracts::host::identity_v1::{Admission, Caller, Identity, IdentityError, ProfileId};
use sqlx::{PgConnection, PgTransaction};
use uuid::Uuid;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};

pub use prism3d_contracts::host::identity_v1::{Action, JobControl};

pub type Decision<'a, T> = Pin<Box<dyn Future<Output = Result<T, sqlx::Error>> + Send + 'a>>;

/// The release supplies one bound Host adapter. The endpoints below retain
/// legacy grant/credential fencing until the owner databases separate.
/// Passing a transaction here never grants access to it by itself.
pub trait Authority: Identity {
    fn current<'a>(&'a self, headers: &'a HeaderMap) -> Decision<'a, Option<Access>>;

    fn session<'a>(&'a self, headers: &'a HeaderMap) -> Decision<'a, Option<(Caller, ProfileId)>>;

    fn hold<'a>(
        &'a self,
        db: &'a mut PgConnection,
        caller: &'a Caller,
        action: Action,
    ) -> Decision<'a, Option<Access>>;

    fn recheck<'a>(
        &'a self,
        headers: &'a HeaderMap,
        db: &'a mut PgConnection,
        action: Action,
    ) -> Decision<'a, bool>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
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

impl Access {
    pub(crate) fn is_admin(&self) -> bool {
        matches!(self, Self::Admin { .. })
    }
}

/// A single login proof carried to the session task, not a cached grant.
pub(crate) struct SessionCaller {
    pub(crate) authority: Arc<dyn Authority>,
    pub(crate) caller: Caller,
    pub(crate) profile_id: ProfileId,
}

impl SessionCaller {
    pub(crate) async fn check(&self, action: Action) -> Result<Admission, IdentityError> {
        self.authority.authorize(&self.caller, action).await
    }

    pub(crate) async fn hold(
        &self,
        db: &mut PgConnection,
        action: Action,
    ) -> Result<Option<Access>, sqlx::Error> {
        self.authority.hold(db, &self.caller, action).await
    }
}

impl AppState {
    pub(crate) async fn current(&self, headers: &HeaderMap) -> Result<Option<Access>, sqlx::Error> {
        self.identity.current(headers).await
    }

    pub(crate) async fn current_session(&self, headers: &HeaderMap) -> Option<SessionCaller> {
        let (caller, profile_id) = self.identity.session(headers).await.ok().flatten()?;
        Some(SessionCaller {
            authority: self.identity.clone(),
            caller,
            profile_id,
        })
    }

    pub(crate) async fn admin_write(
        &self,
        headers: &HeaderMap,
    ) -> ApiResult<PgTransaction<'static>> {
        let mut tx = self
            .pool
            .begin_with("begin isolation level read committed")
            .await
            .map_err(internal("begin equipment change"))?;
        if !self
            .recheck(headers, &mut tx, Action::Administer)
            .await
            .map_err(internal("authorize equipment change"))?
        {
            return Err(ApiError::Status(StatusCode::FORBIDDEN));
        }
        Ok(tx)
    }

    pub(crate) async fn recheck(
        &self,
        headers: &HeaderMap,
        db: &mut PgConnection,
        action: Action,
    ) -> Result<bool, sqlx::Error> {
        self.identity.recheck(headers, db, action).await
    }
}
