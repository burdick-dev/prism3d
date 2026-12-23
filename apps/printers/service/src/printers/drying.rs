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
//! Visits and their revisions commit with the Machines material feed. A lost
//! report or restarted session does not establish continuous participation.

use sqlx::types::chrono::DateTime;
use sqlx::types::chrono::Utc;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

mod store;

use self::store::{mask_ambiguous, open_runs, write};
use super::materials;
use super::status::Position;
use super::status::PrinterStatus;
use super::status::Slot;
use super::status::UnitDrying;

/// What was in one dried position, and when.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
struct Spot {
    id: Uuid,
    position: i32,
    present_from: DateTime<Utc>,
    present_until: Option<DateTime<Utc>>,
    last_confirmed_at: Option<DateTime<Utc>>,
    uncertain: bool,
    material_revision: i64,
    #[sqlx(skip)]
    dirty: bool,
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
            last_confirmed_at: Some(now),
            uncertain: false,
            material_revision: 0,
            dirty: true,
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
            (Some(tag), Some(now)) => {
                tag.eq_ignore_ascii_case(&now.value)
                    && self.tag_kind.as_deref() == Some(now.kind.as_str())
            }
            (None, None) => self.material == slot.material && self.color == slot.color,
            _ => false,
        }
    }

    fn close(&mut self, now: Option<DateTime<Utc>>, target: Option<i32>) {
        self.present_until = Some(
            now.filter(|at| *at >= self.present_from)
                .unwrap_or_else(|| self.last_confirmed_at.unwrap_or(self.present_from)),
        );
        self.uncertain = now.is_none_or(|at| at < self.present_from);
        self.temperature_celsius = target;
        self.dirty = true;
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
            let report = positions
                .iter()
                .find(|p| p.holder == self.holder && p.position == spot.position);
            match report {
                Some(p)
                    if !p.slot.unreported
                        && p.slot.loaded
                        && dried.contains(&spot.position)
                        && spot.holds(&p.slot) =>
                {
                    spot.last_confirmed_at = Some(spot.last_confirmed_at.unwrap_or(now).max(now));
                }
                Some(p) if !p.slot.unreported => spot.close(Some(now), self.temperature_celsius),
                _ => spot.close(None, self.temperature_celsius),
            }
            self.changed = true;
        }
    }

    /// Takes what a report that the unit still dries says: the serial it names, the spools in its
    /// positions, and the temperature it is set to.
    fn carry_on(&mut self, unit: &UnitDrying, positions: Option<&[Position]>, now: DateTime<Utc>) {
        // A spool gone by this report ends at the temperature it dried at.
        self.follow(&unit.positions, positions, now);
        if unit.temperature.is_some() && unit.temperature != self.temperature_celsius {
            self.temperature_celsius = unit.temperature;
            self.changed = true;
            for spot in self.spots.iter_mut().filter(|s| s.present_until.is_none()) {
                spot.dirty = true;
            }
        }
    }

    fn interrupt(&mut self) {
        for spot in self.spots.iter_mut().filter(|s| s.present_until.is_none()) {
            spot.close(None, self.temperature_celsius);
            self.changed = true;
        }
    }

    fn end(&mut self, now: DateTime<Utc>, observed: bool) {
        self.ended_at = Some(now.max(self.started_at));
        if observed {
            for spot in self.spots.iter_mut().filter(|s| s.present_until.is_none()) {
                spot.close(Some(now), self.temperature_celsius);
            }
        } else {
            self.interrupt();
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
        .filter(|slot| slot.loaded && !slot.unreported)
}

/// One printer's runs going on.
#[derive(Default)]
pub(super) struct Drying {
    /// Whether the runs an earlier session left open have been read back.
    read: bool,
    open: Vec<Run>,
}

impl Drying {
    pub(super) fn interrupt(&mut self) {
        self.open.iter_mut().for_each(Run::interrupt);
    }

    #[cfg(test)]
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

    #[cfg(test)]
    async fn record(
        &mut self,
        pool: &PgPool,
        printer: Uuid,
        update: &PrinterStatus,
    ) -> Result<bool, sqlx::Error> {
        self.record_at(pool, printer, update, Utc::now(), true)
            .await
    }

    pub(super) async fn record_at(
        &mut self,
        pool: &PgPool,
        printer: Uuid,
        update: &PrinterStatus,
        now: DateTime<Utc>,
        positions_committed: bool,
    ) -> sqlx::Result<bool> {
        let readings = update
            .readings
            .as_ref()
            .filter(|_| update.state != "unavailable");
        if self.read && self.open.is_empty() && readings.is_none_or(|r| r.drying.is_empty()) {
            return Ok(false);
        }
        let mut tx = pool.begin().await?;
        materials::lock_stream(&mut tx).await?;
        // Stage state until commit. A rolled-back visit must not advance the
        // session's notion of what was published.
        if !self.read {
            self.open = open_runs(&mut tx, printer).await?;
            self.interrupt();
            self.read = true;
        }
        if let Some(readings) = readings {
            let mut positions = readings.positions.clone().filter(|_| positions_committed);
            if let Some(positions) = &mut positions {
                mask_ambiguous(&mut tx, printer, positions).await?;
            }
            self.follow_report(&readings.drying, positions.as_deref(), now);
        } else {
            self.interrupt();
        }
        // Keep unsaved device observations (such as an intervening stop)
        // for retry, without retaining any revisions from a rolled-back tx.
        let mut committed = self.open.clone();
        let mut changed = false;
        for run in committed.iter_mut().filter(|run| run.changed) {
            changed |= write(&mut tx, printer, run).await?;
            run.changed = false;
            run.spots.retain(|spot| spot.present_until.is_none());
        }
        tx.commit().await?;
        committed.retain(|run| run.ended_at.is_none());
        self.open = committed;
        Ok(changed)
    }

    fn follow_report(
        &mut self,
        units: &[UnitDrying],
        positions: Option<&[Position]>,
        now: DateTime<Utc>,
    ) {
        if positions.is_none() {
            self.interrupt();
        }
        for unit in units {
            self.observe(unit, positions, now);
        }
        self.reconcile(units, positions, now);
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
            (Some(index), Some(false)) => self.open[index].end(now, true),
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
        if run.unit_serial != unit.unit_serial {
            run.end(now, false);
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
                run.end(now, false);
                continue;
            }
            // Position data alone cannot show that the unit is still drying.
            run.interrupt();
        }
    }
}

pub(super) async fn retire(db: &mut PgConnection, printer: Uuid) -> sqlx::Result<()> {
    for mut run in open_runs(db, printer).await? {
        run.end(Utc::now(), false);
        write(db, printer, &mut run).await?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "drying_tests.rs"]
mod tests;
