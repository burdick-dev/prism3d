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
//! there, else the one this service has in that spot when it first sees the job's record; when it
//! has none, the print stays with no spool. Each print keeps the grams it used and what was taken
//! off, so applying again takes off only what changed and never gives back what a spool at 0 g did
//! not lose. A record changed after it was applied, even once its job ended, is applied again.
//!
//! Applied with the printer moves: on the printer service's notice, every 30 seconds, at start,
//! and before a spool is read.

use chrono::DateTime;
use chrono::Utc;
use serde::Serialize;
use sqlx::PgPool;
use sqlx::Postgres;
use sqlx::Transaction;
use sqlx::types::Json;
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
    /// The place the spot is in now; `None` once it is gone, such as with its printer.
    place_id: Option<Uuid>,
    place_kind: Option<String>,
    tag_kind: Option<String>,
    tag: Option<String>,
    percent_at_start: Option<f64>,
    percent_now: Option<f64>,
    slicer_grams: Option<f64>,
    updated_at: DateTime<Utc>,
    /// `None` while the job runs; once it ended, whether it finished.
    ending: Option<bool>,
    /// Whether the print is stored already, and with it the spool and what was applied.
    known: bool,
    spool_id: Option<Uuid>,
    applied: Option<f64>,
    taken: f64,
    /// The starting weight of the spool the print was first charged to, once a delete moved it
    /// to a replacement.
    charged_net: Option<f64>,
    usage_at: Option<DateTime<Utc>>,
    settled: bool,
}

impl Used {
    /// Whether storing the print with `grams` and `taken` would change nothing.
    fn unchanged(&self, grams: Option<f64>, taken: f64) -> bool {
        self.known
            && self.applied.map(thousandths) == grams
            && self.taken == taken
            && self.settled == self.ending.is_some()
            && self.usage_at == Some(self.updated_at)
    }

    fn write(&self, spool_id: Option<Uuid>, grams: Option<f64>, taken: f64) -> PrintWrite<'_> {
        PrintWrite {
            job_id: self.job_id,
            holder: &self.holder,
            position: self.position,
            spool_id,
            grams,
            taken,
            usage_at: self.updated_at,
            settled: self.ending.is_some(),
        }
    }
}

#[derive(Serialize)]
struct PrintWrite<'a> {
    job_id: Uuid,
    holder: &'a str,
    position: i32,
    spool_id: Option<Uuid>,
    grams: Option<f64>,
    taken: f64,
    usage_at: DateTime<Utc>,
    settled: bool,
}

/// A spool, with its net weight when new and what is left of it.
#[derive(Debug, sqlx::FromRow)]
pub(crate) struct Spool {
    pub(crate) id: Uuid,
    net: f64,
    remaining: f64,
}

/// The most grams the slicer may say one spot fed; more is no real print.
const MAX_GRAMS: f64 = 100_000.0;

/// Applies every job record not applied since it last changed. Answers how many prints changed.
pub async fn apply(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    lock(&mut tx).await?;
    // A print already stored keeps its spool, so only a new one needs the spot's place.
    let records: Vec<Used> = sqlx::query_as(concat!(
        "select pp.job_id, pp.holder, pp.position, p.id as place_id, p.kind as place_kind, \
         pp.tag_kind, pp.tag, pp.percent_at_start, pp.percent_now, pp.slicer_grams, \
         pp.updated_at, case when j.ended_at is not null then exists (select 1 from job_events e \
           where e.job_id = j.id and e.kind = 'finished') end as ending, \
         sp.job_id is not null as known, sp.spool_id, sp.grams::float8 as applied, \
         coalesce(sp.taken, 0)::float8 as taken, sp.charged_net_grams::float8 as charged_net, \
         sp.usage_at, coalesce(sp.settled, false) as settled \
         from job_usage pp join jobs j on j.id = pp.job_id left ",
        report_place!(),
        " left join spool_prints sp on sp.job_id = pp.job_id and sp.holder = pp.holder \
           and sp.position = pp.position \
         where pp.fed and (sp.job_id is not null or p.id is not null) \
           and (sp.job_id is null or not sp.settled or sp.usage_at is null \
                or pp.updated_at > sp.usage_at) \
         order by j.started_at, pp.holder, pp.position",
    ))
    .fetch_all(&mut *tx)
    .await?;
    let mut prints = Vec::new();
    // Later records can use the same spool and must see earlier deductions.
    for record in &records {
        if let Some(print) = apply_one(&mut tx, record).await? {
            prints.push(print);
        }
    }
    if !prints.is_empty() {
        keep(&mut tx, &prints).await?;
        sqlx::query("select pg_notify($1, '')")
            .bind(APPLIED)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(u64::try_from(prints.len()).unwrap_or(u64::MAX))
}

/// Waits for any other change to what prints took off spools: one apply at a time, so a print's
/// grams are never taken off twice, and a delete that moves prints to a replacement never runs
/// while their usage is being worked out.
pub(crate) async fn lock(tx: &mut Transaction<'_, Postgres>) -> Result<(), sqlx::Error> {
    sqlx::query("select pg_advisory_xact_lock(hashtext('filament: print usage'))")
        .execute(&mut **tx)
        .await
        .map(|_| ())
}

/// Applies one spot's weight change and returns the print to store when it changed.
async fn apply_one<'a>(
    tx: &mut Transaction<'_, Postgres>,
    used: &'a Used,
) -> Result<Option<PrintWrite<'a>>, sqlx::Error> {
    let spool = match (used.known, used.spool_id) {
        (true, Some(id)) => by_id(tx, id).await?,
        (true, None) => None,
        (false, _) => match tagged(tx, used.tag_kind.as_deref(), used.tag.as_deref()).await? {
            Some(spool) => Some(spool),
            None => in_spot(tx, used.place_id, used.place_kind.as_deref(), used.position).await?,
        },
    };
    let Some(spool) = spool else {
        // No spool of yours was there when the job was first seen: none is charged later.
        return Ok((!used.unchanged(None, 0.0)).then(|| used.write(None, None, 0.0)));
    };
    let grams = grams(used, used.charged_net.unwrap_or(spool.net)).map(thousandths);
    let taken = thousandths(taking(used, grams, spool.remaining));
    if used.unchanged(grams, taken) {
        return Ok(None);
    }
    if taken != used.taken {
        sqlx::query(
            "update spools set remaining_weight_grams = \
             greatest(0, remaining_weight_grams - $2::float8::numeric(12, 3)) where id = $1",
        )
        .bind(spool.id)
        .bind(taken - used.taken)
        .execute(&mut **tx)
        .await?;
    }
    Ok(Some(used.write(Some(spool.id), grams, taken)))
}

/// What should have been taken off a spool with `remaining` grams left once the print used
/// `grams`: more use takes off more, down to 0 g; less use gives back only what was taken.
fn taking(used: &Used, grams: Option<f64>, remaining: f64) -> f64 {
    let (now, before) = (grams.unwrap_or(0.0), used.applied.unwrap_or(0.0));
    if now >= before {
        used.taken + (now - before).min(remaining.max(0.0))
    } else {
        used.taken.min(now)
    }
}

/// The grams the print used from a spool of `net` grams when new, or `None` when not measured.
fn grams(used: &Used, net: f64) -> Option<f64> {
    match (used.percent_at_start, used.percent_now) {
        (Some(start), Some(now)) => Some((start - now).max(0.0) / 100.0 * net),
        _ if used.ending == Some(true) => used
            .slicer_grams
            .filter(|grams| grams.is_finite() && (0.0..=MAX_GRAMS).contains(grams)),
        _ => None,
    }
}

fn thousandths(grams: f64) -> f64 {
    (grams * 1000.0).round() / 1000.0
}

/// Stores the changed prints. Applying the batch reads print records only at the start of the scan.
async fn keep(
    tx: &mut Transaction<'_, Postgres>,
    prints: &[PrintWrite<'_>],
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into spool_prints (job_id, holder, position, spool_id, grams, taken, usage_at, \
         settled) select job_id, holder, position, spool_id, grams::numeric(12, 3), \
         taken::numeric(12, 3), usage_at, settled \
         from jsonb_to_recordset($1) as p(job_id uuid, holder text, position int, spool_id uuid, \
             grams float8, taken float8, usage_at timestamptz, settled boolean) \
         on conflict (job_id, holder, position) do update set grams = excluded.grams, \
         taken = excluded.taken, usage_at = excluded.usage_at, settled = excluded.settled",
    )
    .bind(Json(prints))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn by_id(tx: &mut Transaction<'_, Postgres>, id: Uuid) -> Result<Option<Spool>, sqlx::Error> {
    sqlx::query_as(
        "select id, starting_weight_grams::float8 as net, \
         remaining_weight_grams::float8 as remaining from spools where id = $1 for update",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
}

/// The spool with the RFID tag of `kind` the printer read in a spot, held until the change is
/// stored.
pub(crate) async fn tagged(
    tx: &mut Transaction<'_, Postgres>,
    kind: Option<&str>,
    tag: Option<&str>,
) -> Result<Option<Spool>, sqlx::Error> {
    let (Some(kind), Some(tag)) = (kind, tag) else {
        return Ok(None);
    };
    sqlx::query_as(
        "select s.id, s.starting_weight_grams::float8 as net, \
         s.remaining_weight_grams::float8 as remaining from spool_tags t \
         join spools s on s.id = t.spool_id \
         where t.kind = $1 and t.value = $2 and t.released_at is null for update of s",
    )
    .bind(kind)
    .bind(tag.trim().to_ascii_uppercase())
    .fetch_optional(&mut **tx)
    .await
}

/// The one spool in use this service has at `position` of `place`, a place of `kind`; none when
/// it has none, or several.
pub(crate) async fn in_spot(
    tx: &mut Transaction<'_, Postgres>,
    place: Option<Uuid>,
    kind: Option<&str>,
    position: i32,
) -> Result<Option<Spool>, sqlx::Error> {
    let Some(place) = place else {
        return Ok(None);
    };
    let position = (kind == Some("ams")).then_some(position);
    let spools: Vec<Spool> = sqlx::query_as(
        "select id, starting_weight_grams::float8 as net, \
         remaining_weight_grams::float8 as remaining from spools \
         where place_id = $1 and position is not distinct from $2 and archived_at is null \
         for update",
    )
    .bind(place)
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
            place_id: Some(Uuid::nil()),
            place_kind: Some("ams".to_string()),
            tag_kind: None,
            tag: None,
            percent_at_start: percents.map(|p| p.0),
            percent_now: percents.map(|p| p.1),
            slicer_grams: slicer,
            ending: end,
            known: false,
            spool_id: None,
            applied: None,
            taken: 0.0,
            charged_net: None,
            updated_at: DateTime::<Utc>::MIN_UTC,
            usage_at: None,
            settled: false,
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
