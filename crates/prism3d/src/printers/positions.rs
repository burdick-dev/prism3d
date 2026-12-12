//! Where each printer can hold a spool and what it reports there (ADR 0019), written to
//! `printer_positions` for the filament service to read. This is the only code that writes that
//! table. A session writes it after a poll is saved, and only when what the printer reports has
//! changed since it last wrote: a printer that does not answer changes nothing, and a unit no
//! longer reported while it answers stays, marked as not attached. Each write notifies
//! `printer_positions` when it commits, with the printer's id, so the filament service applies the
//! moves it reports at once.

use sqlx::PgPool;
use uuid::Uuid;

use super::status::Position;
use super::status::PrinterStatus;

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

/// Writes every reported position, and marks the printer's others as not attached. `seen_at`
/// moves only for a position whose content changed.
pub(super) async fn write(
    pool: &PgPool,
    printer: Uuid,
    reported: &[Position],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    for position in reported {
        let slot = &position.slot;
        let filament = slot.filament.as_ref().filter(|_| slot.loaded);
        let tag = slot.tag.as_ref().filter(|_| slot.loaded);
        sqlx::query(
            "insert into printer_positions (printer_id, holder, unit_id, unit_serial, unit_model, \
             label, position, attached, loaded, material, color, brand, product, tag_kind, tag) \
             values ($1, $2, $3, $4, $5, $6, $7, true, $8, $9, $10, $11, $12, $13, $14) \
             on conflict (printer_id, holder, position) do update set \
             unit_id = excluded.unit_id, unit_serial = excluded.unit_serial, \
             unit_model = excluded.unit_model, label = excluded.label, attached = true, \
             loaded = excluded.loaded, material = excluded.material, color = excluded.color, \
             brand = excluded.brand, product = excluded.product, tag_kind = excluded.tag_kind, \
             tag = excluded.tag, seen_at = case when \
             (printer_positions.loaded, printer_positions.material, printer_positions.color, \
              printer_positions.brand, printer_positions.product, printer_positions.tag_kind, \
              printer_positions.tag) is distinct from (excluded.loaded, excluded.material, \
              excluded.color, excluded.brand, excluded.product, excluded.tag_kind, excluded.tag) \
             then now() else printer_positions.seen_at end",
        )
        .bind(printer)
        .bind(&position.holder)
        .bind(position.unit_id)
        .bind(&position.unit_serial)
        .bind(&position.unit_model)
        .bind(&position.label)
        .bind(position.position)
        .bind(slot.loaded)
        .bind(slot.material.as_ref().filter(|_| slot.loaded))
        .bind(slot.color.as_ref().filter(|_| slot.loaded))
        .bind(filament.and_then(|filament| filament.brand.as_ref()))
        .bind(filament.and_then(|filament| filament.name.as_ref()))
        .bind(tag.map(|tag| &tag.kind))
        .bind(tag.map(|tag| &tag.value))
        .execute(&mut *tx)
        .await?;
    }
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
