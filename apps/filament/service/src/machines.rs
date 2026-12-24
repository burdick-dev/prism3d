//! Read-only Machines ports received at release composition, with a durable Filament receiver.

use crate::database::Pool;
use std::{collections::HashMap, sync::Arc};

use prism3d_contracts::machines::{
    JobId, materials_v1 as materials, readiness_v1 as placement, usage_v1 as usage,
};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::{history::Change, print_usage, printer_places};

mod checkpoint;
mod occupancy;
mod placement_review;
mod selected_slot;

pub(crate) use occupancy::{Evidence, SpotEvidence, active_place};
pub(crate) use placement_review::{
    HeldPlacement, commit_placement, header_hold, local_target, lock_destination, rejected,
    review_header, rollback_placement, wired,
};
pub(crate) use selected_slot::SelectedSlot;

/// Installed only in releases with Machines. None is not used to report an outage.
pub struct Machines {
    materials: Arc<dyn materials::MaterialsReader>,
    materials_grant: materials::FilamentMaterialsGrant,
    usage: Arc<dyn usage::UsageReader>,
    usage_grant: usage::FilamentUsageGrant,
    placement: Arc<dyn placement::PlacementReader>,
    placement_grant: placement::FilamentPlacementGrant,
    receiver: Mutex<()>,
    reviews: Mutex<HashMap<Uuid, placement_review::ScreenReview>>,
}

/// The receiver has not silently advanced on either a source or local error.
#[derive(Debug, thiserror::Error)]
pub enum CatchUpError {
    #[error("Machines materials: {0}")]
    Materials(materials::ReadError),
    #[error("Machines usage: {0}")]
    Usage(usage::ReadError),
    #[error("Filament receiver: {0}")]
    Store(#[from] sqlx::Error),
    #[error("Filament receiver has conflicting retained evidence")]
    Conflict,
    #[error("Filament recovery must verify its restored history before applying more facts")]
    HistoryUnverifiable,
}

pub(crate) fn invalid_evidence(error: impl std::fmt::Debug) -> CatchUpError {
    tracing::debug!(?error, "invalid retained Machines evidence");
    CatchUpError::Conflict
}

impl Machines {
    /// Register the three existing Machines interfaces without sharing its store.
    pub fn new(
        materials: Arc<dyn materials::MaterialsReader>,
        materials_grant: materials::FilamentMaterialsGrant,
        usage: Arc<dyn usage::UsageReader>,
        usage_grant: usage::FilamentUsageGrant,
        placement: Arc<dyn placement::PlacementReader>,
        placement_grant: placement::FilamentPlacementGrant,
    ) -> Self {
        Self {
            materials,
            materials_grant,
            usage,
            usage_grant,
            placement,
            placement_grant,
            receiver: Mutex::new(()),
            reviews: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) async fn current(
        &self,
    ) -> Result<Vec<materials::CurrentMachine>, materials::ReadError> {
        self.materials.current(&self.materials_grant).await
    }

    /// Run at startup, after a notice or lag, and periodically. Each feed is ordered
    /// independently, and each checked page commits its effects and checkpoint together.
    ///
    /// # Errors
    /// Returns a source or local failure. In particular, expired and divergent histories
    /// never reset to the retained floor or get reconstructed from today's display.
    pub async fn catch_up(&self, pool: &Pool) -> Result<(), CatchUpError> {
        let _receiver = self.receiver.lock().await;
        self.catch_up_materials(pool, true).await?;
        while self.usage_page(pool).await? {}
        Ok(())
    }

    async fn catch_up_materials(&self, pool: &Pool, refresh: bool) -> Result<(), CatchUpError> {
        if self.material_page(pool, refresh).await? {
            while self.material_page(pool, false).await? {}
        }
        Ok(())
    }

    async fn material_page(&self, pool: &Pool, refresh: bool) -> Result<bool, CatchUpError> {
        let after = checkpoint::read(pool.into(), "materials").await?;
        let page = self
            .materials
            .read_changes(&self.materials_grant, after)
            .await
            .map_err(CatchUpError::Materials)?;
        checkpoint::validate(after, page.next(), page.changes().len())
            .map_err(CatchUpError::Materials)?;
        let snapshot = if refresh || !page.changes().is_empty() {
            Some(
                self.materials
                    .current(&self.materials_grant)
                    .await
                    .map_err(CatchUpError::Materials)?,
            )
        } else {
            None
        };
        let mut tx = begin_page(pool, "materials", after).await?;
        if let Some(snapshot) = snapshot {
            printer_places::reconcile(&mut tx, &snapshot).await?;
        }
        let source = page.next().history.source;
        for item in page.changes() {
            match &item.fact {
                materials::MaterialFact::Occupancy(fact) => {
                    occupancy::apply(&mut tx, source, fact).await?
                }
                materials::MaterialFact::AmsDrying(fact) => {
                    crate::ams_drying::apply(&mut tx, source, fact).await?
                }
            }
        }
        checkpoint::save(&mut tx, "materials", page.next()).await?;
        tx.commit().await?;
        Ok(page.more())
    }

    async fn usage_page(&self, pool: &Pool) -> Result<bool, CatchUpError> {
        let after = checkpoint::read(pool.into(), "usage").await?;
        let page = self
            .usage
            .read_changes(&self.usage_grant, after)
            .await
            .map_err(CatchUpError::Usage)?;
        checkpoint::validate(after, page.next(), page.changes().len())
            .map_err(CatchUpError::Usage)?;
        if !page.changes().is_empty() {
            // Machines commits accepted occupancy before publishing its usage.
            // Catch up again after observing the usage snapshot so even a report
            // committed between our two original reads is visible before charging.
            self.catch_up_materials(pool, false).await?;
        }
        let mut summaries = std::collections::HashMap::new();
        for item in page.changes() {
            let job = item.usage.job_id;
            if let std::collections::hash_map::Entry::Vacant(entry) = summaries.entry(job) {
                entry.insert(self.job_summary(job).await);
            }
        }
        let mut tx = begin_page(pool, "usage", after).await?;
        crate::recent_prints::save_summaries(&mut tx, summaries.values().flatten()).await?;
        for item in page.changes() {
            print_usage::apply(&mut tx, page.next().history.source, &item.usage).await?;
        }
        let queued = print_usage::reconcile_unassigned(&mut tx).await?;
        checkpoint::save(&mut tx, "usage", page.next()).await?;
        tx.commit().await?;
        Ok(page.more() || queued)
    }

    async fn job_summary(&self, job: JobId) -> Option<materials::JobSummary> {
        match self.materials.job_summary(&self.materials_grant, job).await {
            Ok(summary) => summary,
            Err(error) => {
                tracing::warn!(%error, "Machines job display metadata is unavailable");
                None
            }
        }
    }
}

async fn begin_page<'a>(
    pool: &'a Pool,
    feed: &str,
    expected: Option<materials::Cursor>,
) -> Result<Change<'a>, CatchUpError> {
    let mut tx = pool.begin().await?;
    print_usage::lock(&mut tx).await?;
    if !print_usage::history_verified(&mut tx).await? {
        return Err(CatchUpError::HistoryUnverifiable);
    }
    if checkpoint::read((&mut tx).into(), feed).await? != expected {
        return Err(CatchUpError::Conflict);
    }
    Ok(tx)
}
