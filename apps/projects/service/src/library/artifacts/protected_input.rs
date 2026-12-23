//! The Projects-owned `resolve` and `prepare` operations of protected input v1.
//! Execution authority, dispatch and reconciliation are not part of this adapter.

mod holds;

use std::sync::Arc;

use prism3d_contracts::host::identity_v1::{
    Action, Admission, Caller, Identity, IdentityError, ProfileId,
};
use prism3d_contracts::projects::protected_input_v1::{
    ArtifactId, BoundInput, ByteCount, InputError, InputFormat, InputSelection, Original, Plate,
    Preparation, Prepared, ProductionInputGrant, ProjectsAccess, ProjectsHistory, Sha256Digest,
    Source,
};
use sqlx::PgTransaction;
use uuid::Uuid;

use super::{Library, lifecycle, records};
use crate::library::{ApiError, settings};

/// Projects' adapter for resolving and holding an inspected loose G-code upload.
/// It neither exposes bytes nor implements the execution or recovery ports.
pub struct LooseInput {
    library: Library,
    access: ProjectsAccess,
    identity: Arc<dyn Identity>,
    history: ProjectsHistory,
}

impl LooseInput {
    pub(crate) fn new(
        library: Library,
        access: ProjectsAccess,
        identity: Arc<dyn Identity>,
        history: ProjectsHistory,
    ) -> Self {
        Self {
            library,
            access,
            identity,
            history,
        }
    }

    /// Resolve and verify the owner's exact upload without taking a hold.
    ///
    /// # Errors
    /// Refuses unauthorized, unsupported, unavailable or unverifiable input.
    pub async fn resolve(
        &self,
        grant: &ProductionInputGrant,
        caller: &Caller,
        selection: InputSelection,
    ) -> Result<BoundInput, InputError> {
        let submitter = self.submitter(grant, caller).await?;
        let artifact = loose_artifact(selection)?;
        let mut tx = self.lock_owned(submitter, artifact).await?;
        let original = self.verify(&mut tx, submitter, artifact).await?;
        Ok(BoundInput {
            history: self.history,
            submitter,
            selection,
            original,
        })
    }

    /// Acquire the exact request and optional independent execution hold in
    /// one Projects transaction. An exact retry reads status without rearming.
    ///
    /// # Errors
    /// Also refuses stale histories and conflicting bindings. Failure never
    /// cancels any previously committed hold.
    pub async fn prepare(
        &self,
        grant: &ProductionInputGrant,
        caller: &Caller,
        preparation: Preparation,
    ) -> Result<Prepared, InputError> {
        let submitter = self.submitter(grant, caller).await?;
        let input = preparation.input;
        if submitter != input.submitter {
            return Err(InputError::Forbidden);
        }
        input.check_history(self.history)?;
        let artifact = loose_artifact(input.selection)?;
        let id = Uuid::from(artifact);
        if input.original.id != id.into() || input.original.format != InputFormat::Gcode {
            return Err(InputError::Conflict);
        }
        let mut tx = self.lock_owned(submitter, artifact).await?;
        let holds = holds::Acquisition::read(&mut tx, preparation, id).await?;
        if holds.needs_verification()
            && self.verify(&mut tx, submitter, artifact).await? != input.original
        {
            return Err(InputError::Conflict);
        }
        let prepared = holds.acquire(&mut tx).await?;
        tx.commit().await.map_err(database_failure)?;
        Ok(prepared)
    }

    async fn submitter(
        &self,
        grant: &ProductionInputGrant,
        caller: &Caller,
    ) -> Result<ProfileId, InputError> {
        self.access.input(grant)?;
        match self.identity.authorize(caller, Action::Submit).await {
            Ok(Admission::Profile(profile)) => Ok(profile),
            Ok(Admission::Guest) | Err(IdentityError::NotAdmitted | IdentityError::Forbidden) => {
                Err(InputError::Forbidden)
            }
            Err(IdentityError::Unavailable) => Err(InputError::Unavailable),
        }
    }

    async fn lock_owned(
        &self,
        submitter: ProfileId,
        artifact: ArtifactId,
    ) -> Result<PgTransaction<'_>, InputError> {
        let mut tx = self.library.pool.begin().await.map_err(database_failure)?;
        if !records::lock_owned(&mut tx, submitter.into(), artifact.into())
            .await
            .map_err(database_failure)?
        {
            return Err(InputError::Forbidden);
        }
        Ok(tx)
    }

    async fn verify(
        &self,
        tx: &mut PgTransaction<'_>,
        submitter: ProfileId,
        artifact: ArtifactId,
    ) -> Result<Original, InputError> {
        lifecycle::require_usable(tx, artifact.into())
            .await
            .map_err(usable_error)?;
        let record = records::get(&mut **tx, submitter.into(), artifact.into())
            .await
            .map_err(usable_error)?;
        let size = record
            .loose_gcode_size()
            .ok_or(InputError::UnsupportedInput)?;
        let original = Original {
            // A standalone artifact has one immutable original, independent of
            // its content hash and storage location.
            id: Uuid::from(artifact).into(),
            digest: Sha256Digest(record.original.sha256.bytes()),
            size: ByteCount(size),
            format: InputFormat::Gcode,
        };
        let lease = self.library.begin_transfer().map_err(unavailable)?;
        let backend = settings::backend(tx, &self.library, record.location_id)
            .await
            .map_err(unavailable)?;
        record
            .original
            .verify(&backend, &lease)
            .await
            .map_err(|error| {
                tracing::debug!(?error, "Projects could not verify a selected original");
                InputError::OriginalUnverified
            })?;
        Ok(original)
    }
}

fn loose_artifact(selection: InputSelection) -> Result<ArtifactId, InputError> {
    match (selection.source, selection.plate) {
        (Source::Artifact(artifact), Plate::Loose) => Ok(artifact),
        (Source::Artifact(_), Plate::Numbered(_)) | (Source::Revision { .. }, _) => {
            Err(InputError::UnsupportedInput)
        }
    }
}

fn usable_error(error: ApiError) -> InputError {
    use axum::http::StatusCode;
    match error.0 {
        StatusCode::NOT_FOUND | StatusCode::CONFLICT => InputError::InputMissing,
        _ => unavailable(error),
    }
}

fn unavailable(error: ApiError) -> InputError {
    tracing::debug!(?error, "Projects could not resolve a selected original");
    InputError::Unavailable
}

fn database_failure(error: sqlx::Error) -> InputError {
    tracing::error!(
        code = ?error.as_database_error().and_then(|cause| cause.code()),
        "Projects could not access protected input"
    );
    InputError::Unavailable
}
