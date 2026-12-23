//! Persist this session's material observations before publishing a wake or
//! making their timestamp available to the independent usage writer.

use chrono::{DateTime, Utc};
use tokio::sync::watch;

use super::{PrinterStatus, Session, Sessions};
use crate::printers::usage::OccupancyStamps;

impl Sessions {
    /// Coalescing post-commit material wakes, never occupancy evidence.
    /// Subscribe before reading and still catch up periodically after a lapse.
    pub fn material_wakes(&self) -> watch::Receiver<()> {
        self.material_wakes.subscribe()
    }

    pub(in crate::printers) fn material_changed(&self) {
        let _ = self.material_wakes.send(());
    }
}

#[derive(PartialEq, Eq)]
pub(super) enum MaterialStatus {
    Offline,
    Online { job: Option<String> },
}

impl MaterialStatus {
    fn from_poll(update: &PrinterStatus) -> Self {
        if update.state == "unavailable" {
            Self::Offline
        } else {
            Self::Online {
                job: update
                    .job_state
                    .as_deref()
                    .filter(|state| matches!(*state, "printing" | "paused"))
                    .map(str::to_owned),
            }
        }
    }
}

impl Session {
    pub(super) async fn record_materials(
        &mut self,
        update: &PrinterStatus,
        observed_at: DateTime<Utc>,
    ) -> OccupancyStamps {
        let status = MaterialStatus::from_poll(update);
        let status_changed = self.material_status.as_ref() != Some(&status);
        self.material_status = Some(status);
        let (stamps, positions_changed) = self
            .positions
            .record(&self.pool, self.id, update, observed_at)
            .await;
        let drying_changed = match self
            .drying
            .record_at(&self.pool, self.id, update, observed_at, stamps.is_some())
            .await
        {
            Ok(changed) => changed,
            Err(error) => {
                self.drying.interrupt();
                tracing::warn!(printer = %self.id, %error, "drying runs were not recorded");
                false
            }
        };
        if status_changed || positions_changed || drying_changed {
            let _ = self.material_wakes.send(());
        }
        stamps.unwrap_or_default()
    }
}
