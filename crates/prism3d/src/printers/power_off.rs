//! What a fresh printer reply can establish before manual power-off.

use std::time::Duration;

use sqlx::PgConnection;
use tokio::time::Instant;

use super::status::Readings;
use super::store::{self, Connection};

// Turning off the plug stops the hotend fans. This conservative cutoff is a
// prerequisite, not a guarantee that the bed, dryer, or other equipment is safe.
const NOZZLE_POWER_OFF_LIMIT_C: f64 = 50.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    Unavailable,
    Busy,
    Heating,
}

/// An idle reply from a specific printer connection, usable for one immediate manual command.
pub(crate) struct Proof {
    printer: Connection,
    checked: Instant,
}

impl Proof {
    pub(super) fn new(printer: Connection, checked: Instant) -> Self {
        Self { printer, checked }
    }

    pub(crate) fn is_fresh(&self) -> bool {
        self.checked.elapsed() < Duration::from_secs(2)
    }

    pub(crate) async fn lock_current(&self, tx: &mut PgConnection) -> sqlx::Result<bool> {
        store::power_off::lock_current(tx, &self.printer).await
    }
}

pub(super) fn check(job_state: Option<&str>, readings: &Readings) -> Result<(), Refusal> {
    match job_state {
        Some("standby" | "complete" | "cancelled") => {}
        Some("printing" | "paused" | "preparing" | "busy" | "error") => return Err(Refusal::Busy),
        _ => return Err(Refusal::Unavailable),
    }
    if readings.details.preparing.is_some() {
        return Err(Refusal::Busy);
    }
    let heating = readings
        .toolheads
        .iter()
        .map(|toolhead| toolhead.target)
        .chain([readings.bed_target, readings.chamber_target])
        .flatten()
        .any(|target| target > 0.0);
    let mut temperatures = readings.toolheads.iter().map(|head| head.temperature);
    let hot = temperatures
        .clone()
        .flatten()
        .any(|temp| temp >= NOZZLE_POWER_OFF_LIMIT_C)
        || readings
            .details
            .motion
            .as_ref()
            .is_some_and(|motion| motion.can_extrude);
    if heating || hot {
        return Err(Refusal::Heating);
    }
    if readings.toolheads.is_empty()
        || !temperatures.all(|temperature| temperature.is_some_and(f64::is_finite))
    {
        return Err(Refusal::Unavailable);
    }
    Ok(())
}
