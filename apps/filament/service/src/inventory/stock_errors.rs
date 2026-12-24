use std::fmt::Display;

use prism3d_contracts::filament::stock_v1::{PlacementError, StockReadError};

use crate::Failure;

pub(super) fn unavailable(error: impl Display) -> StockReadError {
    tracing::warn!(%error, "Filament could not read its stock");
    StockReadError::Unavailable
}

pub(super) fn write_error(error: sqlx::Error) -> PlacementError {
    tracing::warn!(%error, "Filament could not commit inventory placement");
    PlacementError::Unavailable
}

pub(super) fn placement_failure(error: Failure) -> PlacementError {
    match error {
        Failure::Database(error) => write_error(error),
        Failure::NotFound(_) => PlacementError::Missing,
        Failure::Conflict(_) => PlacementError::Changed,
        _ => PlacementError::Refused,
    }
}
