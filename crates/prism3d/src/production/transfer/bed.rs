//! Operator evidence for a verified U1 transfer. No print instruction, no
//! machine-wide clearance flag, and no browser-supplied profile or file.
use axum::http::HeaderMap;
use sqlx::PgTransaction;
use uuid::Uuid;

use super::{
    AppState, AuthenticatedSession, Error, Input, Receipt, Reservation, Selection, Staged, Transfer,
};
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
    caller: AuthenticatedSession,
    input: Input,
    surface: Surface,
    tool: usize,
}

/// What the submitter actually saw. Never default this from the slice.
pub enum BedCheck {
    NotClear,
    Clear { printer: Uuid, installed: Surface },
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

    /// Zero-based logical tool, verified to map directly to the physical head.
    pub fn tool(&self) -> usize {
        self.tool
    }

    pub(super) fn check(&self, row: &Reservation) -> Result<(), Error> {
        if row.input != self.input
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
        let review = BedReview {
            id: Uuid::new_v4(),
            job,
            transfer: destination,
            bed_revision: row.bed_revision,
            input: transfer.selection.input,
            caller: transfer.selection.caller,
            surface: slice.surface,
            tool: slice.tool,
        };
        review.check(&row)?;
        review.save(&mut tx, binding.artifact).await?;
        tx.commit().await?;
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
        let selection = Selection::load(state, headers, review.job).await?;
        if selection.caller != review.caller {
            return Err(Error::Forbidden);
        }
        let BedCheck::Clear { printer, installed } = check else {
            return Err(Error::BedNotClear);
        };
        if printer != review.printer()
            || selection.input != review.input
            || selection.verified != Some(review.transfer)
        {
            return Err(Error::ReviewRequired);
        }
        if installed != review.surface {
            return Err(Blocker::SurfaceMismatch.into());
        }
        let mut transfer = self.original(selection).await?;
        transfer.review = Some(review.clone());
        match transfer.send(state).await? {
            Staged::Present => Ok(()),
            Staged::Uploaded => Err(Error::Conflict),
        }
    }
}

impl BedReview {
    async fn save(&self, tx: &mut PgTransaction<'_>, artifact: Uuid) -> Result<(), Error> {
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
        .bind(self.tool as i16)
        .bind(self.surface)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }
}

impl Transfer {
    /// Same job, grant and printer locks as the final probe and readback.
    /// Enforce expiry here, not just before waiting for the printer.
    pub(crate) async fn record_bed_check(&self, mut guard: PgTransaction<'_>) -> Result<(), Error> {
        let Some(review) = &self.review else {
            return Ok(());
        };
        if !crate::permissions::hold(&mut guard, &review.caller, super::Action::Submit).await? {
            return Err(Error::Forbidden);
        }
        let changed = sqlx::query(
            "update production_bed_reviews set cleared_at=clock_timestamp()
             where id=$1 and cleared_at is null and superseded_at is null
               and reviewed_at <= clock_timestamp()
               and reviewed_at > clock_timestamp() - interval '2 minutes'",
        )
        .bind(review.id)
        .execute(&mut *guard)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(Error::ReviewRequired);
        }
        guard.commit().await?;
        Ok(())
    }
}
