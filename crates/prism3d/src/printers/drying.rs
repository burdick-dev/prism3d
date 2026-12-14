//! Drying runs an AMS reports (#12), written to `ams_drying_runs` and `ams_drying_spots` for the
//! filament service, which records a drying entry on each spool dried. This is the only code that
//! writes those tables. It names no spool and writes no spool.
//!
//! Only what the AMS reports counts, apart from jobs and the printer's state: a run starts at the
//! first report that the unit dries and ends at the first that it stopped, so its length is the
//! time between those reports. Its temperature is the one it is set to. The positions it dries are
//! the ones the unit names. A spool in one of them is there from the report it was first seen in
//! until the report it was gone or another spool was there instead.
//!
//! A run is written only when it changes, and each write notifies `ams_drying` when it commits,
//! with the run's id. A session restarted mid-run reads back its open runs and carries them on.

use sqlx::PgPool;
use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use uuid::Uuid;

use super::status::Position;
use super::status::PrinterStatus;
use super::status::Slot;
use super::status::UnitDrying;

/// The channel notified after a run is written.
pub const CHANNEL: &str = "ams_drying";

/// What was in one dried position, and when.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
struct Spot {
    id: Uuid,
    position: i32,
    present_from: DateTime<Utc>,
    present_until: Option<DateTime<Utc>>,
    tag_kind: Option<String>,
    tag: Option<String>,
    material: Option<String>,
    color: Option<String>,
    /// The run's temperature when this spool's time ended.
    temperature_celsius: Option<i32>,
}

impl Spot {
    fn new(position: i32, slot: &Slot, now: DateTime<Utc>) -> Self {
        let tag = slot.tag.as_ref();
        Self {
            id: Uuid::new_v4(),
            position,
            present_from: now,
            present_until: None,
            tag_kind: tag.map(|tag| tag.kind.clone()),
            tag: tag.map(|tag| tag.value.clone()),
            material: slot.material.clone(),
            color: slot.color.clone(),
            temperature_celsius: None,
        }
    }

    /// Whether `slot` holds the same spool: the same RFID tag, or with no tag, the same material
    /// and color.
    fn holds(&self, slot: &Slot) -> bool {
        match (&self.tag, &slot.tag) {
            (Some(tag), Some(now)) => *tag == now.value,
            (None, None) => self.material == slot.material && self.color == slot.color,
            _ => false,
        }
    }
}

/// One run, as far as it has gone.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
struct Run {
    id: Uuid,
    holder: String,
    unit_id: Option<i32>,
    unit_serial: Option<String>,
    unit_name: String,
    started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
    temperature_celsius: Option<i32>,
    /// The spots still there, and those that ended since the run was last written.
    #[sqlx(skip)]
    spots: Vec<Spot>,
    #[sqlx(skip)]
    changed: bool,
}

impl Run {
    fn start(unit: &UnitDrying, now: DateTime<Utc>) -> Self {
        Self {
            id: Uuid::new_v4(),
            holder: unit.holder.clone(),
            unit_id: unit.unit_id,
            unit_serial: unit.unit_serial.clone(),
            unit_name: unit.unit_name.clone(),
            started_at: now,
            ended_at: None,
            temperature_celsius: unit.temperature,
            spots: Vec::new(),
            changed: true,
        }
    }

    /// Ends each spot whose spool is gone or no longer dried, and starts one for each spool newly
    /// seen in a dried position. Without positions in the report, nothing is known to change.
    fn follow(&mut self, dried: &[i32], positions: Option<&[Position]>, now: DateTime<Utc>) {
        let Some(positions) = positions else {
            return;
        };
        self.close_gone(dried, positions, now);
        let holder = self.holder.clone();
        let loaded = |position: i32| loaded(positions, &holder, position);
        for &position in dried {
            let open = self
                .spots
                .iter()
                .any(|s| s.position == position && s.present_until.is_none());
            if let Some(slot) = loaded(position).filter(|_| !open) {
                self.spots.push(Spot::new(position, slot, now));
                self.changed = true;
            }
        }
    }

    /// Ends each spot whose spool is gone, or whose position is no longer dried. Starts none.
    fn close_gone(&mut self, dried: &[i32], positions: &[Position], now: DateTime<Utc>) {
        for spot in self.spots.iter_mut().filter(|s| s.present_until.is_none()) {
            let stays = dried.contains(&spot.position)
                && loaded(positions, &self.holder, spot.position)
                    .is_some_and(|slot| spot.holds(slot));
            if !stays {
                spot.present_until = Some(now);
                spot.temperature_celsius = self.temperature_celsius;
                self.changed = true;
            }
        }
    }

    /// Whether `unit` is an AMS other than the one this run began with. Both must name a serial.
    fn is_another_unit(&self, unit: &UnitDrying) -> bool {
        self.unit_serial.is_some()
            && unit.unit_serial.is_some()
            && self.unit_serial != unit.unit_serial
    }

    /// Takes what a report that the unit still dries says: the serial it names, the spools in its
    /// positions, and the temperature it is set to.
    fn carry_on(&mut self, unit: &UnitDrying, positions: Option<&[Position]>, now: DateTime<Utc>) {
        // A run started before the AMS gave its serial learns it, to find its place.
        if self.unit_serial.is_none() && unit.unit_serial.is_some() {
            self.unit_serial = unit.unit_serial.clone();
            self.changed = true;
        }
        // A spool gone by this report ends at the temperature it dried at.
        self.follow(&unit.positions, positions, now);
        if unit.temperature.is_some() && unit.temperature != self.temperature_celsius {
            self.temperature_celsius = unit.temperature;
            self.changed = true;
        }
    }

    fn end(&mut self, now: DateTime<Utc>) {
        self.ended_at = Some(now);
        for spot in self.spots.iter_mut().filter(|s| s.present_until.is_none()) {
            spot.present_until = Some(now);
            spot.temperature_celsius = self.temperature_celsius;
        }
        self.changed = true;
    }
}

/// The slot loaded in `holder`'s `position`, if a spool is there.
fn loaded<'a>(positions: &'a [Position], holder: &str, position: i32) -> Option<&'a Slot> {
    positions
        .iter()
        .find(|p| p.holder == holder && p.position == position)
        .map(|p| &p.slot)
        .filter(|slot| slot.loaded)
}

/// One printer's runs going on.
#[derive(Default)]
pub(super) struct Drying {
    /// Whether the runs an earlier session left open have been read back.
    read: bool,
    open: Vec<Run>,
}

impl Drying {
    /// Records what `update` says about drying. A failed write is tried again on the next poll.
    pub(super) async fn after_poll(
        &mut self,
        pool: &PgPool,
        printer: Uuid,
        update: &PrinterStatus,
    ) {
        if let Err(error) = self.record(pool, printer, update).await {
            tracing::warn!(%printer, %error, "drying runs were not recorded");
        }
    }

    async fn record(
        &mut self,
        pool: &PgPool,
        printer: Uuid,
        update: &PrinterStatus,
    ) -> Result<(), sqlx::Error> {
        let reported = update.readings.as_ref();
        let Some(readings) = reported.filter(|_| update.state != "unavailable") else {
            return Ok(());
        };
        let positions = readings.positions.as_deref();
        if readings.drying.is_empty() && positions.is_none() {
            return Ok(());
        }
        if !self.read {
            self.open = open_runs(pool, printer).await?;
            self.read = true;
        }
        let now = Utc::now();
        for unit in &readings.drying {
            self.observe(unit, positions, now);
        }
        self.reconcile(&readings.drying, positions, now);
        for run in self.open.iter_mut().filter(|run| run.changed) {
            write(pool, printer, run).await?;
            run.changed = false;
            run.spots.retain(|spot| spot.present_until.is_none());
        }
        self.open.retain(|run| run.ended_at.is_none());
        Ok(())
    }

    /// A run whose stop is still to be written is not the unit's run any more: a later report
    /// that it dries starts another.
    fn observe(&mut self, unit: &UnitDrying, positions: Option<&[Position]>, now: DateTime<Utc>) {
        let index = self.unit_run(unit, now);
        match (index, unit.active) {
            (None, Some(true)) => {
                let mut run = Run::start(unit, now);
                run.follow(&unit.positions, positions, now);
                self.open.push(run);
            }
            (Some(index), Some(true)) => self.open[index].carry_on(unit, positions, now),
            (Some(index), Some(false)) => self.open[index].end(now),
            _ => {}
        }
    }

    /// The index of the unit's run going on. Another AMS in the same holder ends the old unit's
    /// run, and the new one is its own.
    fn unit_run(&mut self, unit: &UnitDrying, now: DateTime<Utc>) -> Option<usize> {
        let index = self
            .open
            .iter()
            .position(|run| run.holder == unit.holder && run.ended_at.is_none())?;
        let run = &mut self.open[index];
        if run.is_another_unit(unit) {
            run.end(now);
            return None;
        }
        Some(index)
    }

    /// Checks each run going on that this report says nothing about, such as one whose AMS is no
    /// longer listed, against the positions reported: a spool no longer in its position is gone
    /// from then. A spool back later starts again from when it is seen, so its absence never
    /// counts. Unknown positions end nothing.
    fn reconcile(
        &mut self,
        units: &[UnitDrying],
        positions: Option<&[Position]>,
        now: DateTime<Utc>,
    ) {
        let Some(positions) = positions else {
            return;
        };
        for run in self.open.iter_mut().filter(|run| run.ended_at.is_none()) {
            let unit = units.iter().find(|unit| unit.holder == run.holder);
            if unit.is_some_and(|unit| unit.active.is_some()) {
                continue;
            }
            // Another AMS now holds the holder, such as one that cannot dry: the old unit's run
            // ends, as `observe` ends it for a unit that reports drying.
            let replaced = run.unit_serial.is_some()
                && positions.iter().any(|p| {
                    p.holder == run.holder
                        && p.unit_serial.is_some()
                        && p.unit_serial != run.unit_serial
                });
            if replaced {
                run.end(now);
                continue;
            }
            // The positions the unit dries now when it is listed, else those its spools were in.
            // Only ends spots: a spool is never newly credited from where spools were before.
            let dried: Vec<i32> = match unit {
                Some(unit) => unit.positions.clone(),
                None => run
                    .spots
                    .iter()
                    .filter(|spot| spot.present_until.is_none())
                    .map(|spot| spot.position)
                    .collect(),
            };
            run.close_gone(&dried, positions, now);
        }
    }
}

/// A spot as read with the run it belongs to.
#[derive(sqlx::FromRow)]
struct HeldSpot {
    run_id: Uuid,
    #[sqlx(flatten)]
    spot: Spot,
}

/// The printer's runs an earlier session left going on, with their spools still there.
async fn open_runs(pool: &PgPool, printer: Uuid) -> Result<Vec<Run>, sqlx::Error> {
    let mut runs: Vec<Run> = sqlx::query_as(
        "select id, holder, unit_id, unit_serial, unit_name, started_at, ended_at, \
         temperature_celsius from ams_drying_runs where printer_id = $1 and ended_at is null",
    )
    .bind(printer)
    .fetch_all(pool)
    .await?;
    let ids: Vec<Uuid> = runs.iter().map(|run| run.id).collect();
    let mut spots: Vec<HeldSpot> = sqlx::query_as(
        "select run_id, id, position, present_from, present_until, tag_kind, tag, material, \
         color, temperature_celsius \
         from ams_drying_spots where run_id = any($1) and present_until is null \
         order by run_id, present_from, id",
    )
    .bind(&ids)
    .fetch_all(pool)
    .await?;
    // The query reads only these runs' spots, so each spot goes to its run.
    for run in &mut runs {
        let (its, others): (Vec<_>, Vec<_>) =
            spots.into_iter().partition(|held| held.run_id == run.id);
        run.spots = its.into_iter().map(|held| held.spot).collect();
        spots = others;
    }
    Ok(runs)
}

async fn write(pool: &PgPool, printer: Uuid, run: &Run) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let spots = &run.spots;
    sqlx::query(
        "with saved_run as ( \
             insert into ams_drying_runs (id, printer_id, holder, unit_id, unit_serial, unit_name, \
             started_at, ended_at, temperature_celsius) values ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             on conflict (id) do update set ended_at = excluded.ended_at, \
             temperature_celsius = excluded.temperature_celsius, \
             unit_serial = excluded.unit_serial, updated_at = now() returning id \
         ) \
         insert into ams_drying_spots (id, run_id, position, present_from, present_until, \
         tag_kind, tag, material, color, temperature_celsius) \
         select s.id, r.id, s.position, s.present_from, s.present_until, \
         s.tag_kind, s.tag, s.material, s.color, s.temperature_celsius \
         from saved_run r cross join unnest($10::uuid[], $11::int[], $12::timestamptz[], \
         $13::timestamptz[], $14::text[], $15::text[], $16::text[], $17::text[], $18::int[]) \
         as s(id, position, present_from, present_until, tag_kind, tag, material, color, temperature_celsius) \
         on conflict (id) do update set present_until = excluded.present_until, \
         temperature_celsius = excluded.temperature_celsius",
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
    .bind(spots.iter().map(|s| s.id).collect::<Vec<_>>())
    .bind(spots.iter().map(|s| s.position).collect::<Vec<_>>())
    .bind(spots.iter().map(|s| s.present_from).collect::<Vec<_>>())
    .bind(spots.iter().map(|s| s.present_until).collect::<Vec<_>>())
    .bind(spots.iter().map(|s| s.tag_kind.as_deref()).collect::<Vec<_>>())
    .bind(spots.iter().map(|s| s.tag.as_deref()).collect::<Vec<_>>())
    .bind(spots.iter().map(|s| s.material.as_deref()).collect::<Vec<_>>())
    .bind(spots.iter().map(|s| s.color.as_deref()).collect::<Vec<_>>())
    .bind(spots.iter().map(|s| s.temperature_celsius).collect::<Vec<_>>())
    .execute(&mut *tx)
    .await?;
    // Postgres delivers a notice sent in a transaction only when it commits.
    sqlx::query("select pg_notify($1, $2)")
        .bind(CHANNEL)
        .bind(run.id.to_string())
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

#[cfg(test)]
#[path = "drying_tests.rs"]
mod tests;
