//! Retain occupancy transitions and their exact timestamps independently of
//! display refreshes (notes, model text and percent).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

use crate::printers::usage::OccupancyStamps;

use super::feed::{Fact, Location, Presence, append};
use super::positions::{SlotRow, slot_rows};

pub(in crate::printers) async fn record_occupancy(
    db: &mut PgConnection,
    before: &[SlotRow],
    observed_at: DateTime<Utc>,
) -> sqlx::Result<bool> {
    let after = slot_rows(db, None).await?;
    publish_occupancy(db, before, after, observed_at).await
}

pub(in crate::printers) async fn publish_occupancy(
    db: &mut PgConnection,
    before: &[SlotRow],
    after: Vec<SlotRow>,
    observed_at: DateTime<Utc>,
) -> sqlx::Result<bool> {
    // The cursor's JSON fact and PostgreSQL's timestamp column are distinct
    // encodings; keep the equality stamp at the store's precision.
    let observed_at = DateTime::from_timestamp_micros(observed_at.timestamp_micros())
        .ok_or_else(|| sqlx::Error::protocol("invalid occupancy timestamp"))?;
    let (facts, keys) = occupancy_changes(before, &after, observed_at);
    if facts.is_empty() {
        return Ok(false);
    }
    stamp(db, &keys, observed_at).await?;
    append(db, facts).await?;
    Ok(true)
}

type SlotKey<'a> = (Uuid, &'a str, i32);

fn occupancy_changes<'a>(
    before: &[SlotRow],
    after: &'a [SlotRow],
    observed_at: DateTime<Utc>,
) -> (Vec<Fact>, Vec<SlotKey<'a>>) {
    let before: BTreeMap<_, _> = before.iter().map(|slot| (slot.key(), slot)).collect();
    let mut withdrawals = Vec::new();
    let mut tagged = Vec::new();
    let mut keys = Vec::new();
    for new in after {
        let previous = before.get(&new.key()).copied();
        if let Some(old) = previous.filter(|old| old.attached && old.location() != new.location()) {
            withdrawals.push(occupancy(old.location(), observed_at, Presence::Detached));
        }
        let presence = new.presence();
        if !is_new_evidence(previous, new, &presence) {
            continue;
        }
        keys.push(new.key());
        let pending = if matches!(presence, Presence::Loaded(Some(_))) {
            &mut tagged
        } else {
            &mut withdrawals
        };
        pending.push(occupancy(new.location(), observed_at, presence));
    }
    // Withdraw ambiguous or superseded evidence before offering positive tags.
    withdrawals.extend(tagged);
    (withdrawals, keys)
}

fn is_new_evidence(previous: Option<&SlotRow>, current: &SlotRow, presence: &Presence) -> bool {
    // Do not manufacture history from an unrefreshed legacy row.
    (current.occupancy_recorded || !current.attached)
        && previous.is_none_or(|old| !old.same_evidence(current, presence))
}

async fn stamp(
    db: &mut PgConnection,
    keys: &[SlotKey<'_>],
    observed_at: DateTime<Utc>,
) -> sqlx::Result<()> {
    sqlx::query(
        "update printer_positions p set occupancy_at = $4
         from unnest($1::uuid[], $2::text[], $3::int[]) as saved(printer, holder, slot)
         where (p.printer_id, p.holder, p.position) = (saved.printer, saved.holder, saved.slot)",
    )
    .bind(keys.iter().map(|key| key.0).collect::<Vec<_>>())
    .bind(keys.iter().map(|key| key.1).collect::<Vec<_>>())
    .bind(keys.iter().map(|key| key.2).collect::<Vec<_>>())
    .bind(observed_at)
    .execute(db)
    .await?;
    Ok(())
}

/// Only for the session that just accepted the report. A new observation in
/// the same unchanged position inherits the exact existing occupancy fact
/// time, not the time of a percentage-only update or an arbitrary current
/// slot lookup from a past job.
pub(in crate::printers) async fn accepted_stamps<'a>(
    db: impl PgExecutor<'a>,
    printer: Uuid,
) -> sqlx::Result<OccupancyStamps> {
    let rows: Vec<(String, Option<String>, i32, DateTime<Utc>)> = sqlx::query_as(
        "select holder, unit_serial, position, occupancy_at from printer_positions
         where printer_id = $1 and attached and loaded and occupancy_at is not null
         and not (unreported or report_lost or ambiguous_holder or ambiguous_tag)
         and note is distinct from 'may_be_on_external_holder'",
    )
    .bind(printer)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(holder, serial, slot, at)| ((holder, serial, slot), at))
        .collect())
}

fn occupancy(location: Location, observed_at: DateTime<Utc>, presence: Presence) -> Fact {
    Fact::Occupancy {
        id: Uuid::new_v4(),
        location,
        observed_at,
        presence,
    }
}
