//! The deployment chooses the product. A failed workshop query never changes it.

use crate::{AppState, Failure, machines::CatchUpError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Bundled,
    Standalone,
    HomeAssistant,
}

impl Mode {
    pub(crate) fn parse(value: Option<&str>) -> Result<Self, String> {
        match value {
            None | Some("bundled") => Ok(Self::Bundled),
            Some("standalone") => Ok(Self::Standalone),
            Some("home-assistant") => Ok(Self::HomeAssistant),
            Some(_) => Err("FILAMENT_MODE must be bundled, standalone or home-assistant".into()),
        }
    }

    pub(crate) fn has_printers(self) -> bool {
        self == Self::Bundled
    }
}

impl AppState {
    /// Call only for editors and integrations; guest reads never apply a move.
    pub(crate) async fn reconcile_moves(&self) -> Result<(), sqlx::Error> {
        self.reconcile_prints().await
    }

    pub(crate) async fn reconcile_prints(&self) -> Result<(), sqlx::Error> {
        match self.read_machines().await {
            Ok(()) => Ok(()),
            Err(CatchUpError::Store(error)) => Err(error),
            Err(error) => {
                // A failed producer cannot erase the locally committed inventory.
                tracing::warn!(%error, "showing last-known Filament state");
                Ok(())
            }
        }
    }

    /// Deleting inventory could discard a just-reported association. Do not
    /// act on the cached display or an incomplete accounting checkpoint.
    pub(crate) async fn reconcile_before_delete(&self) -> Result<(), Failure> {
        match self.read_machines().await {
            Ok(()) => Ok(()),
            Err(CatchUpError::Store(error)) => Err(Failure::Database(error)),
            Err(error) => {
                tracing::warn!(%error, "could not verify current Filament accounting");
                Err(Failure::InventoryHistoryUnavailable)
            }
        }
    }

    async fn read_machines(&self) -> Result<(), CatchUpError> {
        match &self.machines {
            Some(machines) => machines.catch_up(&self.pool).await,
            None => Ok(()),
        }
    }
}
