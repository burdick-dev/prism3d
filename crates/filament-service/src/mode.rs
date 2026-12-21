//! The deployment chooses the product. A failed workshop query never changes it.

use crate::{AppState, ams_drying, print_usage, printer_moves};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Bundled,
    Standalone,
}

impl Mode {
    pub(crate) fn has_printers(self) -> bool {
        self == Self::Bundled
    }
}

impl AppState {
    /// Call only for editors and integrations; guest reads never apply a move.
    pub(crate) async fn reconcile_moves(&self) -> Result<(), sqlx::Error> {
        if self.mode.has_printers() {
            printer_moves::apply(&self.pool).await?;
        }
        Ok(())
    }

    pub(crate) async fn reconcile_prints(&self) -> Result<(), sqlx::Error> {
        if self.mode.has_printers() {
            printer_moves::apply(&self.pool).await?;
            print_usage::apply(&self.pool).await?;
            ams_drying::apply(&self.pool).await?;
        }
        Ok(())
    }
}
