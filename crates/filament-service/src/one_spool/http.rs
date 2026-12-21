//! Browser reads are distinct from the scoped public API and Spoolman.
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use filament::spool_code::SpoolCode;

use super::{Spool, load};
use crate::access::Inventory;
use crate::{AppState, Failure, ams_drying, print_usage, printer_moves};

pub async fn one(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Extension(access): Extension<Inventory>,
) -> Result<Response, Failure> {
    if access.can_edit {
        printer_moves::apply(&state.pool).await?;
        print_usage::apply(&state.pool).await?;
        ams_drying::apply(&state.pool).await?;
    }
    let Some(mut spool) = load(&state.pool, &code).await? else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    if !access.can_edit {
        spool.monitoring();
    }
    Ok(Json(spool).into_response())
}

impl Spool {
    fn monitoring(&mut self) {
        self.bought_on = None;
        self.seller = None;
        self.order_number = None;
        self.price = None;
        self.currency = None;
        self.notes = None;
        self.archive_reason = None;
        self.tags.clear();
        // Raw audit payloads can repeat purchase values and free-form notes.
        self.history.clear();
        for run in &mut self.drying {
            run.notes = None;
        }
    }
}
