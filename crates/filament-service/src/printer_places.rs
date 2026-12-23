//! Reconcile Filament places and screen-only slot display from the Machines snapshot.

use prism3d_contracts::machines::materials_v1::{
    ActivePrint, Availability, CurrentMachine, FdmHolder, HolderKind, HolderPresence, ReportedSlot,
    SlotReport,
};
use serde::Serialize;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

type Tx<'a> = Transaction<'a, Postgres>;

pub(crate) async fn reconcile(
    tx: &mut Tx<'_>,
    machines: &[CurrentMachine],
) -> Result<(), sqlx::Error> {
    let mut slots = Vec::new();
    let ids: Vec<_> = machines
        .iter()
        .map(|machine| Uuid::from(machine.id))
        .collect();
    let mut changed = sqlx::query("delete from filament_machine_display where id <> all($1)")
        .bind(ids)
        .execute(&mut **tx)
        .await?
        .rows_affected()
        > 0;
    for machine in machines {
        changed |= save_machine(tx, machine).await?;
        let mut holders: Vec<_> = machine
            .holders
            .iter()
            .filter(|holder| holder.presence != HolderPresence::Detached)
            .collect();
        holders.sort_by_key(|holder| match holder.kind {
            HolderKind::Ams { port, .. } => Some(u32::from(port)),
            HolderKind::External { .. } => None,
        });
        let mut rank = 0_u8;
        for holder in holders {
            if matches!(holder.kind, HolderKind::Ams { .. }) {
                rank = rank.saturating_add(1);
            }
            let place = holder_place(tx, machine, holder, rank).await?;
            for slot in &holder.slots {
                slots.push(DisplaySlot::new(machine, holder, place, slot)?);
            }
        }
    }
    if write_slots(tx, &slots).await? || changed {
        sqlx::query("select notify_filament_change('places', null)")
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

async fn save_machine(tx: &mut Tx<'_>, machine: &CurrentMachine) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "insert into filament_machine_display (id, name, model, status, job_state)
         values ($1, $2, $3, $4, $5)
         on conflict (id) do update set name = excluded.name, model = excluded.model,
             status = excluded.status, job_state = excluded.job_state
         where filament_machine_display is distinct from excluded",
    )
    .bind(Uuid::from(machine.id))
    .bind(&machine.name)
    .bind(&machine.model)
    .bind(match machine.availability {
        Availability::Online => Some("available"),
        Availability::Offline => Some("unavailable"),
        Availability::Unknown => None,
    })
    .bind(match machine.active_print {
        Some(ActivePrint::Printing) => Some("printing"),
        Some(ActivePrint::Paused) => Some("paused"),
        None => None,
    })
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected() > 0)
}

async fn holder_place(
    tx: &mut Tx<'_>,
    machine: &CurrentMachine,
    holder: &FdmHolder,
    rank: u8,
) -> Result<Uuid, sqlx::Error> {
    match &holder.kind {
        HolderKind::Ams {
            port,
            serial,
            model,
            positions,
        } => {
            let unit = Ams {
                machine: machine.id.into(),
                port: number(u32::from(*port))?,
                serial: serial.as_ref().map(AsRef::as_ref),
                model: model.as_deref(),
                size: number(positions.get())?,
                name: format!(
                    "{} {}",
                    machine.name,
                    char::from(b'A' + rank.saturating_sub(1).min(25))
                ),
            };
            ams_place(tx, &unit).await
        }
        HolderKind::External { label } => {
            let label = label.as_deref().unwrap_or("External");
            sqlx::query_scalar(
                "insert into places (id, kind, name, printer_id, holder, label)
                 values (gen_random_uuid(), 'external', $1, $2, $3, $4)
                 on conflict (printer_id, holder) where kind = 'external' do update
                 set name = excluded.name, label = excluded.label returning id",
            )
            .bind(format!("{} {label}", machine.name))
            .bind(Uuid::from(machine.id))
            .bind(holder.key.as_ref())
            .bind(label)
            .fetch_one(&mut **tx)
            .await
        }
    }
}

struct Ams<'a> {
    machine: Uuid,
    port: i32,
    serial: Option<&'a str>,
    model: Option<&'a str>,
    size: i32,
    name: String,
}

async fn ams_place(tx: &mut Tx<'_>, unit: &Ams<'_>) -> Result<Uuid, sqlx::Error> {
    // Follow a known serial across ports. Adopt a previously anonymous AMS only
    // on the exact port; an anonymous report doesn't choose between two serials.
    let known: Option<Uuid> = sqlx::query_scalar(
        "select id from places where kind = 'ams' and (
            ($1::text is not null and unit_serial = $1)
            or (unit_serial is null and printer_id = $2 and unit_id = $3)
            or ($1::text is null and printer_id = $2 and unit_id = $3 and not exists (
                select from places o where o.kind = 'ams' and o.id <> places.id
                and o.printer_id = $2 and o.unit_id = $3)))
         order by unit_serial is null limit 1",
    )
    .bind(unit.serial)
    .bind(unit.machine)
    .bind(unit.port)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(id) = known {
        sqlx::query(
            "update places set printer_id = $2, unit_id = $3, unit_model = $4,
                 position_count = $5, unit_serial = coalesce(unit_serial, $6) where id = $1
             and (printer_id, unit_id, unit_model, position_count, unit_serial)
                 is distinct from ($2, $3, $4, $5, coalesce(unit_serial, $6))",
        )
        .bind(id)
        .bind(unit.machine)
        .bind(unit.port)
        .bind(unit.model)
        .bind(unit.size)
        .bind(unit.serial)
        .execute(&mut **tx)
        .await?;
        return Ok(id);
    }
    sqlx::query_scalar(
        "insert into places (id, kind, name, printer_id, unit_id, unit_serial, unit_model, position_count)
         values (gen_random_uuid(), 'ams', $1, $2, $3, $4, $5, $6) returning id",
    )
    .bind(free_name(tx, &unit.name).await?)
    .bind(unit.machine)
    .bind(unit.port)
    .bind(unit.serial)
    .bind(unit.model)
    .bind(unit.size)
    .fetch_one(&mut **tx)
    .await
}

async fn free_name(tx: &mut Tx<'_>, name: &str) -> Result<String, sqlx::Error> {
    let taken: Vec<String> = sqlx::query_scalar("select lower(name) from places")
        .fetch_all(&mut **tx)
        .await?;
    if !taken.contains(&name.to_lowercase()) {
        return Ok(name.to_owned());
    }
    Ok((2..)
        .map(|number| format!("{name} {number}"))
        .find(|candidate| !taken.contains(&candidate.to_lowercase()))
        .unwrap_or_else(|| name.to_owned()))
}

#[derive(Serialize)]
struct DisplaySlot<'a> {
    place_id: Uuid,
    printer_id: Uuid,
    holder: &'a str,
    unit_id: Option<i32>,
    unit_serial: Option<&'a str>,
    position: i32,
    seen_at: Option<chrono::DateTime<chrono::Utc>>,
    loaded: bool,
    tag_kind: Option<&'a str>,
    tag: Option<&'a str>,
    material: Option<&'a str>,
    brand: Option<&'a str>,
    product: Option<&'a str>,
    color: Option<String>,
    remaining: Option<f64>,
    note: Option<&'a str>,
}

impl<'a> DisplaySlot<'a> {
    fn new(
        machine: &CurrentMachine,
        holder: &'a FdmHolder,
        place_id: Uuid,
        slot: &'a ReportedSlot,
    ) -> Result<Self, sqlx::Error> {
        let (unit_id, unit_serial) = match &holder.kind {
            HolderKind::Ams { port, serial, .. } => (
                Some(number(u32::from(*port))?),
                serial.as_ref().map(AsRef::as_ref),
            ),
            HolderKind::External { .. } => (None, None),
        };
        let (seen_at, details) = match &slot.report {
            SlotReport::Unreported => (None, None),
            SlotReport::Empty { observed_at } => (Some(*observed_at), None),
            SlotReport::Loaded {
                observed_at,
                details,
            } => (Some(*observed_at), Some(details)),
        };
        let tag = details.and_then(|slot| slot.tag.as_ref());
        Ok(Self {
            place_id,
            printer_id: machine.id.into(),
            holder: holder.key.as_ref(),
            unit_id,
            unit_serial,
            position: number(slot.position.get())?,
            seen_at,
            loaded: details.is_some(),
            tag_kind: tag.map(|tag| tag.kind.as_str()),
            tag: tag.map(|tag| tag.value.as_str()),
            material: details.and_then(|slot| slot.material.as_deref()),
            brand: details.and_then(|slot| slot.brand.as_deref()),
            product: details.and_then(|slot| slot.product.as_deref()),
            color: details
                .and_then(|slot| slot.rgb.map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}"))),
            remaining: details.and_then(|slot| slot.remaining.map(f64::from)),
            note: slot.note.as_deref(),
        })
    }
}

async fn write_slots(tx: &mut Tx<'_>, slots: &[DisplaySlot<'_>]) -> Result<bool, sqlx::Error> {
    // Replace as one transaction, but do not invalidate the UI for a no-op poll.
    sqlx::query_scalar(
        "with input as (select * from jsonb_populate_recordset(null::filament_slot_display, $1)),
         gone as (delete from filament_slot_display d where not exists (
             select from input i where (i.place_id, i.position) = (d.place_id, d.position))
             returning 1),
         saved as (insert into filament_slot_display select * from input
             on conflict (place_id, position) do update set
                 printer_id = excluded.printer_id, holder = excluded.holder, unit_id = excluded.unit_id,
                 unit_serial = excluded.unit_serial, seen_at = excluded.seen_at, loaded = excluded.loaded,
                 tag_kind = excluded.tag_kind, tag = excluded.tag, material = excluded.material,
                 brand = excluded.brand, product = excluded.product, color = excluded.color,
                 remaining = excluded.remaining, note = excluded.note
             where filament_slot_display is distinct from excluded returning 1)
         select exists(select from gone union all select from saved)",
    )
    .bind(sqlx::types::Json(slots))
    .fetch_one(&mut **tx)
    .await
}

pub(crate) fn number(value: u32) -> Result<i32, sqlx::Error> {
    i32::try_from(value).map_err(|error| sqlx::Error::Protocol(error.to_string()))
}

macro_rules! attached {
    () => {
        "(p.kind = 'ams' and exists (select from filament_slot_display d where d.place_id = p.id))"
    };
}
pub(crate) use attached;

macro_rules! current_holder {
    () => { "(p.kind = 'external' and exists (select from filament_slot_display d where d.place_id = p.id))" };
}
pub(crate) use current_holder;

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
