//! Where each printer can hold a spool and what it reports there (ADR 0019), written to
//! `printer_positions` and the Machines material feed in one transaction. A position no
//! longer reported while its machine answers stays on file, marked as detached.

use std::collections::HashMap;

use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query, extension::postgres::PgExpr};
use sea_query_sqlx::SqlxBinder;
use sqlx::types::chrono::{DateTime, Utc};
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use super::materials;
use super::status::Filament;
use super::status::Position;
use super::status::PrinterStatus;
use super::status::SlotTag;
use super::usage::OccupancyStamps;

/// What one session last wrote, so an unchanged report writes nothing.
#[derive(Default)]
pub(super) struct Positions {
    written: Option<Vec<Position>>,
    gap_recorded: bool,
}

impl Positions {
    pub(super) fn forget_report(&mut self) {
        self.written = None;
        self.gap_recorded = false;
    }

    #[cfg(test)]
    pub(super) async fn after_poll(
        &mut self,
        pool: &PgPool,
        printer: Uuid,
        update: &PrinterStatus,
    ) {
        self.record(pool, printer, update, Utc::now()).await;
    }

    /// Exact occupancy timestamps from this accepted report and whether the
    /// snapshot or replay stream changed. Absence means no report was accepted.
    pub(super) async fn record(
        &mut self,
        pool: &PgPool,
        printer: Uuid,
        update: &PrinterStatus,
        observed_at: DateTime<Utc>,
    ) -> (Option<OccupancyStamps>, bool) {
        let Some(reported) = update
            .readings
            .as_ref()
            .filter(|_| update.state != "unavailable")
            .and_then(|readings| readings.positions.as_ref())
        else {
            return (None, self.record_gap(pool, printer, observed_at).await);
        };
        self.gap_recorded = false;
        match self
            .record_report(pool, printer, reported, observed_at)
            .await
        {
            Ok((stamps, changed)) => (Some(stamps), changed),
            Err(error) => {
                self.forget_report();
                tracing::warn!(%printer, %error, "printer positions were not recorded");
                (None, false)
            }
        }
    }

    async fn record_gap(&mut self, pool: &PgPool, printer: Uuid, at: DateTime<Utc>) -> bool {
        self.written = None;
        if self.gap_recorded {
            return false;
        }
        match gap(pool, printer, at).await {
            Ok(changed) => {
                self.gap_recorded = true;
                changed
            }
            Err(error) => {
                tracing::warn!(%printer, %error, "printer report loss was not recorded");
                false
            }
        }
    }

    async fn record_report(
        &mut self,
        pool: &PgPool,
        printer: Uuid,
        reported: &[Position],
        at: DateTime<Utc>,
    ) -> sqlx::Result<(OccupancyStamps, bool)> {
        let changed = self.written.as_deref() != Some(reported);
        // A different printer can introduce or resolve ambiguity without
        // changing the contents of this printer's next report.
        if !changed && !materials::has_ambiguous_positions(pool, printer).await? {
            return Ok((materials::accepted_stamps(pool, printer).await?, false));
        }
        let (stamps, durable_change) =
            write_at(pool, printer, reported, at, self.written.is_none()).await?;
        self.written = Some(reported.to_vec());
        Ok((stamps, changed || durable_change))
    }
}

/// The filament and tag a position reports, only while something is loaded in it.
fn held_filament(position: &Position) -> Option<&Filament> {
    position
        .slot
        .filament
        .as_ref()
        .filter(|_| position.slot.loaded)
}

fn held_tag(position: &Position) -> Option<&SlotTag> {
    position.slot.tag.as_ref().filter(|_| position.slot.loaded)
}

/// A statement cannot change a row twice, so a position reported twice counts once, as its last
/// report.
fn last_of_each(reported: &[Position]) -> Vec<&Position> {
    let mut last: HashMap<(&str, i32), &Position> = HashMap::new();
    for position in reported {
        last.insert((position.holder.as_str(), position.position), position);
    }
    reported
        .iter()
        .filter(|position| {
            last.get(&(position.holder.as_str(), position.position))
                .is_some_and(|last| std::ptr::eq(*last, *position))
        })
        .collect()
}

// Compare occupancy as a row: a new percentage or loss of reporting is not a move, but
// even an empty slot is new evidence when reporting resumes.
const UPSERT: &str = "
    insert into printer_positions as previous
        (printer_id, holder, unit_id, unit_serial, unit_model, label, position, attached,
         loaded, material, color, brand, product, tag_kind, tag, note, remaining, unreported,
         occupancy_recorded, seen_at)
    select $1, incoming.*, true, $19 from unnest(
        $2::text[], $3::int[], $4::text[], $5::text[], $6::text[], $7::int[], $8::bool[],
        $9::bool[], $10::text[], $11::text[], $12::text[], $13::text[], $14::text[],
        $15::text[], $16::text[], $17::float8[], $18::bool[]) as incoming
    on conflict (printer_id, holder, position) do update set
        unit_id = excluded.unit_id, unit_serial = excluded.unit_serial,
        unit_model = excluded.unit_model, label = excluded.label, attached = true,
        loaded = excluded.loaded, material = excluded.material, color = excluded.color,
        brand = excluded.brand, product = excluded.product, tag_kind = excluded.tag_kind,
        tag = excluded.tag, note = excluded.note, remaining = excluded.remaining,
        unreported = excluded.unreported, occupancy_recorded = true, report_lost = false,
        seen_at = case
            when excluded.unreported then previous.seen_at
            when $20 or previous.unreported or previous.report_lost or not previous.attached or not previous.occupancy_recorded or
                (previous.loaded, previous.material, previous.color, previous.brand,
                 previous.product, previous.tag_kind, previous.tag, previous.unit_serial)
                is distinct from
                (excluded.loaded, excluded.material, excluded.color, excluded.brand,
                 excluded.product, excluded.tag_kind, excluded.tag, excluded.unit_serial)
            then excluded.seen_at
            else previous.seen_at end";

/// Upserts the reported positions in one statement.
async fn upsert(
    tx: &mut PgConnection,
    printer: Uuid,
    reported: &[Position],
    observed_at: DateTime<Utc>,
    first: bool,
) -> sqlx::Result<()> {
    let sent = last_of_each(reported);
    // PostgreSQL zips arrays with nullable elements that SeaQuery's SQLx binder cannot encode.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(UPSERT)
        .bind(printer)
        .bind(sent.iter().map(|p| p.holder.as_str()).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.unit_id).collect::<Vec<_>>())
        .bind(
            sent.iter()
                .map(|p| p.unit_serial.as_deref())
                .collect::<Vec<_>>(),
        )
        .bind(
            sent.iter()
                .map(|p| p.unit_model.as_deref())
                .collect::<Vec<_>>(),
        )
        .bind(sent.iter().map(|p| p.label.as_deref()).collect::<Vec<_>>())
        .bind(sent.iter().map(|p| p.position).collect::<Vec<_>>())
        .bind(vec![true; sent.len()])
        .bind(sent.iter().map(|p| p.slot.loaded).collect::<Vec<_>>())
        .bind(
            sent.iter()
                .map(|p| p.slot.material.as_deref().filter(|_| p.slot.loaded))
                .collect::<Vec<_>>(),
        )
        .bind(
            sent.iter()
                .map(|p| p.slot.color.as_deref().filter(|_| p.slot.loaded))
                .collect::<Vec<_>>(),
        )
        .bind(
            sent.iter()
                .map(|p| held_filament(p).and_then(|f| f.brand.as_deref()))
                .collect::<Vec<_>>(),
        )
        .bind(
            sent.iter()
                .map(|p| held_filament(p).and_then(|f| f.name.as_deref()))
                .collect::<Vec<_>>(),
        )
        .bind(
            sent.iter()
                .map(|p| held_tag(p).map(|t| t.kind.as_str()))
                .collect::<Vec<_>>(),
        )
        .bind(
            sent.iter()
                .map(|p| held_tag(p).map(|t| t.value.as_str()))
                .collect::<Vec<_>>(),
        )
        .bind(sent.iter().map(|p| p.note.as_deref()).collect::<Vec<_>>())
        .bind(
            sent.iter()
                .map(|p| {
                    p.slot
                        .remaining
                        .filter(|_| p.slot.loaded && !p.slot.unreported)
                })
                .collect::<Vec<_>>(),
        )
        .bind(
            sent.iter()
                .map(|p| uncertain_report(p, reported))
                .collect::<Vec<_>>(),
        )
        .bind(observed_at)
        .bind(first)
        .execute(tx)
        .await?;
    Ok(())
}

fn uncertain_report(slot: &Position, all: &[Position]) -> bool {
    slot.slot.unreported
        || all.iter().any(|other| {
            other.holder == slot.holder
                && other.position == slot.position
                && (other.unit_serial != slot.unit_serial
                    || other.slot.unreported
                    || other.slot.loaded != slot.slot.loaded
                    || held_tag(other) != held_tag(slot))
        })
}

/// Writes every reported position, and marks the printer's others as not attached. `seen_at`
/// moves only for a position whose content changed.
#[cfg(test)]
pub(super) async fn write(
    pool: &PgPool,
    printer: Uuid,
    reported: &[Position],
) -> Result<(), sqlx::Error> {
    write_at(pool, printer, reported, Utc::now(), false)
        .await
        .map(|_| ())
}

async fn write_at(
    pool: &PgPool,
    printer: Uuid,
    reported: &[Position],
    observed_at: DateTime<Utc>,
    first: bool,
) -> sqlx::Result<(OccupancyStamps, bool)> {
    let mut tx = pool.begin().await?;
    materials::lock_stream(&mut tx).await?;
    let mut before = materials::slot_rows(&mut tx, None).await?;
    if first {
        for row in before
            .iter_mut()
            .filter(|row| row.printer_id == printer && row.attached)
        {
            // A new session has no evidence of continuity with a previous
            // session even if it sees the same tag as the old session did.
            row.occupancy_recorded = false;
        }
    }
    upsert(&mut tx, printer, reported, observed_at, first).await?;
    detach_transferred(&mut tx, printer, reported).await?;
    detach_missing(&mut tx, printer, reported).await?;
    let flags_changed = materials::suppress_ambiguity(&mut tx, printer).await?;
    let published = materials::record_occupancy(&mut tx, &before, observed_at).await?;
    let stamps = materials::accepted_stamps(&mut *tx, printer).await?;
    tx.commit().await?;
    Ok((stamps, flags_changed || published))
}

async fn detach_transferred(
    db: &mut PgConnection,
    printer: Uuid,
    reported: &[Position],
) -> sqlx::Result<()> {
    // An AMS is in one printer at a time: one this printer reports by its serial is no longer
    // attached to a printer that last reported it before going offline.
    let serials = last_of_each(reported)
        .into_iter()
        .filter(|p| !uncertain_report(p, reported))
        .filter_map(|p| p.unit_serial.clone());
    let (sql, args) = Query::update()
        .table("printer_positions")
        .from("printers")
        .value("attached", false)
        .and_where(Expr::col(("printers", "id")).eq(Expr::col(("printer_positions", "printer_id"))))
        .and_where(Expr::col(("printer_positions", "printer_id")).ne(printer))
        .and_where(Expr::col(("printer_positions", "attached")))
        .and_where(Expr::col(("printer_positions", "unit_serial")).eq_any(serials))
        .and_where(
            Expr::col(("printers", "status"))
                .is_null()
                .or(Expr::col(("printers", "status")).eq("unavailable"))
                .or(Expr::col(("printer_positions", "report_lost"))),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}

async fn detach_missing(
    db: &mut PgConnection,
    printer: Uuid,
    reported: &[Position],
) -> sqlx::Result<()> {
    let holders: Vec<&str> = reported.iter().map(|p| p.holder.as_str()).collect();
    let numbers: Vec<i32> = reported.iter().map(|p| p.position).collect();
    // PostgreSQL zips holder and slot arrays before the anti-join: matching the two
    // lists independently could retain a position that was not reported.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "update printer_positions p set attached = false \
         where p.printer_id = $1 and p.attached and not exists ( \
             select 1 from unnest($2::text[], $3::int[]) as r (holder, position) \
             where r.holder = p.holder and r.position = p.position)",
    )
    .bind(printer)
    .bind(&holders)
    .bind(&numbers)
    .execute(db)
    .await?;
    Ok(())
}

async fn gap(pool: &PgPool, printer: Uuid, observed_at: DateTime<Utc>) -> sqlx::Result<bool> {
    let mut tx = pool.begin().await?;
    materials::lock_stream(&mut tx).await?;
    let before = materials::slot_rows(&mut tx, Some(printer)).await?;
    let (sql, args) = Query::update()
        .table("printer_positions")
        .value("report_lost", true)
        .and_where(Expr::col("printer_id").eq(printer))
        .and_where(Expr::col("attached"))
        .and_where(Expr::col("report_lost").not())
        .build_sqlx(PostgresQueryBuilder);
    let lost = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    if lost.rows_affected() != 0 {
        let after = materials::slot_rows(&mut tx, Some(printer)).await?;
        materials::publish_occupancy(&mut tx, &before, after, observed_at).await?;
    }
    tx.commit().await?;
    Ok(lost.rows_affected() != 0)
}

#[cfg(test)]
#[path = "positions_tests.rs"]
mod tests;
