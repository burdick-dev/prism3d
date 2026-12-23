use prism3d_contracts::host::identity_v1::{Caller, IdentityError, ProfileId};
use prism3d_contracts::host::production_access_v1::{
    GrantRevision, Operation, ProductionAccess, ProductionAccessError, ProductionAccessGrant,
    ProductionSubmitters, RecordedSubmitter, SubmitterAssignment, SubmitterStatus,
};
use prism3d_contracts::machines::MachineId;
use uuid::Uuid;

use super::{Access, LocalIdentity, permissions};
use permissions::Action;

/// Host's status and assignment reads for its registered Production owner.
pub struct LocalProductionSubmitters {
    identity: LocalIdentity,
    access: ProductionAccess,
    history: Uuid,
}

impl LocalProductionSubmitters {
    /// Bind the Production audience and its verified Host history. Keep the
    /// history ID over ordinary restarts and replace it after divergent restore.
    #[must_use]
    pub fn new(identity: LocalIdentity, access: ProductionAccess, history: Uuid) -> Self {
        Self {
            identity,
            access,
            history,
        }
    }

    fn revision(&self, profile: ProfileId, version: i64) -> GrantRevision {
        let profile_namespace = Uuid::new_v5(&self.history, Uuid::from(profile).as_bytes());
        Uuid::new_v5(&profile_namespace, &version.to_be_bytes()).into()
    }

    async fn current_version(
        &self,
        submitter: RecordedSubmitter,
    ) -> Result<Option<i64>, ProductionAccessError> {
        let version =
            sqlx::query_scalar("select access_version from profiles where id=$1 and not suspended")
                .bind(Uuid::from(submitter.profile))
                .fetch_optional(&self.identity.inner.host.pool)
                .await
                .map_err(unavailable)?;
        Ok(version.filter(|&n| self.revision(submitter.profile, n) == submitter.revision))
    }
}

impl ProductionSubmitters for LocalProductionSubmitters {
    fn capture_submitter<'a>(
        &'a self,
        grant: &'a ProductionAccessGrant,
        caller: &'a Caller,
    ) -> Operation<'a, RecordedSubmitter> {
        Box::pin(async move {
            self.access.authorize(grant)?;
            let access = self.identity.read_access(caller).await?;
            if !access.allows(Action::Submit) {
                return Err(IdentityError::Forbidden.into());
            }
            let (profile, version) = match access {
                Access::Guest => return Err(IdentityError::Forbidden.into()),
                Access::Admin { profile, version }
                | Access::Member {
                    profile, version, ..
                } => (profile.into(), version),
            };
            Ok(RecordedSubmitter {
                profile,
                revision: self.revision(profile, version),
            })
        })
    }

    fn submitter_status<'a>(
        &'a self,
        grant: &'a ProductionAccessGrant,
        submitter: RecordedSubmitter,
    ) -> Operation<'a, SubmitterStatus> {
        Box::pin(async move {
            self.access.authorize(grant)?;
            Ok(if self.current_version(submitter).await?.is_some() {
                SubmitterStatus::Current
            } else {
                SubmitterStatus::Held
            })
        })
    }

    fn submitter_assignment<'a>(
        &'a self,
        grant: &'a ProductionAccessGrant,
        submitter: RecordedSubmitter,
        machine: MachineId,
    ) -> Operation<'a, SubmitterAssignment> {
        Box::pin(async move {
            self.access.authorize(grant)?;
            let Some(version) = self.current_version(submitter).await? else {
                return Ok(SubmitterAssignment::Refused);
            };
            let mut db = self
                .identity
                .inner
                .host
                .pool
                .acquire()
                .await
                .map_err(unavailable)?;
            // Re-evaluate the exact same version after waiting for the pool.
            let access = permissions::access(&mut db, submitter.profile.into(), version)
                .await
                .map_err(unavailable)?;
            Ok(
                if access.is_some_and(|access| {
                    access.allows(Action::Assign {
                        printer: machine.into(),
                    })
                }) {
                    SubmitterAssignment::Eligible
                } else {
                    SubmitterAssignment::Refused
                },
            )
        })
    }
}

fn unavailable(error: sqlx::Error) -> ProductionAccessError {
    tracing::error!(%error, "could not check the Production submitter grant");
    ProductionAccessError::Unavailable
}
