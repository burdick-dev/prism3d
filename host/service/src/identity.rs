//! Local sign-in as the Host Identity v1 contract, with a separate bundle bridge.

mod production;

use std::future::{Future, ready};
use std::pin::Pin;
use std::sync::Arc;

use axum::http::{HeaderMap, StatusCode};
use prism3d_contracts::host::identity_v1::{
    Action, Admission, AdmissionTarget, Caller, CallerAudience, CallerIssuer, Identity,
    IdentityError, JobControl, ProfileId, bind_caller_audience,
};
use prism3d_identity::cookie::Session;
use prism3d_identity::sign_in::permissions::{self, Access};
use prism3d_identity::sign_in::{self, AuthenticatedSession, Target};
use prism3d_identity::{ForwardedIdentity, Host};
use sqlx::{PgConnection, PgPool, PgTransaction};

pub use production::LocalProductionSubmitters;

/// The local Host's ingress and Identity v1 adapter for one release audience.
/// Clones share the binding; separately constructed adapters do not.
#[derive(Clone)]
pub struct LocalIdentity {
    inner: Arc<BoundIdentity>,
}

struct BoundIdentity {
    host: Host,
    issuer: CallerIssuer,
    audience: CallerAudience,
}

enum Evidence {
    Session(AuthenticatedSession),
    Guest,
}

impl LocalIdentity {
    /// Bind a new audience to the local sign-in Host.
    #[must_use]
    pub fn new(host: Host) -> Self {
        let (issuer, audience) = bind_caller_audience();
        Self {
            inner: Arc::new(BoundIdentity {
                host,
                issuer,
                audience,
            }),
        }
    }

    /// Verify the incoming session and issue a caller with its original credential
    /// and expiry. Missing or revoked sessions do not issue Guest evidence.
    ///
    /// # Errors
    /// Returns the database error if the sign-in could not be verified.
    pub async fn verified_session(
        &self,
        headers: &HeaderMap,
    ) -> Result<Option<(Caller, ProfileId)>, sqlx::Error> {
        let session = sign_in::checked_session(&self.inner.host, headers).await?;
        Ok(session.map(|session| {
            let profile = session.profile_id.into();
            (self.inner.issuer.issue(Evidence::Session(session)), profile)
        }))
    }

    /// Verify anonymous admission. Use this only for explicit Guest ingress,
    /// not as a fallback after a session has been rejected.
    ///
    /// # Errors
    /// Returns the database error if the sign-in policy could not be read.
    pub async fn verified_guest(&self) -> Result<Option<Caller>, sqlx::Error> {
        Ok(permissions::guest_access(&self.inner.host)
            .await?
            .map(|_| self.inner.issuer.issue(Evidence::Guest)))
    }

    /// Read the legacy HTTP access decision, which may treat a revoked
    /// credential as signed out in an open installation.
    ///
    /// # Errors
    /// Returns the database error if access could not be read.
    pub async fn current(&self, headers: &HeaderMap) -> Result<Option<Access>, sqlx::Error> {
        permissions::current(&self.inner.host, headers).await
    }

    /// Hold the exact session credential and matching grant on the bundle's
    /// existing write transaction. A Guest or foreign caller cannot hold a grant.
    ///
    /// # Errors
    /// Returns the database error if the credential or grant could not be held.
    pub async fn hold(
        &self,
        db: &mut PgConnection,
        caller: &Caller,
        action: Action,
    ) -> Result<Option<Access>, sqlx::Error> {
        match self.inner.audience.evidence::<Evidence>(caller) {
            Ok(Evidence::Session(session)) => {
                permissions::hold_grant(db, session, legacy_action(action)).await
            }
            Ok(Evidence::Guest) | Err(_) => Ok(None),
        }
    }

    /// Hold the authenticated caller's exact credential and grant for another
    /// owner's operation. The returned transaction belongs to Host.
    pub async fn hold_actions(
        &self,
        caller: &Caller,
        actions: &[Action],
    ) -> Result<Option<(Access, sqlx::PgTransaction<'static>)>, sqlx::Error> {
        let Some((&first, rest)) = actions.split_first() else {
            return Ok(None);
        };
        let mut guard = self.inner.host.pool.begin().await?;
        let Some(access) = self.hold(&mut guard, caller, first).await? else {
            return Ok(None);
        };
        if !rest
            .iter()
            .all(|&action| access.allows(legacy_action(action)))
        {
            return Ok(None);
        }
        Ok(Some((access, guard)))
    }

    /// Recheck a request and keep its grant stable through another owner's
    /// operation. Dropping the returned Host transaction releases the hold.
    pub async fn hold_request(
        &self,
        headers: &HeaderMap,
        action: Action,
    ) -> Result<Option<sqlx::PgTransaction<'static>>, sqlx::Error> {
        let mut guard = self.inner.host.pool.begin().await?;
        if !self.recheck(headers, &mut guard, action).await? {
            return Ok(None);
        }
        Ok(Some(guard))
    }

    /// Keep the current Admin grant (and, for API clients, the sign-in policy)
    /// locked through a write in another registered owner's store.
    pub async fn hold_filament_administration(
        &self,
        caller: &Caller,
        require_sign_in: bool,
    ) -> Result<Option<sqlx::PgTransaction<'static>>, sqlx::Error> {
        let mut guard = self.inner.host.pool.begin().await?;
        if self
            .hold(&mut guard, caller, Action::Administer)
            .await?
            .is_none()
        {
            return Ok(None);
        }
        if !filament_sign_in(&mut guard, require_sign_in).await? {
            return Ok(None);
        }
        Ok(Some(guard))
    }

    /// Reopen the cookie and recheck it using only the bundle's existing
    /// write transaction, without acquiring a second database connection.
    ///
    /// # Errors
    /// Returns the database error if the credential or grant could not be held.
    pub async fn recheck(
        &self,
        headers: &HeaderMap,
        db: &mut PgConnection,
        action: Action,
    ) -> Result<bool, sqlx::Error> {
        permissions::recheck(&self.inner.host, headers, db, legacy_action(action)).await
    }

    /// Read the legacy checked session for bundle operations that still need
    /// its version and their own exact set of transaction locks.
    pub async fn legacy_session(&self, headers: &HeaderMap) -> Option<AuthenticatedSession> {
        sign_in::current_session(&self.inner.host, headers).await
    }

    async fn read_access(&self, caller: &Caller) -> Result<Access, IdentityError> {
        let access = match self.inner.audience.evidence::<Evidence>(caller)? {
            Evidence::Guest => permissions::guest_access(&self.inner.host).await,
            Evidence::Session(session) => self.read_session_access(session).await,
        }
        .map_err(|error| {
            tracing::error!(%error, "could not recheck Host caller");
            IdentityError::Unavailable
        })?;
        access.ok_or(IdentityError::NotAdmitted)
    }

    async fn read_session_access(
        &self,
        session: &AuthenticatedSession,
    ) -> Result<Option<Access>, sqlx::Error> {
        // The immutable provider configuration was checked at issuance. Reuse
        // the legacy locks to check the profile and exact credential together,
        // releasing them before returning the contract's decision.
        let mut db = self.inner.host.pool.begin().await?;
        let access =
            permissions::hold_grant(&mut db, session, permissions::Action::ViewWorkshop).await?;
        db.commit().await?;
        Ok(access)
    }
}

/// Keep the standalone Host's exact Admin grant through a Filament write.
/// API client administration also requires the current policy to require sign-in.
///
/// # Errors
/// Returns the database error if the grant or required policy cannot be held.
pub async fn hold_local_filament_administration(
    pool: &PgPool,
    session: &Session,
    require_sign_in: bool,
) -> sqlx::Result<Option<PgTransaction<'static>>> {
    let mut guard = pool.begin().await?;
    if !permissions::hold(&mut guard, session, permissions::Action::Administer).await?
        || !filament_sign_in(&mut guard, require_sign_in).await?
    {
        return Ok(None);
    }
    Ok(Some(guard))
}

async fn filament_sign_in(db: &mut PgConnection, require_sign_in: bool) -> sqlx::Result<bool> {
    if !require_sign_in {
        return Ok(true);
    }
    sqlx::query_scalar("select required from sign_in_policy for share")
        .fetch_one(db)
        .await
}

impl Identity for LocalIdentity {
    fn admit<'a>(
        &'a self,
        caller: &'a Caller,
        target: AdmissionTarget,
    ) -> Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>> {
        Box::pin(async move {
            let target = match target {
                AdmissionTarget::Inventory => Target::Inventory,
                AdmissionTarget::Profile => Target::Profile,
                AdmissionTarget::FilamentClients => Target::Clients,
            };
            let access = self.read_access(caller).await?;
            let identity = sign_in::admit_access(&self.inner.host, target, ready(Ok(Some(access))))
                .await
                .map_err(|status| match status {
                    StatusCode::UNAUTHORIZED => IdentityError::NotAdmitted,
                    StatusCode::FORBIDDEN => IdentityError::Forbidden,
                    _ => IdentityError::Unavailable,
                })?;
            Ok(match identity {
                ForwardedIdentity::Guest => Admission::Guest,
                ForwardedIdentity::Admin(profile) | ForwardedIdentity::Member(profile) => {
                    Admission::Profile(profile.into())
                }
            })
        })
    }

    fn authorize<'a>(
        &'a self,
        caller: &'a Caller,
        action: Action,
    ) -> Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>> {
        Box::pin(async move {
            let access = self.read_access(caller).await?;
            if !access.allows(legacy_action(action)) {
                return Err(IdentityError::Forbidden);
            }
            Ok(match access {
                Access::Guest => Admission::Guest,
                Access::Admin { profile, .. } | Access::Member { profile, .. } => {
                    Admission::Profile(profile.into())
                }
            })
        })
    }
}

fn legacy_action(action: Action) -> permissions::Action {
    use permissions::{Action as Legacy, Job};
    match action {
        Action::ViewWorkshop => Legacy::ViewWorkshop,
        Action::ViewProduction => Legacy::ViewProduction,
        Action::MaintainInventory => Legacy::MaintainInventory,
        Action::Submit => Legacy::Submit,
        Action::Assign { machine } => Legacy::Assign {
            printer: machine.into(),
        },
        Action::Personal { owner } => Legacy::Personal(owner.into()),
        Action::ManageRequest { submitter } => Legacy::ManageRequest {
            submitter: submitter.into(),
        },
        Action::Operate { machine, job } => Legacy::Operate {
            printer: machine.into(),
            job: match job {
                JobControl::Idle => Job::Idle,
                JobControl::SubmittedBy(owner) => Job::SubmittedBy(owner.into()),
                JobControl::Observed => Job::Observed,
            },
        },
        Action::Administer => Legacy::Administer,
    }
}
