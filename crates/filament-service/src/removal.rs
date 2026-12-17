//! Removing a used-up spool, and restoring it (#123 step 6, ADR 0021). A removed spool leaves My
//! spools, Used up, search and every spool picker; its prints and its page stay, and its page
//! offers to restore it. Restoring brings it back as used up.

use axum::extract::Path;
use axum::extract::State;
use axum::response::Response;
use filament::spool_code::SpoolCode;
use serde_json::json;

use crate::AppState;
use crate::Failure;
use crate::finishing::answer;
use crate::history::current;
use crate::history::record;

/// Removes the used-up spool `code`.
pub async fn remove(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
) -> Result<Response, Failure> {
    take_away(&state, &code).await?;
    answer(&state, &code).await
}

/// Restores the removed spool `code`, as used up.
pub async fn restore(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
) -> Result<Response, Failure> {
    bring_back(&state, &code).await?;
    answer(&state, &code).await
}

/// Removes the used-up spool `code`, for the app and the public API alike.
pub async fn take_away(state: &AppState, code: &str) -> Result<(), Failure> {
    let mut change = state.pool.begin().await?;
    let spool = current(&mut change, code).await?;
    if !spool.archived {
        return Err(Failure::Conflict(
            "Only a used-up spool can be removed. Mark it used up first.".to_string(),
        ));
    }
    if spool.removed {
        return Err(Failure::Conflict(
            "This spool is removed already.".to_string(),
        ));
    }
    sqlx::query("update spools set removed_at = now() where id = $1")
        .bind(spool.id)
        .execute(&mut *change)
        .await?;
    record(&mut change, spool.id, "removed", json!({})).await?;
    change.commit().await?;
    Ok(())
}

/// Restores the removed spool `code` as used up, for the app and the public API alike.
pub async fn bring_back(state: &AppState, code: &str) -> Result<(), Failure> {
    let mut change = state.pool.begin().await?;
    let spool = current(&mut change, code).await?;
    if !spool.removed {
        return Err(Failure::Conflict("This spool is not removed.".to_string()));
    }
    sqlx::query("update spools set removed_at = null where id = $1")
        .bind(spool.id)
        .execute(&mut *change)
        .await?;
    record(&mut change, spool.id, "unremoved", json!({})).await?;
    change.commit().await?;
    Ok(())
}
