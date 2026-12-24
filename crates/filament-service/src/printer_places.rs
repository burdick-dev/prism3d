//! Reconcile Filament places and screen-only slot display from the Machines snapshot.

use prism3d_contracts::machines::materials_v1::{
    CurrentMachine, FdmHolder, HolderKind, HolderPresence, ReportedSlot, SlotReport,
};
use serde::Serialize;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

type Tx<'a> = Transaction<'a, Postgres>;

mod store;

pub(crate) async fn reconcile(
    tx: &mut Tx<'_>,
    machines: &[CurrentMachine],
) -> Result<(), sqlx::Error> {
    let mut slots = Vec::new();
    let ids: Vec<_> = machines
        .iter()
        .map(|machine| Uuid::from(machine.id))
        .collect();
    let mut changed = store::remove_departed_machines(tx, ids).await?;
    for machine in machines {
        changed |= store::save_machine(tx, machine).await?;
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
    if store::write_slots(tx, &slots).await? || changed {
        store::notify_places(tx).await?;
    }
    Ok(())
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
            store::external_place(
                tx,
                format!("{} {label}", machine.name),
                machine.id.into(),
                holder.key.as_ref(),
                label,
            )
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
    if let Some(id) = store::known_ams(tx, unit).await? {
        store::update_ams(tx, id, unit).await?;
        return Ok(id);
    }
    let name = free_name(tx, &unit.name).await?;
    store::insert_ams(tx, name, unit).await
}

async fn free_name(tx: &mut Tx<'_>, name: &str) -> Result<String, sqlx::Error> {
    let taken = store::names(tx).await?;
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
