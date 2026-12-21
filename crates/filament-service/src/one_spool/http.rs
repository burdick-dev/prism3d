//! Browser reads are distinct from the scoped public API and Spoolman.
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use filament::spool_code::SpoolCode;

use super::{Event, Spool, load};
use crate::access::Inventory;
use crate::{AppState, Failure};

pub async fn one(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Extension(access): Extension<Inventory>,
) -> Result<Response, Failure> {
    if access.can_edit {
        state.reconcile_prints().await?;
    }
    let Some(mut spool) = load(&state, &code).await? else {
        return Ok(StatusCode::NOT_FOUND.into_response());
    };
    if !access.can_edit {
        spool.monitoring();
    }
    Ok(Json(spool).into_response())
}

impl Spool {
    fn monitoring(&mut self) {
        self.bought_as = None;
        self.bought_on = None;
        self.seller = None;
        self.order_number = None;
        self.price = None;
        self.currency = None;
        self.lot = None;
        self.notes = None;
        self.archive_reason = None;
        self.tags.clear();
        self.history.retain_mut(monitoring_event);
        for run in &mut self.drying {
            run.notes = None;
        }
    }
}

/// Keep stock changes and their times, but only numeric weights from the audit payload.
/// The same keys can mean something else on other events (e.g. `from` on a move).
fn monitoring_event(event: &mut Event) -> bool {
    let weights: &[&str] = match event.kind.as_str() {
        "added" => &["grams", "remaining_grams"],
        "weighed" => &["from", "to"],
        "used_up" => &["from"],
        "archived" | "restored" => &["grams"],
        "usage_reported" | "took_over" => &["grams", "taken"],
        "received" | "moved" | "holder" | "removed" | "unremoved" => &[],
        _ => return false,
    };
    let Some(detail) = event.detail.as_object_mut() else {
        return false;
    };
    detail.retain(|key, value| weights.contains(&key.as_str()) && value.is_number());
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn guest_history_allows_only_known_stock_events_and_numeric_weights() {
        for (kind, expected) in [
            ("weighed", json!({"from": 500, "to": 420})),
            ("used_up", json!({"from": 500})),
            ("moved", json!({})),
            ("archived", json!({"grams": 420})),
            ("usage_reported", json!({"grams": 420})),
        ] {
            let mut event = Event {
                kind: kind.into(),
                detail: json!({"from":500, "to":420, "grams":420, "taken":{"notes":"private"},
                    "price":10, "reason":"private", "order_number":"private"}),
                at: chrono::Utc::now(),
            };
            assert!(monitoring_event(&mut event));
            assert_eq!(event.detail, expected);
            event.detail = json!("not a stock record");
            assert!(!monitoring_event(&mut event));
        }
    }
}
