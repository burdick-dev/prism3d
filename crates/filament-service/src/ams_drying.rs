//! Drying entries from what an AMS reports (#12). The printer service records each drying run an
//! AMS reports in `ams_drying_runs`, with what was in each dried position and when in
//! `ams_drying_spots`; this service turns each of those spots into a drying entry, the same kind a
//! person types, in the AMS's place.
//!
//! Each spot is its own entry, on one spool: it starts when the spool was first seen there and
//! lasts until it was gone or the run ended. A spool there all along has the whole run, and one
//! taken out or put in mid-run only its part, so each spool's page reads one run with its own time
//! and no spool needs a length of its own inside a shared entry. While the run goes on the entry
//! has no length, and it gets one when the AMS reports the run ended. A person cannot edit it.
//!
//! The spool is the one with the RFID tag the printer read there, else the one this service has
//! in that position when it first sees the spot, as for what a print used. The entry keeps that
//! spool, or none when there was none of yours, so a spool put there later is not credited.
//!
//! Applied with the printer moves: on the printer service's notice, every 30 seconds, at start,
//! and before a spool is read.

use chrono::DateTime;
use chrono::Utc;
use serde::Serialize;
use sqlx::PgPool;
use sqlx::Postgres;
use sqlx::Transaction;
use sqlx::types::Json;
use uuid::Uuid;

use crate::print_usage;
use crate::printer_moves::report_place;

/// The channel the printer service notifies after it writes a drying run.
pub const CHANNEL: &str = "ams_drying";

/// One spot of a run, with its entry when it has one.
#[derive(Debug, sqlx::FromRow)]
struct Spot {
    spot_id: Uuid,
    position: i32,
    present_from: DateTime<Utc>,
    present_until: Option<DateTime<Utc>>,
    tag_kind: Option<String>,
    tag: Option<String>,
    temperature_celsius: Option<i32>,
    /// The AMS's place; `None` when it is not a place, such as once its printer is gone.
    place_id: Option<Uuid>,
    entry_id: Option<Uuid>,
}

/// Records an entry for each spot that has none, and ends or updates each entry whose spot
/// changed since. An entry recorded before its AMS was a place, such as when the printer service
/// recorded the run but not yet the AMS's positions, gets the place once there is one; its spool
/// stays the one found when it was recorded. Answers how many entries changed.
pub async fn apply(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    // One apply at a time, so a spot never gets two entries.
    sqlx::query("select pg_advisory_xact_lock(hashtext('filament: ams drying'))")
        .execute(&mut *tx)
        .await?;
    let spots: Vec<Spot> = sqlx::query_as(concat!(
        "select s.id as spot_id, s.position, s.present_from, s.present_until, s.tag_kind, s.tag, \
         case when s.present_until is null then pp.temperature_celsius else s.temperature_celsius end as temperature_celsius, \
         p.id as place_id, e.id as entry_id \
         from ams_drying_spots s join ams_drying_runs pp on pp.id = s.run_id left ",
        report_place!(),
        " left join drying_entries e on e.ams_spot_id = s.id \
         where e.id is null or (e.place_id is null and p.id is not null) \
           or (e.duration_seconds is null and (s.present_until is not null \
             or e.temperature_celsius is distinct from \
               case when s.present_until is null then pp.temperature_celsius else s.temperature_celsius end)) \
         order by s.present_from, s.position",
    ))
    .fetch_all(&mut *tx)
    .await?;
    let entries = prepare_entries(&mut tx, spots).await?;
    write_entries(&mut tx, &entries).await?;
    tx.commit().await?;
    Ok(u64::try_from(entries.len()).unwrap_or(u64::MAX))
}

/// The entry's length so far: none while the spool is still there, else at least a second.
fn seconds(spot: &Spot) -> Option<i64> {
    let until = spot.present_until?;
    let micros = (until - spot.present_from)
        .num_microseconds()
        .unwrap_or(i64::MAX);
    Some((micros.saturating_add(999_999) / 1_000_000).max(1))
}

#[derive(Serialize)]
struct EntryWrite {
    entry_id: Option<Uuid>,
    spot_id: Uuid,
    spool_id: Option<Uuid>,
    place_id: Option<Uuid>,
    started_at: DateTime<Utc>,
    temperature_celsius: Option<i32>,
    duration_seconds: Option<i64>,
}

/// Finds and locks the spool for each new spot in report order. Existing entries keep their spool.
async fn prepare_entries(
    tx: &mut Transaction<'_, Postgres>,
    spots: Vec<Spot>,
) -> Result<Vec<EntryWrite>, sqlx::Error> {
    let mut entries = Vec::with_capacity(spots.len());
    for spot in spots {
        let spool = if spot.entry_id.is_none() {
            let tagged =
                print_usage::tagged(tx, spot.tag_kind.as_deref(), spot.tag.as_deref()).await?;
            match tagged {
                Some(spool) => Some(spool),
                None => print_usage::in_spot(tx, spot.place_id, Some("ams"), spot.position).await?,
            }
        } else {
            None
        };
        entries.push(EntryWrite {
            entry_id: spot.entry_id,
            spot_id: spot.spot_id,
            spool_id: spool.map(|spool| spool.id),
            place_id: spot.place_id,
            started_at: spot.present_from,
            temperature_celsius: spot.temperature_celsius,
            duration_seconds: seconds(&spot),
        });
    }
    Ok(entries)
}

async fn write_entries(
    tx: &mut Transaction<'_, Postgres>,
    entries: &[EntryWrite],
) -> Result<(), sqlx::Error> {
    if entries.is_empty() {
        return Ok(());
    }
    sqlx::query(
        // An entry that has ended keeps its temperature and length; only its place is filled in.
        "with changes as ( \
             select * from jsonb_to_recordset($1) as c(entry_id uuid, spot_id uuid, spool_id uuid, \
                 place_id uuid, started_at timestamptz, temperature_celsius int, duration_seconds bigint) \
         ), updated as ( \
             update drying_entries e set \
                 temperature_celsius = case when e.duration_seconds is null then c.temperature_celsius \
                     else e.temperature_celsius end, \
                 duration_seconds = coalesce(e.duration_seconds, c.duration_seconds), \
                 place_id = coalesce(e.place_id, c.place_id), updated_at = clock_timestamp() \
             from changes c where e.id = c.entry_id \
         ), added as ( \
             insert into drying_entries (id, place_id, place_kind, started_at, temperature_celsius, \
                 duration_seconds, ams_spot_id) \
             select gen_random_uuid(), place_id, 'ams', started_at, temperature_celsius, \
                 duration_seconds, spot_id from changes where entry_id is null \
             returning id, ams_spot_id \
         ) \
         insert into drying_entry_spools (drying_entry_id, spool_id) \
         select a.id, c.spool_id from added a join changes c on c.spot_id = a.ams_spot_id \
         where c.spool_id is not null",
    )
    .bind(Json(entries))
    .execute(&mut **tx)
    .await?;
    Ok(())
}
