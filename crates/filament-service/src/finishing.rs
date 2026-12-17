//! Weighing a spool, finishing with it, putting it back, and deleting one added by mistake
//! (#123 step 5.3). Used up and archived are one state: an archived spool leaves the lists and
//! totals, lets its NFC and Bambu RFID tags go, and keeps its history. Each change answers with
//! the spool as it is afterwards.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use filament::spool_change::ArchiveReason;
use filament::spool_change::Weighing;
use filament::spool_code::SpoolCode;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::history::Change;
use crate::history::Current;
use crate::history::current;
use crate::history::no_spool;
use crate::history::record;
use crate::history::release_tags;
use crate::one_spool::load;

/// Answers with the spool after a change.
pub async fn answer(state: &AppState, code: &str) -> Result<Response, Failure> {
    let spool = load(&state.pool, code).await?.ok_or_else(no_spool)?;
    Ok(Json(spool).into_response())
}

fn weighed(weighing: &Weighing, spool: &Current) -> Result<Decimal, Failure> {
    // A spool on its own spool whose empty weight was never given cannot be weighed with it.
    let unknown =
        spool.own_spool.is_none() && spool.reusable_id.is_none() && spool.bought_as != "refill";
    if unknown && weighing.scale_grams.is_some() {
        return Err(Failure::Refused(
            "This spool's empty weight is not known, so a scale reading cannot be used. Set what \
             is left, or add its empty weight in Edit."
                .to_string(),
        ));
    }
    weighing
        .remaining(spool.holder_grams())
        .map_err(|refusal| Failure::Refused(refusal.message()))
}

/// Archives the spool as used up, with what it had left before.
async fn use_up(change: &mut Change<'_>, spool: &Current, cause: &str) -> Result<(), Failure> {
    sqlx::query(
        "update spools set remaining_weight_grams = 0, archived_at = now(), archive_reason = null \
         where id = $1",
    )
    .bind(spool.id)
    .execute(&mut **change)
    .await?;
    let tags = release_tags(change, spool.id).await?;
    let detail = json!({ "from": spool.remaining, "cause": cause, "tags_released": tags });
    record(change, spool.id, "used_up", detail).await?;
    Ok(())
}

/// Sets what is left from a scale reading or directly. Reaching 0 g uses the spool up.
pub async fn weigh(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    weighing: Result<Json<Weighing>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(weighing) = weighing?;
    let mut change = state.pool.begin().await?;
    let spool = current(&mut change, &code).await?;
    spool.in_use()?;
    let remaining = weighed(&weighing, &spool)?;
    sqlx::query("update spools set remaining_weight_grams = $2 where id = $1")
        .bind(spool.id)
        .bind(remaining)
        .execute(&mut *change)
        .await?;
    let detail = json!({ "from": spool.remaining, "to": remaining });
    record(&mut change, spool.id, "weighed", detail).await?;
    if remaining.is_zero() {
        let emptied = Current { remaining, ..spool };
        use_up(&mut change, &emptied, "weighed").await?;
    }
    change.commit().await?;
    answer(&state, &code).await
}

/// Mark as used up: 0 g and archived, whatever the scale says.
pub async fn used_up(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
) -> Result<Response, Failure> {
    mark_used_up(&state, &code).await?;
    answer(&state, &code).await
}

/// Marks the spool `code` used up, for the app and the public API alike.
pub async fn mark_used_up(state: &AppState, code: &str) -> Result<(), Failure> {
    let mut change = state.pool.begin().await?;
    let spool = current(&mut change, code).await?;
    spool.in_use()?;
    use_up(&mut change, &spool, "marked").await?;
    change.commit().await?;
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct Archiving {
    reason: ArchiveReason,
}

/// Archives a spool that leaves with filament still on it, for a reason.
pub async fn archive(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    archiving: Result<Json<Archiving>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(archiving) = archiving?;
    let mut change = state.pool.begin().await?;
    let spool = current(&mut change, &code).await?;
    spool.in_use()?;
    let reason = archiving.reason.as_str();
    sqlx::query("update spools set archived_at = now(), archive_reason = $2 where id = $1")
        .bind(spool.id)
        .bind(reason)
        .execute(&mut *change)
        .await?;
    let tags = release_tags(&mut change, spool.id).await?;
    let detail = json!({ "reason": reason, "grams": spool.remaining, "tags_released": tags });
    record(&mut change, spool.id, "archived", detail).await?;
    change.commit().await?;
    answer(&state, &code).await
}

/// Not used up after all: the spool comes back with the weight given. Its released tags stay
/// released.
pub async fn restore(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    weighing: Result<Json<Weighing>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(weighing) = weighing?;
    bring_back(&state, &code, &weighing).await?;
    answer(&state, &code).await
}

/// Brings the used-up spool `code` back with what `weighing` says is left, for the app and the
/// public API alike.
pub async fn bring_back(state: &AppState, code: &str, weighing: &Weighing) -> Result<(), Failure> {
    let mut change = state.pool.begin().await?;
    let spool = current(&mut change, code).await?;
    if !spool.archived {
        return Err(Failure::Conflict("This spool is not used up.".to_string()));
    }
    let remaining = weighed(weighing, &spool)?;
    if remaining.is_zero() {
        return Err(Failure::Refused(
            "Give the weight it has left; a spool put back has more than 0 g.".to_string(),
        ));
    }
    sqlx::query(
        "update spools set remaining_weight_grams = $2, archived_at = null, archive_reason = null \
         where id = $1",
    )
    .bind(spool.id)
    .bind(remaining)
    .execute(&mut *change)
    .await?;
    forget_lost_spots(&mut change, spool.id).await?;
    record(
        &mut change,
        spool.id,
        "restored",
        json!({ "grams": remaining }),
    )
    .await?;
    change.commit().await?;
    Ok(())
}

/// A used-up spool keeps its spot and its home's spot, but its place may have been made smaller
/// meanwhile. A spot the place no longer has becomes "No spot yet".
async fn forget_lost_spots(change: &mut Change<'_>, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "update spools s set spot_column = null, spot_row = null from places p \
         where s.id = $1 and p.id = s.place_id \
         and (s.spot_column > p.column_count or s.spot_row > p.row_count)",
    )
    .bind(id)
    .execute(&mut **change)
    .await?;
    sqlx::query(
        "update spools s set home_column = null, home_row = null from places p \
         where s.id = $1 and p.id = s.home_place_id \
         and (s.home_column > p.column_count or s.home_row > p.row_count)",
    )
    .bind(id)
    .execute(&mut **change)
    .await?;
    Ok(())
}

/// Deletes a spool added by mistake, with its tags and history.
pub async fn delete(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
) -> Result<Response, Failure> {
    let deleted = sqlx::query("delete from spools where code = $1")
        .bind(code.as_str())
        .execute(&state.pool)
        .await;
    match deleted {
        Ok(done) if done.rows_affected() == 0 => Err(no_spool()),
        Ok(_) => Ok(StatusCode::NO_CONTENT.into_response()),
        // Prints and drying entries name the spool, so it has been used: archive it instead.
        Err(sqlx::Error::Database(error)) if error.is_foreign_key_violation() => {
            Err(Failure::Conflict(
                "Prints or drying are recorded for this spool, so it is not a mistake to delete. \
                 Archive it instead."
                    .to_string(),
            ))
        }
        Err(error) => Err(Failure::from(error)),
    }
}
