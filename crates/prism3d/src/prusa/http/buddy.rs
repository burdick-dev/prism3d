//! Wire the optional personal Prusa account integration to Printer media.

use std::{future::Future, pin::Pin, sync::Arc};

use axum::{Router, http::HeaderMap};
use uuid::Uuid;

use super::{AppState, fleet};
use crate::error::ApiResult;

struct Targets(AppState);

impl printer_service::BuddyTargets for Targets {
    fn current<'a>(
        &'a self,
        headers: &'a HeaderMap,
        printer: Uuid,
        camera: Uuid,
    ) -> Pin<Box<dyn Future<Output = ApiResult<url::Url>> + Send + 'a>> {
        Box::pin(fleet::buddy_camera(&self.0, headers, printer, camera))
    }
}

pub(super) fn routes(state: &AppState) -> Router<AppState> {
    printer_service::buddy_camera_routes(
        state.printer.cameras().clone(),
        state.public_url.clone(),
        Arc::new(Targets(state.clone())),
    )
    .with_state(())
}
