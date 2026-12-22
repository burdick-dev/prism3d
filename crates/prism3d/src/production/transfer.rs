//! Authorize a transfer of the exact claimed original. The workflow owns
//! the durable destination; only the printer session may contact the device.
#[cfg(unix)]
pub(super) mod bed;
pub(super) mod recovery;

use axum::http::HeaderMap;
use bytes::Bytes;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, PgTransaction, types::Json};
use uuid::Uuid;

use super::{Action, AppState, AuthenticatedSession, Error, begin, jobs};
use crate::printers;

pub(super) const MAX_GCODE: usize = 64 * 1024 * 1024;

/// Evidence about bytes only. Neither result is a dispatch authorization.
#[derive(Debug, PartialEq, Eq)]
pub enum Staged {
    Uploaded,
    /// A previously verified transfer still matches. No new upload was sent.
    Present,
}

#[derive(Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "production_transfer_receipt", rename_all = "snake_case")]
pub(crate) enum Receipt {
    Verified,
    UnexpectedPrint,
}

#[derive(Clone, sqlx::FromRow, PartialEq)]
struct Input {
    submitter: Uuid,
    request_id: Uuid,
    artifact_id: Option<Uuid>,
    printer_id: Uuid,
    printer_revision: Option<Uuid>,
    printer_model: Option<String>,
    original_sha256: Option<Vec<u8>>,
    requirements: Json<super::Requirements>,
}

#[derive(sqlx::FromRow)]
struct Reservation {
    #[sqlx(flatten)]
    input: Input,
    #[sqlx(flatten)]
    demand: jobs::Demand,
    transfer_id: Option<Uuid>,
    transfer_receipt: Option<Receipt>,
    #[sqlx(skip)]
    bed_revision: Uuid,
}

pub(crate) struct Transfer {
    selection: Selection,
    #[cfg(unix)]
    review: Option<bed::Verification>,
    pub bytes: Bytes,
    pub checksum: String,
}

pub(super) struct Selection {
    caller: AuthenticatedSession,
    job: Uuid,
    input: Input,
    #[cfg(unix)]
    pub(super) staging: Option<super::ArtifactStaging>,
    #[cfg(unix)]
    verified: Option<Uuid>,
}

/// Trusted workflow only. Supply the inspected, authorized Projects original
/// under the job's storage hold, not a browser upload or a reconstructed ZIP.
/// Initially limited to one loose G-code file and a known target profile.
pub async fn stage_gcode(
    state: &AppState,
    headers: &HeaderMap,
    job: Uuid,
    bytes: Bytes,
) -> Result<Staged, Error> {
    Selection::load(state, headers, job)
        .await?
        .transfer(bytes)
        .await?
        .send(state)
        .await
}

impl Selection {
    pub(super) async fn load(
        state: &AppState,
        headers: &HeaderMap,
        job: Uuid,
    ) -> Result<Self, Error> {
        let (mut tx, caller) = begin(state, headers, Action::Submit).await?;
        let row = Reservation::lock(&mut tx, job, &caller).await?;
        Self::from_locked(job, caller, row)
    }

    fn from_locked(
        job: Uuid,
        caller: AuthenticatedSession,
        row: Reservation,
    ) -> Result<Self, Error> {
        let input = row.input;
        if input.requirements.format != super::Format::Gcode
            || input.requirements.model.is_none()
            || input.requirements.model != input.printer_model
            || input.original_sha256.is_none()
        {
            return Err(Error::Unsupported);
        }
        Ok(Self {
            caller,
            job,
            input,
            #[cfg(unix)]
            staging: None,
            #[cfg(unix)]
            verified: row
                .transfer_id
                .filter(|_| row.transfer_receipt == Some(Receipt::Verified)),
        })
    }

    #[cfg(unix)]
    pub(super) fn artifact(&self) -> Result<super::projects::Binding, Error> {
        if self.input.submitter != self.caller.profile_id {
            return Err(Error::Forbidden);
        }
        Ok(super::projects::Binding {
            artifact: self.input.artifact_id.ok_or(Error::Unsupported)?,
            request: self.input.request_id,
            job: self.job,
            profile: self.caller.profile_id,
        })
    }

    pub(super) async fn transfer(self, bytes: Bytes) -> Result<Transfer, Error> {
        let checksum = checked_digest(bytes.clone(), self.input.original_sha256.as_deref()).await?;
        Ok(Transfer {
            selection: self,
            #[cfg(unix)]
            review: None,
            bytes,
            checksum,
        })
    }
}

async fn checked_digest(bytes: Bytes, expected: Option<&[u8]>) -> Result<String, Error> {
    if bytes.is_empty() || bytes.len() > MAX_GCODE {
        return Err(Error::Invalid);
    }
    let actual = tokio::task::spawn_blocking(move || Sha256::digest(&bytes))
        .await
        .map_err(|_join_error| Error::Unavailable)?;
    if Some(&actual[..]) != expected {
        return Err(Error::Invalid);
    }
    Ok(format!("{actual:x}"))
}

impl Reservation {
    /// Only the individual job needs an exclusive lock. Other printers can
    /// transfer their copies of this request while its selection stays fixed.
    async fn lock(
        tx: &mut PgTransaction<'_>,
        job: Uuid,
        caller: &AuthenticatedSession,
    ) -> Result<Self, Error> {
        let row = Self::lock_current(tx, job, caller).await?;
        // Separate statement after acquiring the job lock: an earlier
        // transaction might have committed its attempt while we waited.
        if recovery::attempted(tx, job).await?.is_some() {
            return Err(Error::StartAttempted);
        }
        Ok(row)
    }

    /// Dispatch must also check the exact committed, unresolved marker.
    async fn lock_current(
        tx: &mut PgTransaction<'_>,
        job: Uuid,
        caller: &AuthenticatedSession,
    ) -> Result<Self, Error> {
        let mut row = sqlx::query_as::<_, Self>(
            "select j.request_id,j.printer_id,j.printer_revision,j.printer_model,j.transfer_id,j.transfer_receipt,
                    r.artifact_id,r.original_sha256,r.requirements,r.assigned_printer,r.copies,
                    s.submitter,s.grant_version
             from production_jobs j join production_requests r on r.id=j.request_id
             join production_submissions s on s.id=r.submission_id
             where j.id=$1 and j.outcome is null for update of j for share of r",
        )
        .bind(job)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Error::Missing)?;
        let printer = row.input.printer_id;
        let current = printers::lock_idle(tx, printer)
            .await?
            .ok_or(Error::Conflict)?;
        row.bed_revision = current.bed_revision;
        row.demand.authorize(tx, caller, printer).await?;
        if row.transfer_receipt == Some(Receipt::UnexpectedPrint) {
            return Err(Error::UnexpectedPrint);
        }
        if row.demand.assigned_printer.is_some_and(|id| id != printer)
            || Some(current.revision) != row.input.printer_revision
            || current.model != row.input.printer_model
        {
            return Err(Error::Conflict);
        }
        Ok(row)
    }
}

impl Transfer {
    pub(super) async fn send(self, state: &AppState) -> Result<Staged, Error> {
        state
            .sessions
            .stage(self.selection.input.printer_id, self)
            .await
    }

    pub(crate) async fn inspect_u1(&self) -> Result<super::u1::Slice, Error> {
        let bytes = self.bytes.clone();
        let slice = tokio::task::spawn_blocking(move || super::u1::Slice::inspect(&bytes))
            .await
            .map_err(|_join_error| Error::Unavailable)??;
        slice.compare(&self.selection.input.requirements)?;
        Ok(slice)
    }

    pub(crate) fn matches(&self, revision: Uuid, model: &str) -> bool {
        self.selection.input.printer_revision == Some(revision)
            && self.selection.input.printer_model.as_deref() == Some(model)
    }

    /// Serialize with revocation, reconfiguration and outcome reporting.
    /// A command waiting in the session inbox holds no connection or grant.
    async fn lock(&self, pool: &PgPool) -> Result<(PgTransaction<'static>, Reservation), Error> {
        let mut tx = pool.begin().await?;
        let row = Reservation::lock(&mut tx, self.selection.job, &self.selection.caller).await?;
        if row.input != self.selection.input {
            return Err(Error::Conflict);
        }
        Ok((tx, row))
    }

    /// Commit before writing to the device. Even a crash after the first
    /// byte must leave subsequent callers on the read-only path.
    pub(crate) async fn reserve(
        &self,
        pool: &PgPool,
    ) -> Result<(PgTransaction<'static>, Uuid, bool), Error> {
        // Storage reads and the live probe can both be slow. Recheck the
        // existing holds without acquiring new ones or holding workshop locks.
        #[cfg(unix)]
        if let Some(staging) = &self.selection.staging {
            let digest = staging.digest(&self.selection.artifact()?, "check").await?;
            if self.selection.input.original_sha256.as_deref() != Some(&digest) {
                return Err(Error::Conflict);
            }
        }
        let (mut tx, existing) = self.lock(pool).await?;
        // Clearance and start checks are strictly read-only at the device.
        // Losing a receipt can never turn either into a new upload.
        #[cfg(unix)]
        if let Some(review) = &self.review {
            review.bed.check(&existing)?;
        }
        if let Some(id) = existing.transfer_id {
            if existing.transfer_receipt != Some(Receipt::Verified) {
                return Err(Error::ReconciliationRequired);
            }
            return Ok((tx, id, false));
        }
        let id = sqlx::query_scalar(
            "update production_jobs set transfer_id=gen_random_uuid() where id=$1 returning transfer_id",
        )
        .bind(self.selection.job)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        let (guard, current) = self.lock(pool).await?;
        if current.transfer_id != Some(id) {
            return Err(Error::Conflict);
        }
        Ok((guard, id, true))
    }

    /// No network deadline covers this transaction. Until it commits, even
    /// an exact readback is insufficient to classify the upload as safe.
    pub(crate) async fn record_receipt(
        &self,
        mut guard: PgTransaction<'_>,
        receipt: Receipt,
    ) -> Result<(), Error> {
        sqlx::query("update production_jobs set transfer_receipt=$2 where id=$1")
            .bind(self.selection.job)
            .bind(receipt)
            .execute(&mut *guard)
            .await?;
        guard.commit().await?;
        Ok(())
    }
}
