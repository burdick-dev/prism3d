//! Save one AMS run and its interval revisions under the material stream lock.

use sqlx::PgConnection;
use uuid::Uuid;

use super::{Run, Spot};
use crate::printers::materials::{self, Fact, Location, Presence};
use crate::printers::status::Position;

pub(super) async fn mask_ambiguous(
    db: &mut PgConnection,
    printer: Uuid,
    positions: &mut [Position],
) -> sqlx::Result<()> {
    let saved = materials::slot_rows(db, Some(printer)).await?;
    for position in positions {
        if let Some(slot) = saved
            .iter()
            .find(|s| s.holder == position.holder && s.position == position.position)
            && (matches!(slot.presence(), Presence::Detached | Presence::Unreported)
                || matches!(slot.presence(), Presence::Loaded(None)) && position.slot.tag.is_some())
        {
            position.slot.unreported = true;
        }
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct HeldSpot {
    run_id: Uuid,
    #[sqlx(flatten)]
    spot: Spot,
}

pub(super) async fn open_runs(db: &mut PgConnection, printer: Uuid) -> sqlx::Result<Vec<Run>> {
    let mut runs: Vec<Run> = sqlx::query_as(
        "select id, holder, unit_id, unit_serial, unit_name, started_at, ended_at,
                temperature_celsius from ams_drying_runs where printer_id = $1 and ended_at is null",
    )
    .bind(printer)
    .fetch_all(&mut *db)
    .await?;
    let ids: Vec<Uuid> = runs.iter().map(|run| run.id).collect();
    let mut spots: Vec<HeldSpot> = sqlx::query_as(
        "select run_id, id, position, present_from, present_until, tag_kind, tag, material,
                color, temperature_celsius, last_confirmed_at, uncertain, material_revision
         from ams_drying_spots where run_id = any($1) and present_until is null
         order by run_id, present_from, id",
    )
    .bind(&ids)
    .fetch_all(db)
    .await?;
    for run in &mut runs {
        let (its, others): (Vec<_>, Vec<_>) =
            spots.into_iter().partition(|held| held.run_id == run.id);
        run.spots = its.into_iter().map(|held| held.spot).collect();
        spots = others;
    }
    Ok(runs)
}

pub(super) async fn write(
    db: &mut PgConnection,
    printer: Uuid,
    run: &mut Run,
) -> sqlx::Result<bool> {
    sqlx::query(
        "insert into ams_drying_runs (id, printer_id, holder, unit_id, unit_serial, unit_name,
             started_at, ended_at, temperature_celsius) values ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         on conflict (id) do update set ended_at = excluded.ended_at,
             temperature_celsius = excluded.temperature_celsius, updated_at = now()",
    )
    .bind(run.id)
    .bind(printer)
    .bind(&run.holder)
    .bind(run.unit_id)
    .bind(&run.unit_serial)
    .bind(&run.unit_name)
    .bind(run.started_at)
    .bind(run.ended_at)
    .bind(run.temperature_celsius)
    .execute(&mut *db)
    .await?;
    let mut facts = Vec::new();
    for spot in &mut run.spots {
        let dirty = spot.dirty;
        save_spot(db, run.id, spot).await?;
        if dirty {
            facts.push(Fact::Drying {
                id: spot.id,
                revision: spot.material_revision,
                run: run.id,
                location: Location {
                    machine: printer,
                    holder: run.holder.clone(),
                    serial: run.unit_serial.clone(),
                    slot: spot.position,
                },
                unit_name: run.unit_name.clone(),
                tag: spot.tag_kind.clone().zip(
                    spot.tag
                        .as_deref()
                        .map(|tag| tag.trim().to_ascii_uppercase()),
                ),
                present_from: spot.present_from,
                present_until: spot.present_until,
                uncertain: spot.uncertain,
                target: if spot.present_until.is_none() {
                    run.temperature_celsius
                } else {
                    spot.temperature_celsius
                },
            });
        }
    }
    let changed = !facts.is_empty();
    materials::append(db, facts).await?;
    Ok(changed)
}

async fn save_spot(db: &mut PgConnection, run: Uuid, spot: &mut Spot) -> sqlx::Result<()> {
    spot.material_revision = sqlx::query_scalar(
        "insert into ams_drying_spots (id, run_id, position, present_from, present_until,
             tag_kind, tag, material, color, temperature_celsius, last_confirmed_at, uncertain, material_revision)
         values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13::int)
         on conflict (id) do update set present_until = excluded.present_until,
             temperature_celsius = excluded.temperature_celsius,
             last_confirmed_at = excluded.last_confirmed_at, uncertain = excluded.uncertain,
             material_revision = ams_drying_spots.material_revision + excluded.material_revision
         returning material_revision",
    ).bind(spot.id).bind(run).bind(spot.position).bind(spot.present_from)
     .bind(spot.present_until).bind(&spot.tag_kind).bind(&spot.tag).bind(&spot.material)
     .bind(&spot.color).bind(spot.temperature_celsius).bind(spot.last_confirmed_at)
     .bind(spot.uncertain).bind(i32::from(spot.dirty)).fetch_one(db).await?;
    spot.dirty = false;
    Ok(())
}
