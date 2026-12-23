//! Where each printer can hold a spool and what it reports there (ADR 0019), written to
//! `printer_positions` for the filament service to read. This is the only code that writes that
//! table. A session writes it after a poll is saved, and only when what the printer reports has
//! changed since it last wrote: a printer that does not answer changes nothing, and a unit no
//! longer reported while it answers stays, marked as not attached. Each write notifies
//! `printer_positions` when it commits, with the printer's id, so the filament service applies the
//! moves it reports at once.

use std::collections::HashMap;

use sqlx::PgPool;
use uuid::Uuid;

use super::status::Filament;
use super::status::Position;
use super::status::PrinterStatus;
use super::status::SlotTag;

/// What one session last wrote, so an unchanged report writes nothing.
#[derive(Default)]
pub(super) struct Positions {
    written: Option<Vec<Position>>,
}

impl Positions {
    /// Records the positions in `update` when they changed. A failed write is tried again on the
    /// next poll.
    pub(super) async fn after_poll(
        &mut self,
        pool: &PgPool,
        printer: Uuid,
        update: &PrinterStatus,
    ) {
        if update.state == "unavailable" {
            return;
        }
        let Some(reported) = update
            .readings
            .as_ref()
            .and_then(|readings| readings.positions.as_ref())
        else {
            return;
        };
        if self.written.as_ref() == Some(reported) {
            return;
        }
        match write(pool, printer, reported).await {
            Ok(()) => self.written = Some(reported.clone()),
            Err(error) => {
                tracing::warn!(%printer, %error, "printer positions were not recorded");
            }
        }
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

// `seen_at` dates a report that can move a spool. A new percentage or loss of reporting
// is not a move. Once reporting resumes, even an empty slot is a new observation.
const UPSERT: &str = "
    insert into printer_positions as previous
        (printer_id, holder, unit_id, unit_serial, unit_model, label, position, attached,
         loaded, material, color, brand, product, tag_kind, tag, note, remaining, unreported)
    select $1, * from unnest(
        $2::text[], $3::int[], $4::text[], $5::text[], $6::text[], $7::int[], $8::bool[],
        $9::bool[], $10::text[], $11::text[], $12::text[], $13::text[], $14::text[],
        $15::text[], $16::text[], $17::float8[], $18::bool[])
    on conflict (printer_id, holder, position) do update set
        unit_id = excluded.unit_id, unit_serial = excluded.unit_serial,
        unit_model = excluded.unit_model, label = excluded.label, attached = true,
        loaded = excluded.loaded, material = excluded.material, color = excluded.color,
        brand = excluded.brand, product = excluded.product, tag_kind = excluded.tag_kind,
        tag = excluded.tag, note = excluded.note, remaining = excluded.remaining,
        unreported = excluded.unreported,
        seen_at = case
            when excluded.unreported then previous.seen_at
            when previous.unreported or
                (previous.loaded, previous.material, previous.color, previous.brand,
                 previous.product, previous.tag_kind, previous.tag)
                is distinct from
                (excluded.loaded, excluded.material, excluded.color, excluded.brand,
                 excluded.product, excluded.tag_kind, excluded.tag)
            then now()
            else previous.seen_at end";

/// Upserts the reported positions in one statement.
async fn upsert(
    tx: &mut sqlx::PgConnection,
    printer: Uuid,
    reported: &[Position],
) -> Result<(), sqlx::Error> {
    let sent = last_of_each(reported);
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
        .bind(sent.iter().map(|p| p.slot.unreported).collect::<Vec<_>>())
        .execute(tx)
        .await?;
    Ok(())
}

/// Writes every reported position, and marks the printer's others as not attached. `seen_at`
/// moves only for a position whose content changed.
pub(super) async fn write(
    pool: &PgPool,
    printer: Uuid,
    reported: &[Position],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    upsert(&mut tx, printer, reported).await?;
    // An AMS is in one printer at a time: one this printer reports by its serial is no longer
    // attached to a printer that last reported it before going offline.
    let serials: Vec<&str> = reported
        .iter()
        .filter_map(|p| p.unit_serial.as_deref())
        .collect();
    sqlx::query(
        "update printer_positions set attached = false \
         where printer_id <> $1 and attached and unit_serial = any($2::text[])",
    )
    .bind(printer)
    .bind(&serials)
    .execute(&mut *tx)
    .await?;
    let holders: Vec<&str> = reported.iter().map(|p| p.holder.as_str()).collect();
    let numbers: Vec<i32> = reported.iter().map(|p| p.position).collect();
    sqlx::query(
        "update printer_positions p set attached = false \
         where p.printer_id = $1 and p.attached and not exists ( \
             select 1 from unnest($2::text[], $3::int[]) as r (holder, position) \
             where r.holder = p.holder and r.position = p.position)",
    )
    .bind(printer)
    .bind(&holders)
    .bind(&numbers)
    .execute(&mut *tx)
    .await?;
    // Postgres delivers a notice sent in a transaction only when it commits.
    sqlx::query("select pg_notify('printer_positions', $1)")
        .bind(printer.to_string())
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

#[cfg(test)]
#[path = "positions_tests.rs"]
mod tests;
