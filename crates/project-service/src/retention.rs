//! Storage holds for the trusted production workflow. Not a browser API.
//! Give each independent obligation its own ID. Acquire the next hold before
//! releasing the previous one; a crash must err on the side of retaining bytes.

use sqlx::{PgPool, PgTransaction};
use uuid::Uuid;

#[derive(Clone, Copy, Debug)]
pub enum Target {
    Revision { project: Uuid, revision: Uuid },
    Artifact(Uuid),
}

#[derive(Clone, Copy, Debug)]
pub struct Reference {
    pub id: Uuid,
    pub profile: Uuid,
    pub target: Target,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "project_hold_state", rename_all = "lowercase")]
pub enum State {
    Pending,
    Live,
    Uncertain,
    Released,
    Printed,
}

#[derive(Clone, Copy, Debug)]
pub enum Change {
    Start,
    Uncertain,
    Cancel,
    /// Only after the workflow has resolved the physical outcome and no
    /// print record needs this hold. A disconnect or timeout is not enough.
    Reconciled,
    PrintRecorded,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("reference or original unavailable")]
    Unavailable,
    #[error("reference already used or transition conflicts with its state")]
    Conflict,
    #[error("production reference storage failed")]
    Database(#[from] sqlx::Error),
}

impl State {
    fn after(self, change: Change) -> Result<Self, Error> {
        // A recorded print is permanent. A delayed confirmation must also
        // win a race with release, never the other way around.
        match (self, change) {
            (_, Change::PrintRecorded) | (Self::Printed, _) => Ok(Self::Printed),
            (Self::Pending | Self::Live, Change::Start) => Ok(Self::Live),
            (Self::Live | Self::Uncertain, Change::Uncertain) => Ok(Self::Uncertain),
            (Self::Pending | Self::Released, Change::Cancel)
            | (Self::Live | Self::Uncertain | Self::Released, Change::Reconciled) => {
                Ok(Self::Released)
            }
            _ => Err(Error::Conflict),
        }
    }
}

impl Target {
    fn ids(self) -> (Option<Uuid>, Option<Uuid>, Option<Uuid>) {
        match self {
            Self::Revision { project, revision } => (Some(project), Some(revision), None),
            Self::Artifact(id) => (None, None, Some(id)),
        }
    }

    async fn authorize(self, tx: &mut PgTransaction<'_>, profile: Uuid) -> Result<(), Error> {
        let row = match self {
            Self::Revision { project, revision } => {
                sqlx::query(
                    "select r.id from projects p
                     join project_members m on m.project_id=p.id
                     join project_files f on f.project_id=p.id
                     join project_file_revisions r on r.file_id=f.id
                     where p.id=$1 and r.id=$2 and m.profile_id=$3 and m.access='write'
                       and r.original is not null for share of p,m",
                )
                .bind(project)
                .bind(revision)
                .bind(profile)
                .fetch_optional(&mut **tx)
                .await?
            }
            Self::Artifact(id) => {
                sqlx::query(
                    "select id from project_artifacts where id=$1 and profile_id=$2 for share",
                )
                .bind(id)
                .bind(profile)
                .fetch_optional(&mut **tx)
                .await?
            }
        };
        row.map(|_| ()).ok_or(Error::Unavailable)
    }
}

impl Reference {
    /// Reserve the exact managed identity, not a filename or digest. A retry
    /// returns the persisted state, even after release, and cannot retarget it.
    pub async fn acquire(self, pool: &PgPool) -> Result<State, Error> {
        let mut tx = pool.begin().await?;
        let state = self.acquire_in(&mut tx).await?;
        tx.commit().await?;
        Ok(state)
    }

    pub(crate) async fn acquire_in(self, tx: &mut PgTransaction<'_>) -> Result<State, Error> {
        self.target.authorize(tx, self.profile).await?;
        let (project, revision, artifact) = self.target.ids();
        sqlx::query(
            "insert into project_production_references(id,profile_id,project_id,revision_id,artifact_id)
             values ($1,$2,$3,$4,$5) on conflict (id) do nothing",
        )
        .bind(self.id)
        .bind(self.profile)
        .bind(project)
        .bind(revision)
        .bind(artifact)
        .execute(&mut **tx)
        .await?;
        self.lock(tx).await?.ok_or(Error::Conflict)
    }

    pub(crate) async fn lock(
        self,
        tx: &mut PgTransaction<'_>,
    ) -> Result<Option<State>, sqlx::Error> {
        let (project, revision, artifact) = self.target.ids();
        sqlx::query_scalar(
            "select state from project_production_references where id=$1 and profile_id=$2
             and project_id is not distinct from $3 and revision_id is not distinct from $4
             and artifact_id is not distinct from $5 for update",
        )
        .bind(self.id)
        .bind(self.profile)
        .bind(project)
        .bind(revision)
        .bind(artifact)
        .fetch_optional(&mut **tx)
        .await
    }

    /// Reconcile an existing hold even if access was revoked after submission.
    /// A hold grants neither download rights nor permission to operate a printer.
    pub async fn apply(self, pool: &PgPool, change: Change) -> Result<State, Error> {
        let mut tx = pool.begin().await?;
        let next = self.apply_in(&mut tx, change).await?;
        tx.commit().await?;
        Ok(next)
    }

    pub(crate) async fn apply_in(
        self,
        tx: &mut PgTransaction<'_>,
        change: Change,
    ) -> Result<State, Error> {
        // Starting new work needs current access. Reconciliation and history
        // still have to complete after the submitter loses their membership.
        if matches!(change, Change::Start) {
            self.target.authorize(tx, self.profile).await?;
        }
        let current = self.lock(tx).await?.ok_or(Error::Unavailable)?;
        let next = current.after(change)?;
        if next != current {
            sqlx::query(
                "update project_production_references set state=$2,changed_at=clock_timestamp()
                 where id=$1",
            )
            .bind(self.id)
            .bind(next)
            .execute(&mut **tx)
            .await?;
        }
        Ok(next)
    }
}
