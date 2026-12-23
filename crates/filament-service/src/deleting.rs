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
    let found = recorded(&mut change, spool.id).await?;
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
    delete_record(&mut change, spool.id).await?;
    change.commit().await?;
    Ok(())
}

pub(crate) async fn replace(
    change: &mut Change<'_>,
    from: Uuid,
    to: Uuid,
    take_usage: bool,
) -> Result<Decimal, Failure> {
    let code = code_for(change, from).await?;
    let other = code_for(change, to).await?;
    let source = current(change, &code).await?;
    let target = replacing(change, &code, &other).await?;
    let found = prepare_delete(change, source.id).await?;
    let deducted = move_to(change, (&code, &source), &target, take_usage, &found).await?;
    delete_record(change, source.id).await?;
    Ok(deducted)
}

async fn code_for(change: &mut Change<'_>, spool: Uuid) -> Result<String, Failure> {
    sqlx::query_scalar("select code from spools where id = $1")
        .bind(spool)
        .fetch_optional(&mut **change)
        .await?
        .ok_or_else(crate::history::no_spool)
}

async fn prepare_delete(change: &mut Change<'_>, spool: Uuid) -> Result<Moving, Failure> {
    let participating: bool =
        sqlx::query_scalar("select exists (select from assisted_visits where spool_id = $1)")
            .bind(spool)
            .fetch_one(&mut **change)
            .await?;
    if participating {
        return Err(Failure::Conflict(
            "Finish the assisted drying session before deleting this spool.".into(),
        ));
    }
    Ok(recorded(change, spool).await?)
}

async fn delete_record(change: &mut Change<'_>, spool: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("delete from spools where id = $1")
        .bind(spool)
        .execute(&mut **change)
        .await?;
    Ok(())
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

/// Moves the prints clients reported on the spool `from` to `to`, oldest first, each keeping what
/// is left of `budget` of what it took. A print the client also reported on `to` becomes one with
/// it. Answers what is taken off `to`.
async fn move_client_prints(
    change: &mut Change<'_>,
    (from, to): (Uuid, Uuid),
    budget: Decimal,
) -> Result<Decimal, sqlx::Error> {
    sqlx::query_scalar(
        "with moved as (select id, client_id, print_ref, grams, \
           greatest(0, least(taken, $3 - (sum(taken) over (order by created_at, id) - taken))) \
             as taken \
           from client_prints where spool_id = $1), \
         merged as (update client_prints t set grams = t.grams + m.grams, \
           taken = t.taken + m.taken, updated_at = now() from moved m \
           where t.spool_id = $2 and t.client_id = m.client_id and t.print_ref = m.print_ref \
           returning m.id, m.taken), \
         gone as (delete from client_prints where id in (select id from merged)), \
         done as (update client_prints p set spool_id = $2, taken = m.taken from moved m \
           where p.id = m.id and m.id not in (select id from merged) returning p.taken) \
         select coalesce((select sum(taken) from done), 0) \
           + coalesce((select sum(taken) from merged), 0)",
    )
    .bind(from)
    .bind(to)
    .bind(budget.max(Decimal::ZERO))
    .fetch_one(&mut **change)
    .await
}

/// What the spool `id` has recorded.
async fn recorded(change: &mut Change<'_>, id: Uuid) -> Result<Moving, sqlx::Error> {
    sqlx::query_as(
            "select (select count(*) from spool_prints where spool_id = $1) \
               + (select count(*) from client_prints where spool_id = $1) as prints, \
             (select coalesce(sum(taken), 0)::float8 from spool_prints where spool_id = $1) \
               + (select coalesce(sum(taken), 0)::float8 from client_prints where spool_id = $1) \
                 as grams, \
             (select count(*) from drying_entry_spools where spool_id = $1) as drying_runs, \
             (select count(*) from spool_tags where spool_id = $1 and released_at is null) as tags, \
             (select count(*) from client_usage_reports where spool_id = $1) as job_records",
    )
        .bind(id)
        .fetch_one(&mut **change)
        .await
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
    let taken: Decimal = sqlx::query_scalar(
        "with moved as (select p.job_id, p.holder, p.position, p.taken, \
           sum(p.taken) over (order by coalesce(j.started_at, p.created_at), p.job_id, p.holder, p.position) \
             - p.taken as before \
           from spool_prints p left join filament_job_display j on p.job_id = j.id where spool_id = $1), \
         done as (update spool_prints p set spool_id = $2, \
           charged_net_grams = coalesce(p.charged_net_grams, $3), \
           taken = greatest(0, least(m.taken, $4 - m.before)), \
           attribution_revision = case when p.usage_fact is not null then gen_random_uuid() end \
           from moved m where p.job_id = m.job_id and p.holder = m.holder \
             and p.position = m.position returning p.taken) \
         select coalesce(sum(taken), 0) from done",
    )
    .bind(spool.id)
    .bind(target.id)
    .bind(spool.starting)
    .bind(budget)
    .fetch_one(&mut **change)
    .await?;
    let taken = taken + move_client_prints(change, (spool.id, target.id), budget - taken).await?;
    sqlx::query(
        "update spools set remaining_weight_grams = remaining_weight_grams - $2 where id = $1",
    )
    .bind(target.id)
    .bind(taken)
    .execute(&mut **change)
    .await?;
    sqlx::query(
        "insert into drying_entry_spools (drying_entry_id, spool_id) \
         select drying_entry_id, $2 from drying_entry_spools where spool_id = $1 \
         on conflict do nothing",
    )
    .bind(spool.id)
    .bind(target.id)
    .execute(&mut **change)
    .await?;
    sqlx::query("delete from drying_entry_spools where spool_id = $1")
        .bind(spool.id)
        .execute(&mut **change)
        .await?;
    sqlx::query("update client_usage_reports set spool_id = $2 where spool_id = $1")
        .bind(spool.id)
        .bind(target.id)
        .execute(&mut **change)
        .await?;
    // A used-up replacement holds no tag, so the tags it takes are let go.
    sqlx::query(
        "update spool_tags set spool_id = $2, released_at = case when $3 \
         then coalesce(released_at, now()) else released_at end where spool_id = $1",
    )
    .bind(spool.id)
    .bind(target.id)
    .bind(target.archived)
    .execute(&mut **change)
    .await?;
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
