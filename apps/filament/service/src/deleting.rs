//! Deleting a spool added by mistake (#123 step 5.3), and one with prints or drying recorded by
//! naming a replacement spool (step 6, ADR 0021). No print is ever removed with its spool: its
//! prints, drying runs, job records and tags move to the replacement. A moved print keeps the
//! starting weight it was charged from, and the replacement keeps what was actually taken off it:
//! the moved grams, down to 0 g, or nothing when the request did not ask.

use axum::Json;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use filament::spool_code::SpoolCode;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::history::Change;
use crate::history::Current;
use crate::history::current;
use crate::history::record;
use crate::print_usage;

mod prints;
mod store;

/// What deleting a spool would move to a replacement.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Moving {
    pub prints: i64,
    /// The grams its prints took off it.
    pub grams: f64,
    pub drying_runs: i64,
    pub tags: i64,
    /// Records of a job, and usage reports from clients, that name the spool, which the app does
    /// not list.
    #[serde(skip)]
    pub job_records: i64,
}

impl Moving {
    /// Whether the spool has anything recorded, so deleting it needs a replacement.
    pub fn used(&self) -> bool {
        self.prints > 0 || self.drying_runs > 0 || self.job_records > 0
    }
}

/// What deleting the spool `code` would move, for the app's delete dialog.
pub async fn moving(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
) -> Result<Response, Failure> {
    let mut change = state.pool.begin().await?;
    let spool = current(&mut change, &code).await?;
    let found = store::recorded(&mut change, spool.id).await?;
    change.commit().await?;
    Ok(Json(found).into_response())
}

#[derive(Debug, Deserialize)]
pub struct Deleting {
    replacement: Option<SpoolCode>,
    #[serde(default = "yes")]
    take_usage: bool,
}

fn yes() -> bool {
    true
}

/// Deletes a spool, moving what it has recorded to `replacement` when one is named.
pub async fn delete(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Query(deleting): Query<Deleting>,
) -> Result<Response, Failure> {
    let replacement = deleting.replacement.as_deref();
    delete_spool(&state, &code, replacement, deleting.take_usage).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Deletes the spool `code`, for the app and the public API alike. A spool with prints, drying or
/// job records is refused without a `replacement`. With one, `take_usage` says whether the grams
/// its prints took off are taken off the replacement too.
pub async fn delete_spool(
    state: &AppState,
    code: &str,
    replacement: Option<&str>,
    take_usage: bool,
) -> Result<(), Failure> {
    state.reconcile_before_delete().await?;
    let mut change = state.pool.begin().await?;
    // Serialize replacements in both modes before locking either spool. In the bundle this
    // also keeps usage accounting from charging a print while its spool changes.
    print_usage::lock(&mut change).await?;
    if !print_usage::history_verified(&mut change).await? {
        return Err(Failure::Conflict(
            "Inventory history could not be verified after restore. Reconcile it before deleting a spool."
                .into(),
        ));
    }
    let spool = current(&mut change, code).await?;
    let found = prepare_delete(&mut change, spool.id).await?;
    match replacement {
        None if found.used() => {
            return Err(Failure::Conflict(
                "Prints or drying are recorded for this spool. Name a replacement spool to move \
                 them to, or mark it used up instead."
                    .to_string(),
            ));
        }
        None => {}
        Some(other) => {
            let target = replacing(&mut change, code, other).await?;
            move_to(&mut change, (code, &spool), &target, take_usage, &found).await?;
        }
    }
    store::delete_record(&mut change, spool.id).await?;
    change.commit().await?;
    Ok(())
}

pub(crate) async fn replace(
    change: &mut Change<'_>,
    from: Uuid,
    to: Uuid,
    take_usage: bool,
) -> Result<Decimal, Failure> {
    let code = store::code_for(change, from)
        .await?
        .ok_or_else(crate::history::no_spool)?;
    let other = store::code_for(change, to)
        .await?
        .ok_or_else(crate::history::no_spool)?;
    let source = current(change, &code).await?;
    let target = replacing(change, &code, &other).await?;
    let found = prepare_delete(change, source.id).await?;
    let deducted = move_to(change, (&code, &source), &target, take_usage, &found).await?;
    store::delete_record(change, source.id).await?;
    Ok(deducted)
}

async fn prepare_delete(change: &mut Change<'_>, spool: Uuid) -> Result<Moving, Failure> {
    if store::participating(change, spool).await? {
        return Err(Failure::Conflict(
            "Finish the assisted drying session before deleting this spool.".into(),
        ));
    }
    Ok(store::recorded(change, spool).await?)
}

/// The replacement `other` for the spool `code`, locked until the change ends.
async fn replacing(change: &mut Change<'_>, code: &str, other: &str) -> Result<Current, Failure> {
    if other == code {
        return Err(Failure::Refused(
            "A spool cannot replace itself. Choose another spool.".to_string(),
        ));
    }
    let target = match current(change, other).await {
        Err(Failure::NotFound(_)) => {
            return Err(Failure::Refused(
                "No spool has the replacement's code.".to_string(),
            ));
        }
        found => found?,
    };
    in_hand(&target)?;
    Ok(target)
}

/// Refuses a replacement that is removed or still on order, which prints and usage can't move to.
fn in_hand(target: &Current) -> Result<(), Failure> {
    if target.removed {
        return Err(Failure::Refused(
            "The replacement is removed. Choose a spool that is not.".to_string(),
        ));
    }
    if target.on_order {
        return Err(Failure::Refused(
            "The replacement is on order. Choose a spool you have.".to_string(),
        ));
    }
    Ok(())
}

/// Moves what the spool `code` has recorded to `target`.
async fn move_to(
    change: &mut Change<'_>,
    (code, spool): (&str, &Current),
    target: &Current,
    take_usage: bool,
    found: &Moving,
) -> Result<Decimal, Failure> {
    let budget = if take_usage {
        target.remaining
    } else {
        Decimal::ZERO
    };
    // Oldest print first, each taking what is left of the budget, so the replacement keeps for
    // each print what was actually taken off it.
    let taken = prints::move_machine_prints(change, spool, target.id, budget).await?;
    let taken =
        taken + prints::move_client_prints(change, spool.id, target.id, budget - taken).await?;
    store::deduct(change, target.id, taken).await?;
    store::move_drying_runs(change, spool.id, target.id).await?;
    store::move_usage_reports(change, spool.id, target.id).await?;
    store::move_tags(change, spool.id, target).await?;
    let detail = json!({
        "from": code,
        "prints": found.prints,
        "grams": found.grams,
        "taken": taken,
        "drying_runs": found.drying_runs,
        "tags": found.tags,
    });
    record(change, target.id, "took_over", detail).await?;
    Ok(taken)
}
