//! Operator evidence for a verified U1 transfer. No print instruction, no
//! machine-wide clearance flag, and no browser-supplied profile or file.
pub(in crate::production) mod start;

use axum::http::HeaderMap;
use sqlx::PgTransaction;
use uuid::Uuid;

use super::{
    AppState, AuthenticatedSession, Error, Input, Receipt, Reservation, Selection, Staged, Transfer,
};
use crate::printers::{PlateAdvisory, PlateProbe};
use crate::production::ArtifactStaging;
use crate::production::u1::{Blocker, Surface};

/// A short-lived review held by the trusted workflow, not a client DTO.
/// Copies refer to one database decision and cannot refresh its lifetime.
#[derive(Clone)]
pub struct BedReview {
    id: Uuid,
    job: Uuid,
    transfer: Uuid,
    bed_revision: Uuid,
    bed_changes: tokio::sync::watch::Receiver<()>,
    caller: AuthenticatedSession,
    input: Input,
    surface: Surface,
    tool: usize,
    advisory: Option<PlateAdvisory>,
}

/// What the submitter actually saw. Never default this from the slice.
pub enum BedCheck {
    NotClear,
    Clear { printer: Uuid, installed: Surface },
}

#[derive(Clone, Copy)]
enum Step {
    Clear,
    Confirm,
    Dispatch,
}

pub(super) struct Verification {
    pub(super) bed: BedReview,
    step: Step,
}

impl BedReview {
    pub fn job(&self) -> Uuid {
        self.job
    }

    pub fn printer(&self) -> Uuid {
        self.input.printer_id
    }

    pub fn surface(&self) -> Surface {
        self.surface
    }

    /// A point-in-time hint for this review, not an answer to the bed check.
    /// None means the workshop did not enable automatic checks.
    pub fn plate_advisory(&self) -> Option<PlateAdvisory> {
        self.advisory
    }

    /// Zero-based logical tool, verified to map directly to the physical head.
    pub fn tool(&self) -> usize {
        self.tool
    }

    pub(super) fn check(&self, row: &Reservation) -> Result<(), Error> {
        if !matches!(self.bed_changes.has_changed(), Ok(false))
            || row.input != self.input
            || row.bed_revision != self.bed_revision
            || row.transfer_id != Some(self.transfer)
            || row.transfer_receipt != Some(Receipt::Verified)
        {
            return Err(Error::ReviewRequired);
        }
        Ok(())
    }
}

impl ArtifactStaging {
    /// Present the required surface only after checking the protected original.
    /// A new review supersedes any earlier answer, even for identical bytes.
    pub async fn review_bed(
        &self,
        state: &AppState,
        headers: &HeaderMap,
        job: Uuid,
    ) -> Result<BedReview, Error> {
        let selection = Selection::load(state, headers, job).await?;
        let binding = selection.artifact()?;
        let destination = selection.verified.ok_or(Error::ReviewRequired)?;
        if selection.input.printer_model.as_deref() != Some("snapmaker-u1") {
            return Err(Error::Unsupported);
        }
        let transfer = self.original(selection).await?;
        let slice = transfer.inspect_u1().await?;
        let (mut tx, row) = transfer.lock(&state.pool).await?;
        let mut review = BedReview {
            id: Uuid::new_v4(),
            job,
            transfer: destination,
            bed_revision: row.bed_revision,
            bed_changes: state.sessions.bed_changes(row.input.printer_id)?,
            input: transfer.selection.input,
            caller: transfer.selection.caller,
            surface: slice.surface,
            tool: slice.tool,
            advisory: None,
        };
        review.check(&row)?;
        let probe = PlateProbe::configured(&mut tx, review.printer()).await?;
        review.save(&mut tx, binding.artifact).await?;
        tx.commit().await?;
        if let Some(probe) = probe {
            review.advisory = Some(review.compare_plate(state, probe).await?);
        }
        Ok(review)
    }

    /// Re-read the protected original and the printer copy, without allowing
    /// an upload. Only the printer session can finish this decision.
    pub async fn clear_bed(
        &self,
        state: &AppState,
        headers: &HeaderMap,
        review: &BedReview,
        check: BedCheck,
    ) -> Result<(), Error> {
        let selection = review.answer(state, headers, Step::Clear).await?;
        let BedCheck::Clear { printer, installed } = check else {
            return Err(Error::BedNotClear);
        };
        if printer != review.printer() {
            return Err(Error::ReviewRequired);
        }
        if installed != review.surface {
            return Err(Blocker::SurfaceMismatch.into());
        }
        self.verify(state, selection, review, Step::Clear).await
    }

    async fn verify(
        &self,
        state: &AppState,
        selection: Selection,
        review: &BedReview,
        step: Step,
    ) -> Result<(), Error> {
        let mut transfer = self.original(selection).await?;
        transfer.review = Some(Verification {
            bed: review.clone(),
            step,
        });
        match transfer.send(state).await? {
            Staged::Present => Ok(()),
            Staged::Uploaded => Err(Error::Conflict),
        }
    }
}

impl BedReview {
    async fn compare_plate(
        &self,
        state: &AppState,
        probe: PlateProbe,
    ) -> Result<PlateAdvisory, Error> {
        let revision = probe.revision();
        let advisory = probe
            .run(&state.pool, &state.cameras, self.bed_revision)
            .await;
        // A newer review wins even if this camera was the last to respond.
        // Never refresh the review's lifetime, spend its answer or hold locks over I/O.
        let mut tx = state.pool.begin().await?;
        let row = Reservation::lock(&mut tx, self.job, &self.caller).await?;
        self.check(&row)?;
        let current: bool = sqlx::query_scalar(
            "select exists(select from production_bed_reviews where id=$1
             and superseded_at is null and answered_at is null
             and reviewed_at > clock_timestamp() - interval '2 minutes')",
        )
        .bind(self.id)
        .fetch_one(&mut *tx)
        .await?;
        if !current {
            return Err(Error::ReviewRequired);
        }
        if !PlateProbe::current(&mut tx, self.printer(), revision).await? {
            return Ok(PlateAdvisory::Unavailable);
        }
        Ok(advisory)
    }

    /// Spend each step before network I/O. A delayed duplicate must never
    /// become a positive answer after an outage or failed live probe.
    async fn answer(
        &self,
        state: &AppState,
        headers: &HeaderMap,
        step: Step,
    ) -> Result<Selection, Error> {
        let (mut tx, caller) = super::begin(state, headers, super::Action::Submit).await?;
        if caller != self.caller {
            return Err(Error::Forbidden);
        }
        let row = Reservation::lock(&mut tx, self.job, &caller).await?;
        self.check(&row)?;
        let changed = match step {
            Step::Clear => {
                sqlx::query(
                    "update production_bed_reviews set answered_at=clock_timestamp()
                     where id=$1 and answered_at is null and superseded_at is null
                       and reviewed_at <= clock_timestamp()
                       and reviewed_at > clock_timestamp() - interval '2 minutes'",
                )
                .bind(self.id)
                .execute(&mut *tx)
                .await?
            }
            Step::Confirm => start::request(&mut tx, self.id).await?,
            Step::Dispatch => start::claim(&mut tx, self.id).await?,
        };
        if changed.rows_affected() != 1 {
            return Err(Error::ReviewRequired);
        }
        tx.commit().await?;
        Selection::from_locked(self.job, caller, row)
    }

    async fn save(&self, tx: &mut PgTransaction<'_>, artifact: Uuid) -> Result<(), Error> {
        let tool = i16::try_from(self.tool).map_err(|_no_such_tool| Error::Unsupported)?;
        // The caller holds the job row, serializing this with answers and
        // other reviews. Supersession must never erase who cleared a bed.
        sqlx::query(
            "update production_bed_reviews set superseded_at=clock_timestamp()
             where job_id=$1 and superseded_at is null",
        )
        .bind(self.job)
        .execute(&mut **tx)
        .await?;
        sqlx::query(
            "insert into production_bed_reviews
             (id,job_id,request_id,artifact_id,original_sha256,transfer_id,printer_id,
              printer_revision,bed_revision,operator_id,grant_version,requirements,tool,surface)
             values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
        )
        .bind(self.id)
        .bind(self.job)
        .bind(self.input.request_id)
        .bind(artifact)
        .bind(&self.input.original_sha256)
        .bind(self.transfer)
        .bind(self.printer())
        .bind(self.input.printer_revision)
        .bind(self.bed_revision)
        .bind(self.caller.profile_id)
        .bind(self.caller.version)
        .bind(&self.input.requirements)
        .bind(tool)
        .bind(self.surface)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }
}

impl Transfer {
    pub(crate) fn checks_start(&self) -> bool {
        self.review
            .as_ref()
            .is_some_and(|check| matches!(check.step, Step::Confirm | Step::Dispatch))
    }

    /// Each verification may only read the previously verified destination.
    /// Recheck the reservation after waiting in the printer's inbox.
    pub(crate) async fn verified_destination(
        &self,
        pool: &sqlx::PgPool,
    ) -> Result<Option<Uuid>, Error> {
        let Some(review) = &self.review else {
            return Ok(None);
        };
        let (_guard, row) = self.lock(pool).await?;
        review.bed.check(&row)?;
        Ok(Some(review.bed.transfer))
    }

    /// The final reservation check already holds the current job, grant and
    /// printer locks. Enforce expiry here, not just before printer I/O.
    pub(crate) async fn record_verification(
        &self,
        mut guard: PgTransaction<'_>,
    ) -> Result<Option<start::Dispatch<'_>>, Error> {
        let review = self.review.as_ref().ok_or(Error::ReviewRequired)?;
        let id = review.bed.id;
        let changed = match review.step {
            Step::Clear => sqlx::query(
                "update production_bed_reviews set cleared_at=clock_timestamp()
                 where id=$1 and answered_at is not null and cleared_at is null and superseded_at is null
                   and reviewed_at <= clock_timestamp()
                   and reviewed_at > clock_timestamp() - interval '2 minutes'",
            )
            .bind(id)
            .execute(&mut *guard)
            .await?,
            Step::Confirm => start::authorize(&mut guard, id).await?,
            Step::Dispatch => start::consume(&mut guard, id).await?,
        };
        if changed.rows_affected() != 1 {
            return Err(Error::ReviewRequired);
        }
        guard.commit().await?;
        Ok(matches!(review.step, Step::Dispatch).then(|| start::Dispatch(self)))
    }
}
