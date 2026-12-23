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
use crate::printers::{self, Sessions, transfer as port, u1};

use self::port::{MAX_GCODE, Staged};

#[derive(Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "production_transfer_receipt", rename_all = "snake_case")]
enum Receipt {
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

pub(super) struct Transfer {
    selection: Selection,
    #[cfg(unix)]
    review: Option<bed::Verification>,
    bytes: Bytes,
    checksum: String,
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
        .send(state.printer.sessions(), &state.pool)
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
        .or(Err(Error::Unavailable))?;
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
    pub(super) async fn send(self, sessions: &Sessions, pool: &PgPool) -> Result<Staged, Error> {
        let input = &self.selection.input;
        let printer = input.printer_id;
        let reviewed = self.selection.reviewed_slice();
        let workflow = Workflow {
            pool: pool.clone(),
            selection: self.selection,
            #[cfg(unix)]
            review: self.review,
            #[cfg(unix)]
            original_size: self.bytes.len(),
        };
        let request = port::Request {
            bytes: self.bytes,
            checksum: self.checksum,
            revision: workflow.selection.input.printer_revision,
            model: workflow.selection.input.printer_model.clone(),
            reviewed,
        };
        sessions.stage(printer, request, workflow).await
    }

    #[cfg(unix)]
    async fn inspect_u1(&self) -> Result<u1::Slice, Error> {
        Ok(self
            .selection
            .reviewed_slice()
            .inspect(self.bytes.clone())
            .await?)
    }
}

impl Selection {
    fn reviewed_slice(&self) -> u1::Reviewed {
        let reviewed = &self.input.requirements;
        u1::Reviewed {
            nozzle_microns: reviewed.nozzle_microns,
            materials: reviewed.materials.clone(),
        }
    }

    /// Serialize with revocation, reconfiguration and outcome reporting.
    /// A command waiting in the session inbox holds no connection or grant.
    async fn lock(&self, pool: &PgPool) -> Result<(PgTransaction<'static>, Reservation), Error> {
        let mut tx = pool.begin().await?;
        let row = Reservation::lock(&mut tx, self.job, &self.caller).await?;
        if row.input != self.input {
            return Err(Error::Conflict);
        }
        Ok((tx, row))
    }
}

struct Workflow {
    pool: PgPool,
    selection: Selection,
    #[cfg(unix)]
    review: Option<bed::Verification>,
    #[cfg(unix)]
    original_size: usize,
}

impl port::Continuation for Workflow {
    type Error = Error;
    type Guard = PgTransaction<'static>;
    #[cfg(unix)]
    type Attempt<'a> = bed::start::Dispatch<'a>;

    #[cfg(unix)]
    async fn verified_destination(&self) -> Result<Option<port::Verification>, Error> {
        let Some(review) = &self.review else {
            return Ok(None);
        };
        // The queued request does not carry the authority to do a readback.
        // Recheck the reservation and review after waiting in the inbox.
        let (_guard, row) = self.selection.lock(&self.pool).await?;
        review.bed.check(&row)?;
        Ok(Some(review.probe()))
    }

    /// Commit before writing to the device. Even a crash after the first
    /// byte must leave subsequent callers on the read-only path.
    async fn reserve(&self) -> Result<port::Reservation<Self::Guard>, Error> {
        // Storage reads and the live probe can both be slow. Recheck the
        // existing holds without acquiring new ones or holding workshop locks.
        #[cfg(unix)]
        if let Some(staging) = &self.selection.staging {
            let digest = staging.digest(&self.selection.artifact()?, "check").await?;
            if self.selection.input.original_sha256.as_deref() != Some(&digest) {
                return Err(Error::Conflict);
            }
        }
        let (mut tx, existing) = self.selection.lock(&self.pool).await?;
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
            return Ok(port::Reservation {
                destination: id,
                guard: tx,
                fresh: false,
            });
        }
        let id = sqlx::query_scalar(
            "update production_jobs set transfer_id=gen_random_uuid() where id=$1 returning transfer_id",
        )
        .bind(self.selection.job)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        let (guard, current) = self.selection.lock(&self.pool).await?;
        if current.transfer_id != Some(id) {
            return Err(Error::Conflict);
        }
        Ok(port::Reservation {
            destination: id,
            guard,
            fresh: true,
        })
    }

    /// No network deadline covers this transaction. Until it commits, even
    /// an exact readback is insufficient to classify the upload as safe.
    async fn record_receipt(
        &self,
        mut guard: Self::Guard,
        receipt: port::Receipt,
    ) -> Result<(), Error> {
        let receipt = match receipt {
            port::Receipt::Verified => Receipt::Verified,
            port::Receipt::UnexpectedPrint => Receipt::UnexpectedPrint,
        };
        sqlx::query("update production_jobs set transfer_receipt=$2 where id=$1")
            .bind(self.selection.job)
            .bind(receipt)
            .execute(&mut *guard)
            .await?;
        guard.commit().await?;
        Ok(())
    }

    #[cfg(unix)]
    async fn record_verification(
        &self,
        guard: Self::Guard,
    ) -> Result<Option<Self::Attempt<'_>>, Error> {
        let review = self.review.as_ref().ok_or(Error::ReviewRequired)?;
        review.record(self, guard).await
    }
}

impl From<port::Error> for Error {
    fn from(error: port::Error) -> Self {
        match error {
            port::Error::Invalid => Self::Invalid,
            port::Error::Preflight(blocker) => Self::Preflight(blocker),
            port::Error::Conflict => Self::Conflict,
            port::Error::StartUncertain => Self::StartUncertain,
            port::Error::Unsupported => Self::Unsupported,
            port::Error::Unavailable => Self::Unavailable,
            port::Error::Unverified => Self::Unverified,
            port::Error::UnexpectedPrint => Self::UnexpectedPrint,
        }
    }
}
