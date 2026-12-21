//! AMS units and external holders as places (ADR 0019), kept in step with what the printers
//! report. The printer service writes `printer_positions`; this service reads it, as it reads
//! `printers`, and is the only writer of the places made from it.
//!
//! An AMS becomes a place the first time a printer reports it attached, named after that printer
//! and its unit letter, such as "H2D A". It is recognized by its serial number when the printer
//! reports one, else by its printer and the printer's id for it, and it follows the printer now
//! reporting it, keeping its name and its spools. One first reported without a serial number takes
//! the serial when its printer reports it later. Each external holder a printer reports is a
//! place named after the printer and the holder, such as "H2D External left"; a printer that
//! reports none has one "External" holder, so a spool can be placed on it by hand.

use sqlx::PgPool;
use sqlx::Postgres;
use sqlx::Transaction;
use uuid::Uuid;

/// An AMS unit as the printers report it now.
#[derive(Debug, sqlx::FromRow)]
struct Unit {
    printer_id: Uuid,
    printer_name: String,
    unit_id: i32,
    unit_serial: Option<String>,
    unit_model: Option<String>,
    positions: i32,
    /// The unit's place among its printer's units, from 1, for its letter.
    rank: i64,
}

/// Adds a place for each AMS unit and external holder a printer reports that has none, and moves
/// an AMS to the printer now reporting it.
pub async fn sync(pool: &PgPool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    // One sync at a time, so two first reads add each place once.
    sqlx::query("select pg_advisory_xact_lock(hashtext('filament: printer places'))")
        .execute(&mut *tx)
        .await?;
    let units: Vec<Unit> = sqlx::query_as(
        "select pp.printer_id, pr.name as printer_name, pp.unit_id, pp.unit_serial, \
         max(pp.unit_model) as unit_model, max(pp.position) as positions, \
         dense_rank() over (partition by pp.printer_id order by pp.unit_id) as rank \
         from printer_positions pp join printers pr on pr.id = pp.printer_id \
         where pp.unit_id is not null and pp.attached \
         group by pp.printer_id, pr.name, pp.unit_id, pp.unit_serial \
         order by pp.printer_id, pp.unit_id",
    )
    .fetch_all(&mut *tx)
    .await?;
    for unit in &units {
        unit_place(&mut tx, unit).await?;
    }
    externals(&mut tx).await?;
    tx.commit().await
}

/// The AMS place for `unit`, made the first time it is reported, attached to its printer now.
///
/// A unit first reported without a serial number and with one later is the place its printer's
/// unit had without one, when no place has that serial: the place takes the serial and keeps its
/// id, name and spools, so what was recorded against it stays. Only a place without a serial is
/// taken, so a unit with another serial in the same port is another AMS. A report without a serial
/// from a port with one AMS place is that place, so a unit that omits its serial once stays one.
async fn unit_place(tx: &mut Transaction<'_, Postgres>, unit: &Unit) -> Result<(), sqlx::Error> {
    let known: Option<Uuid> = sqlx::query_scalar(
        "select id from places where kind = 'ams' and ( \
         ($1::text is not null and unit_serial = $1) \
         or (unit_serial is null and printer_id = $2 and unit_id = $3) \
         or ($1::text is null and printer_id = $2 and unit_id = $3 and not exists ( \
             select 1 from places o where o.kind = 'ams' and o.id <> places.id \
             and o.printer_id = $2 and o.unit_id = $3))) \
         order by unit_serial is null limit 1",
    )
    .bind(&unit.unit_serial)
    .bind(unit.printer_id)
    .bind(unit.unit_id)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(id) = known {
        sqlx::query(
            "update places set printer_id = $2, unit_id = $3, unit_model = $4, \
             position_count = $5, unit_serial = coalesce(unit_serial, $6) where id = $1",
        )
        .bind(id)
        .bind(unit.printer_id)
        .bind(unit.unit_id)
        .bind(&unit.unit_model)
        .bind(unit.positions)
        .bind(&unit.unit_serial)
        .execute(&mut **tx)
        .await?;
        return Ok(());
    }
    let name = free_name(tx, &format!("{} {}", unit.printer_name, letter(unit.rank))).await?;
    sqlx::query(
        "insert into places (id, kind, name, printer_id, unit_id, unit_serial, unit_model, \
         position_count) values ($1, 'ams', $2, $3, $4, $5, $6, $7)",
    )
    .bind(Uuid::new_v4())
    .bind(&name)
    .bind(unit.printer_id)
    .bind(unit.unit_id)
    .bind(&unit.unit_serial)
    .bind(&unit.unit_model)
    .bind(unit.positions)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// A, B, C and D, as Bambu Studio and the printer's screen letter AMS units, then E onward.
fn letter(rank: i64) -> char {
    u8::try_from(rank.clamp(1, 26) - 1).map_or('A', |offset| char::from(b'A' + offset))
}

/// `name`, or `name 2`, `name 3` and so on when a place already has it.
async fn free_name(tx: &mut Transaction<'_, Postgres>, name: &str) -> Result<String, sqlx::Error> {
    let taken: Vec<String> = sqlx::query_scalar("select lower(name) from places")
        .fetch_all(&mut **tx)
        .await?;
    let free = |candidate: &String| !taken.contains(&candidate.to_lowercase());
    let first = name.to_string();
    if free(&first) {
        return Ok(first);
    }
    Ok((2..)
        .map(|number| format!("{name} {number}"))
        .find(free)
        .unwrap_or(first))
}

/// A place for each external holder a printer reports, and an "External" one for a printer that
/// reports no position at all. A printer that reports AMS positions and no holder, an H3C, has
/// none. Each is named after its printer as it is named now.
async fn externals(tx: &mut Transaction<'_, Postgres>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into places (id, kind, name, printer_id, holder, label) \
         select gen_random_uuid(), 'external', pr.name || ' ' || h.label, h.printer_id, \
         h.holder, h.label \
         from (select distinct on (printer_id, holder) printer_id, holder, label \
               from printer_positions where unit_id is null and attached \
               order by printer_id, holder) h \
         join printers pr on pr.id = h.printer_id \
         on conflict (printer_id, holder) where kind = 'external' \
         do update set label = excluded.label where places.label <> excluded.label",
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "insert into places (id, kind, name, printer_id, holder, label) \
         select gen_random_uuid(), 'external', pr.name || ' External', pr.id, 'external', \
         'External' from printers pr \
         where not exists (select 1 from printer_positions pp \
                           where pp.printer_id = pr.id and pp.attached) \
         on conflict (printer_id, holder) where kind = 'external' do nothing",
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "update places p set name = pr.name || ' ' || p.label from printers pr \
         where p.kind = 'external' and pr.id = p.printer_id and p.name <> pr.name || ' ' || p.label",
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// SQL for whether the place `p` stands in a query for an AMS a printer reports attached now: by
/// serial, or, for a report without one, the one AMS place in its port, as `unit_place` finds it.
/// Other places are never attached. A macro, so a query that uses it is still one literal.
macro_rules! attached {
    () => {
        "exists (select 1 from printer_positions pp where pp.attached \
     and p.kind = 'ams' and pp.printer_id = p.printer_id and pp.unit_id = p.unit_id \
     and (pp.unit_serial is not distinct from p.unit_serial \
         or (pp.unit_serial is null and not exists (select 1 from places o \
             where o.kind = 'ams' and o.id <> p.id \
             and o.printer_id = p.printer_id and o.unit_id = p.unit_id))))"
    };
}
pub(crate) use attached;

/// The physical holder a printer card can address. A printer with no reported positions
/// gets one default external holder. An old holder with stock is not an active destination.
macro_rules! current_holder {
    () => {
        "(p.kind = 'external' and pr.id is not null and (exists (select 1 from printer_positions pp \
             where pp.printer_id = p.printer_id and pp.holder = p.holder and pp.attached) \
         or (p.holder = 'external' and not exists (select 1 from printer_positions pp \
             where pp.printer_id = p.printer_id and pp.attached))))"
    };
}
pub(crate) use current_holder;

/// Keep a former holder visible until the last spool is moved off it.
macro_rules! shown_holder {
    () => {
        concat!(
            "(exists (select 1 from spools s where s.place_id = p.id and s.archived_at is null) or ",
            $crate::printer_places::current_holder!(),
            ")"
        )
    };
}
pub(crate) use shown_holder;

#[cfg(test)]
mod tests {
    use super::letter;

    #[test]
    fn units_are_lettered_in_their_printers_order() {
        assert_eq!([1, 2, 3, 4, 5].map(letter), ['A', 'B', 'C', 'D', 'E']);
    }
}
