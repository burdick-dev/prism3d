//! The moves a printer sees (ADR 0019, #12). The printer service writes what each AMS position and
//! external holder reports to `printer_positions`, with when it first saw that; this service turns
//! each new report into moves, once:
//!
//! - A spool whose RFID tag the printer reads in a spot is moved there, and any other spool this
//!   service had in that spot becomes not placed.
//! - A spot reported empty: the spools this service had there become not placed.
//! - An unclaimed RFID tag can rule out a differently tagged spool, but cannot identify its
//!   replacement. Places offers to link it. A color or material alone never moves a spool.
//!
//! A report is applied only when every spool it would move was placed before the printer saw it,
//! so a move a person records after that wins and the report is skipped. Each spot keeps the time
//! of the last report it had, so a report is never applied twice, nor one older than the last.
//! Only a report from an AMS or holder attached now is applied.
//!
//! Reports are applied when the printer service says it wrote some (`NOTIFY printer_positions`),
//! every 30 seconds in case a notice was missed, at start, and before Places or a spool is read.

use std::time::Duration;

use chrono::DateTime;
use chrono::Utc;
use sqlx::PgPool;
use sqlx::Postgres;
use sqlx::Transaction;
use sqlx::postgres::PgListener;
use tokio::time::Interval;
use uuid::Uuid;

use crate::ams_drying;
use crate::moving;
use crate::print_usage;
use crate::printer_places;

/// SQL joining the place `p` a report `pp` is in: the AMS it reports, by its serial number or else
/// its printer and unit id, as `printer_places` finds it, or the external holder. A report without
/// a serial is in the place without one in its port, or else the one AMS place in its port, which
/// may have taken a serial since. A macro, so a query that uses it is still one literal.
macro_rules! report_place {
    () => {
        "join places p on (p.kind = 'ams' and pp.unit_id is not null and ( \
           (pp.unit_serial is not null and p.unit_serial = pp.unit_serial) \
           or (pp.unit_serial is null and p.printer_id = pp.printer_id \
               and p.unit_id = pp.unit_id and (p.unit_serial is null or not exists ( \
                 select 1 from places o where o.kind = 'ams' and o.id <> p.id \
                 and o.printer_id = pp.printer_id and o.unit_id = pp.unit_id))))) \
        or (p.kind = 'external' and pp.unit_id is null \
            and p.printer_id = pp.printer_id and p.holder = pp.holder)"
    };
}
pub(crate) use report_place;

/// The channel the printer service notifies after it writes `printer_positions`.
pub const CHANNEL: &str = "printer_positions";

/// The channel this service notifies after a report moved a spool.
pub const MOVED: &str = "printer_moves";

/// How often reports are applied when no notice comes.
const EVERY: Duration = Duration::from_secs(30);

/// A spot's latest report that has not been applied yet.
#[derive(Debug, sqlx::FromRow)]
struct Report {
    place_id: Uuid,
    /// The place's kind: `ams` or `external`.
    kind: String,
    /// The spot's key: the AMS position, or 1 for an external holder.
    position: i32,
    seen_at: DateTime<Utc>,
    loaded: bool,
    tag_kind: Option<String>,
    tag: Option<String>,
    printer_name: String,
}

impl Report {
    /// A spool's position in the spot: an AMS position, or none on an external holder.
    fn spool_position(&self) -> Option<i32> {
        (self.kind == "ams").then_some(self.position)
    }
}

#[derive(Debug, sqlx::FromRow)]
struct Placed {
    id: Uuid,
    placed_at: DateTime<Utc>,
    place_id: Option<Uuid>,
    position: Option<i32>,
}

/// Applies every report not applied yet, after adding the places the printers report. Answers how
/// many spools moved.
pub async fn apply(pool: &PgPool) -> Result<u64, sqlx::Error> {
    printer_places::sync(pool).await?;
    let mut tx = pool.begin().await?;
    // One apply at a time, so two cannot move the same spool from one report.
    sqlx::query("select pg_advisory_xact_lock(hashtext('filament: printer moves'))")
        .execute(&mut *tx)
        .await?;
    let reports: Vec<Report> = sqlx::query_as(concat!(
        "select p.id as place_id, p.kind, pp.position, pp.seen_at, pp.loaded, pp.tag_kind, \
         pp.tag, pr.name as printer_name \
         from printer_positions pp join printers pr on pr.id = pp.printer_id ",
        report_place!(),
        " left join printer_reports_applied a on a.place_id = p.id and a.position = pp.position \
         where pp.attached and not pp.unreported and (a.seen_at is null or pp.seen_at > a.seen_at) \
         order by pp.seen_at, p.id, pp.position",
    ))
    .fetch_all(&mut *tx)
    .await?;
    let mut moved = 0;
    // A move can change the occupants or placement time the next report sees.
    for report in &reports {
        moved += apply_one(&mut tx, report).await?;
    }
    mark_applied(&mut tx, &reports).await?;
    if moved > 0 {
        sqlx::query("select pg_notify($1, '')")
            .bind(MOVED)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(moved)
}

/// The next scan only needs the newest time for each spot, including reports that made no moves.
async fn mark_applied(
    tx: &mut Transaction<'_, Postgres>,
    reports: &[Report],
) -> Result<(), sqlx::Error> {
    if reports.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "insert into printer_reports_applied (place_id, position, seen_at) \
         select place_id, position, max(seen_at) \
         from unnest($1::uuid[], $2::int[], $3::timestamptz[]) as r(place_id, position, seen_at) \
         group by place_id, position \
         on conflict (place_id, position) do update set seen_at = excluded.seen_at",
    )
    .bind(reports.iter().map(|r| r.place_id).collect::<Vec<_>>())
    .bind(reports.iter().map(|r| r.position).collect::<Vec<_>>())
    .bind(reports.iter().map(|r| r.seen_at).collect::<Vec<_>>())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The moves one report makes, or none when a spool it would move was placed after the printer
/// saw it. Answers how many spools moved.
async fn apply_one(
    tx: &mut Transaction<'_, Postgres>,
    report: &Report,
) -> Result<u64, sqlx::Error> {
    let here = report.spool_position();
    crate::displace::lock(tx, report.place_id).await?;
    let mut occupants: Vec<Placed> = sqlx::query_as(
        "select id, placed_at, place_id, position from spools \
         where place_id = $1 and position is not distinct from $2 and archived_at is null \
         order by number for update",
    )
    .bind(report.place_id)
    .bind(here)
    .fetch_all(&mut **tx)
    .await?;
    let tagged = match (&report.tag_kind, &report.tag) {
        (Some(kind), Some(tag)) if report.loaded => tagged(tx, kind, tag).await?,
        _ => None,
    };
    if report.loaded && tagged.is_none() {
        if report.tag_kind.is_none()
            || report
                .tag
                .as_deref()
                .is_none_or(|tag| tag.trim().is_empty())
        {
            return Ok(0);
        }
        let known: Vec<Uuid> = sqlx::query_scalar(
            "select spool_id from spool_tags where spool_id = any($1) \
             and released_at is null and kind = $2",
        )
        .bind(occupants.iter().map(|s| s.id).collect::<Vec<_>>())
        .bind(&report.tag_kind)
        .fetch_all(&mut **tx)
        .await?;
        occupants.retain(|spool| known.contains(&spool.id));
    }
    if let Some(spool) = &tagged {
        occupants.retain(|occupant| occupant.id != spool.id);
    }
    let coming =
        tagged.filter(|spool| spool.place_id != Some(report.place_id) || spool.position != here);
    let late = coming
        .iter()
        .chain(&occupants)
        .any(|spool| spool.placed_at > report.seen_at);
    if late {
        return Ok(0);
    }
    let name = report.printer_name.as_str();
    for spool in &occupants {
        moving::seen(tx, spool.id, None, None, report.seen_at, name).await?;
    }
    if let Some(spool) = &coming {
        moving::seen(
            tx,
            spool.id,
            Some(report.place_id),
            here,
            report.seen_at,
            name,
        )
        .await?;
    }
    let out = u64::try_from(occupants.len()).unwrap_or(u64::MAX);
    Ok(out.saturating_add(u64::from(coming.is_some())))
}

/// The spool in use whose tag of `kind` is `tag`, held until the apply is stored.
async fn tagged(
    tx: &mut Transaction<'_, Postgres>,
    kind: &str,
    tag: &str,
) -> Result<Option<Placed>, sqlx::Error> {
    sqlx::query_as(
        "select s.id, s.placed_at, s.place_id, s.position from spool_tags t \
         join spools s on s.id = t.spool_id \
         where t.kind = $1 and t.value = $2 and t.released_at is null and s.archived_at is null \
         for update of s",
    )
    .bind(kind)
    .bind(tag.trim().to_ascii_uppercase())
    .fetch_optional(&mut **tx)
    .await
}

/// Applies reports, and then what jobs used (`print_usage`) and what AMS units dried
/// (`ams_drying`), as the printer service writes them, until the service stops. A failed apply is
/// logged and tried again on the next notice or tick.
pub async fn watch(pool: PgPool) {
    let mut listener = listen(&pool).await;
    let mut tick = tokio::time::interval(EVERY);
    loop {
        next(listener.as_mut(), &mut tick).await;
        apply_all(&pool).await;
    }
}

/// Applies the reports, then what jobs used and what AMS units dried, logging a failure of any.
async fn apply_all(pool: &PgPool) {
    logged(apply(pool).await, "printer reports were not applied");
    logged(
        print_usage::apply(pool).await,
        "what printed jobs used was not applied",
    );
    logged(
        ams_drying::apply(pool).await,
        "drying runs an AMS reported were not applied",
    );
}

fn logged(applied: Result<u64, sqlx::Error>, failed: &str) {
    if let Err(error) = applied {
        tracing::warn!(%error, "{failed}");
    }
}

/// A connection listening for the printer service's notices, or `None` when there is none, and
/// reports are applied only on the tick.
async fn listen(pool: &PgPool) -> Option<PgListener> {
    let listening = async {
        let mut listener = PgListener::connect_with(pool).await?;
        listener
            .listen_all([CHANNEL, print_usage::CHANNEL, ams_drying::CHANNEL])
            .await?;
        Ok::<_, sqlx::Error>(listener)
    };
    listening
        .await
        .inspect_err(|error| {
            tracing::warn!(%error, "printer reports are applied only every 30 seconds");
        })
        .ok()
}

/// Waits for the printer service's next notice or the next tick, whichever comes first.
async fn next(listener: Option<&mut PgListener>, tick: &mut Interval) {
    let Some(listener) = listener else {
        tick.tick().await;
        return;
    };
    // `recv` reconnects by itself when the connection drops.
    let notice = tokio::select! {
        _ = tick.tick() => return,
        notice = listener.recv() => notice,
    };
    if let Err(error) = notice {
        // Wait for the tick, so a connection that keeps failing is not a busy loop.
        tracing::warn!(%error, "printer report notices failed");
        tick.tick().await;
    }
}
