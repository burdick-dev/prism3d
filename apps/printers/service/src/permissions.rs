//! Protect Machines writes and commands with a fence from the identity owner.

use std::{future::Future, pin::Pin, sync::Arc};

use axum::http::{HeaderMap, StatusCode};
use prism3d_contracts::host::identity_v1::{Admission, Caller, Identity, IdentityError, ProfileId};
use sqlx::PgTransaction;
use uuid::Uuid;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};

pub use prism3d_contracts::host::identity_v1::{Action, JobControl};

pub type Decision<'a, T> = Pin<Box<dyn Future<Output = Result<T, sqlx::Error>> + Send + 'a>>;

/// Host owns the credential and grant locks. Machines cannot query them or
/// use the guard as a database connection.
#[must_use = "keep the grant stable through the operation"]
pub struct GrantHold {
    _guard: Box<dyn Send>,
}

impl GrantHold {
    pub fn new(guard: impl Send + 'static) -> Self {
        Self {
            _guard: Box::new(guard),
        }
    }
}

/// The release supplies one bound Host adapter.
pub trait Authority: Identity {
    fn current<'a>(&'a self, headers: &'a HeaderMap) -> Decision<'a, Option<Access>>;

    fn session<'a>(&'a self, headers: &'a HeaderMap) -> Decision<'a, Option<(Caller, ProfileId)>>;

    fn hold<'a>(
        &'a self,
        caller: &'a Caller,
        actions: &'a [Action],
    ) -> Decision<'a, Option<(Access, GrantHold)>>;

    fn recheck<'a>(
        &'a self,
        headers: &'a HeaderMap,
        action: Action,
    ) -> Decision<'a, Option<GrantHold>>;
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
        action: Action,
    ) -> Result<Option<(Access, GrantHold)>, sqlx::Error> {
        self.authority.hold(&self.caller, &[action]).await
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
    ) -> ApiResult<(PgTransaction<'static>, GrantHold)> {
        let guard = self
            .recheck(headers, Action::Administer)
            .await
            .map_err(internal("authorize equipment change"))?
            .ok_or(ApiError::Status(StatusCode::FORBIDDEN))?;
        let tx = self
            .pool
            .begin_with("begin isolation level read committed")
            .await
            .map_err(internal("begin equipment change"))?;
        Ok((tx, guard))
    }

    pub(crate) async fn recheck(
        &self,
        headers: &HeaderMap,
        action: Action,
    ) -> Result<Option<GrantHold>, sqlx::Error> {
        self.identity.recheck(headers, action).await
    }
}
