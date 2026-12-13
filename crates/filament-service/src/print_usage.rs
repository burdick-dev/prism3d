//! The grams a print used (#12). The printer service records in `job_usage` what each job used at
//! each AMS position and external holder; this service finds the spool that was there, takes the
//! grams off what is left of it, and keeps the print in `spool_prints` for its Recent prints.
//!
//! - A spool the AMS reports a percent left for: the drop in that percent over the job, as a share
//!   of the spool's net weight when new. Taken off as the job runs, and for however it ended.
//! - Any other spool: the slicer's grams for that spot, only once the job finished. A job that
//!   failed or was stopped is listed with no grams, and the spool keeps its weight.
//!
//! Nothing is scaled by the job's progress. The spool is the one with the RFID tag the printer read
//! there, else the one this service has in that spot when it first sees the job's record. Each
//! print keeps the grams taken so far, so applying again takes off only what changed, and a print
//! whose job has ended is final.
//!
//! Applied with the printer moves: on the printer service's notice, every 30 seconds, at start,
//! and before a spool is read.

use sqlx::PgPool;
use sqlx::Postgres;
use sqlx::Transaction;
use uuid::Uuid;

use crate::printer_moves::report_place;

/// The channel the printer service notifies after it writes `job_usage`.
pub const CHANNEL: &str = "job_usage";

/// The channel this service notifies after it applied a print's usage.
pub const APPLIED: &str = "print_usage";

/// One spot's record of a job, with what this service already applied for it.
#[derive(Debug, sqlx::FromRow)]
struct Used {
    job_id: Uuid,
    holder: String,
    position: i32,
    place_id: Uuid,
    place_kind: String,
    tag_kind: Option<String>,
    tag: Option<String>,
    percent_at_start: Option<f64>,
    percent_now: Option<f64>,
    slicer_grams: Option<f64>,
    ended: bool,
    finished: bool,
    known: bool,
    spool_id: Option<Uuid>,
    applied: Option<f64>,
}

/// A spool, with its net weight when new.
#[derive(Debug, sqlx::FromRow)]
struct Spool {
    id: Uuid,
    net: f64,
}

/// Applies every job record not yet final. Answers how many prints changed.
pub async fn apply(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    // One apply at a time, so a print's grams are never taken off twice.
    sqlx::query("select pg_advisory_xact_lock(hashtext('filament: print usage'))")
        .execute(&mut *tx)
        .await?;
    let records: Vec<Used> = sqlx::query_as(concat!(
        "select pp.job_id, pp.holder, pp.position, p.id as place_id, p.kind as place_kind, \
         pp.tag_kind, pp.tag, pp.percent_at_start, pp.percent_now, pp.slicer_grams, \
         j.ended_at is not null as ended, \
         exists (select 1 from job_events e where e.job_id = j.id and e.kind = 'finished') \
           as finished, \
         sp.job_id is not null as known, sp.spool_id, sp.grams::float8 as applied \
         from job_usage pp join jobs j on j.id = pp.job_id ",
        report_place!(),
        " left join spool_prints sp on sp.job_id = pp.job_id and sp.holder = pp.holder \
           and sp.position = pp.position \
         where pp.fed and (sp.job_id is null or not sp.settled) \
         order by j.started_at, pp.holder, pp.position",
    ))
    .fetch_all(&mut *tx)
    .await?;
    let mut changed = 0;
    for record in &records {
        changed += apply_one(&mut tx, record).await?;
    }
    if changed > 0 {
        sqlx::query("select pg_notify($1, '')")
            .bind(APPLIED)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(changed)
}

/// Applies one spot's record. Answers 1 when the print changed.
async fn apply_one(tx: &mut Transaction<'_, Postgres>, used: &Used) -> Result<u64, sqlx::Error> {
    let spool = match (used.known, used.spool_id) {
        (true, Some(id)) => by_id(tx, id).await?,
        (true, None) => None,
        (false, _) => match tagged(tx, used).await? {
            Some(spool) => Some(spool),
            None => in_spot(tx, used).await?,
        },
    };
    let Some(spool) = spool else {
        if used.ended {
            // No spool of yours was there: the spot is not looked at again.
            keep(tx, used, None, None).await?;
            return Ok(1);
        }
        return Ok(0);
    };
    let grams = grams(used, spool.net).map(thousandths);
    let applied = used.applied.map(thousandths);
    if used.known && grams == applied && !used.ended {
        return Ok(0);
    }
    let taken = grams.unwrap_or(0.0) - applied.unwrap_or(0.0);
    if taken != 0.0 {
        sqlx::query(
            "update spools set remaining_weight_grams = \
             greatest(0, remaining_weight_grams - $2::float8::numeric(12, 3)) where id = $1",
        )
        .bind(spool.id)
        .bind(taken)
        .execute(&mut **tx)
        .await?;
    }
    keep(tx, used, Some(spool.id), grams).await?;
    Ok(1)
}

/// The grams the print used from a spool of `net` grams when new, or `None` when not measured.
fn grams(used: &Used, net: f64) -> Option<f64> {
    match (used.percent_at_start, used.percent_now) {
        (Some(start), Some(now)) => Some((start - now).max(0.0) / 100.0 * net),
        _ if used.ended && used.finished => used.slicer_grams,
        _ => None,
    }
}

fn thousandths(grams: f64) -> f64 {
    (grams * 1000.0).round() / 1000.0
}

/// Stores the print for the spot: its spool, the grams taken so far, and whether that is final.
async fn keep(
    tx: &mut Transaction<'_, Postgres>,
    used: &Used,
    spool: Option<Uuid>,
    grams: Option<f64>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into spool_prints (job_id, holder, position, spool_id, grams, settled) \
         values ($1, $2, $3, $4, $5::float8::numeric(12, 3), $6) \
         on conflict (job_id, holder, position) do update set \
         grams = excluded.grams, settled = excluded.settled",
    )
    .bind(used.job_id)
    .bind(&used.holder)
    .bind(used.position)
    .bind(spool)
    .bind(grams)
    .bind(used.ended)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn by_id(tx: &mut Transaction<'_, Postgres>, id: Uuid) -> Result<Option<Spool>, sqlx::Error> {
    sqlx::query_as(
        "select id, starting_weight_grams::float8 as net from spools where id = $1 for update",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
}

/// The spool with the RFID tag the printer read in the spot when the job started.
async fn tagged(
    tx: &mut Transaction<'_, Postgres>,
    used: &Used,
) -> Result<Option<Spool>, sqlx::Error> {
    let (Some(kind), Some(tag)) = (&used.tag_kind, &used.tag) else {
        return Ok(None);
    };
    sqlx::query_as(
        "select s.id, s.starting_weight_grams::float8 as net from spool_tags t \
         join spools s on s.id = t.spool_id \
         where t.kind = $1 and t.value = $2 and t.released_at is null for update of s",
    )
    .bind(kind)
    .bind(tag.trim().to_ascii_uppercase())
    .fetch_optional(&mut **tx)
    .await
}

/// The one spool in use this service has in the spot; none when it has none, or several.
async fn in_spot(
    tx: &mut Transaction<'_, Postgres>,
    used: &Used,
) -> Result<Option<Spool>, sqlx::Error> {
    let position = (used.place_kind == "ams").then_some(used.position);
    let spools: Vec<Spool> = sqlx::query_as(
        "select id, starting_weight_grams::float8 as net from spools \
         where place_id = $1 and position is not distinct from $2 and archived_at is null \
         for update",
    )
    .bind(used.place_id)
    .bind(position)
    .fetch_all(&mut **tx)
    .await?;
    Ok(match <[Spool; 1]>::try_from(spools) {
        Ok([spool]) => Some(spool),
        Err(_) => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(percents: Option<(f64, f64)>, slicer: Option<f64>, end: Option<bool>) -> Used {
        Used {
            job_id: Uuid::nil(),
            holder: "ams:0".to_string(),
            position: 1,
            place_id: Uuid::nil(),
            place_kind: "ams".to_string(),
            tag_kind: None,
            tag: None,
            percent_at_start: percents.map(|p| p.0),
            percent_now: percents.map(|p| p.1),
            slicer_grams: slicer,
            ended: end.is_some(),
            finished: end == Some(true),
            known: false,
            spool_id: None,
            applied: None,
        }
    }

    #[test]
    fn a_percent_drop_is_a_share_of_the_net_weight_and_the_slicer_counts_only_a_finished_print() {
        let running = None;
        let (finished, failed) = (Some(true), Some(false));
        assert_eq!(
            grams(&record(Some((80.0, 76.0)), None, running), 1000.0),
            Some(40.0)
        );
        assert_eq!(
            grams(&record(Some((80.0, 74.0)), Some(5.0), failed), 500.0),
            Some(30.0)
        );
        assert_eq!(
            grams(&record(Some((80.0, 81.0)), None, finished), 1000.0),
            Some(0.0)
        );
        assert_eq!(
            grams(&record(None, Some(41.5), finished), 1000.0),
            Some(41.5)
        );
        assert_eq!(grams(&record(None, Some(41.5), running), 1000.0), None);
        assert_eq!(grams(&record(None, Some(41.5), failed), 1000.0), None);
    }
}
