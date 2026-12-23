//! Record Machines' observed participation; an interrupted interval is not completion.

use chrono::{DateTime, Utc};
use prism3d_contracts::{
    filament::drying_v1::{Participation, ParticipationEnd},
    machines::materials_v1::{AmsDryingInterval, FeedId},
};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    history::Change,
    machines::{CatchUpError, SpotEvidence},
    printer_places,
};

#[derive(sqlx::FromRow)]
struct Existing {
    id: Uuid,
    ams_source: Option<Uuid>,
    ams_revision: Option<Decimal>,
    ams_evidence: Option<Value>,
}

pub(crate) async fn apply(
    tx: &mut Change<'_>,
    source: FeedId,
    fact: &AmsDryingInterval,
) -> Result<(), CatchUpError> {
    let old: Option<Existing> = sqlx::query_as(
        "select id, ams_source, ams_revision, ams_evidence from drying_entries where ams_spot_id = $1",
    )
    .bind(Uuid::from(fact.id)).fetch_optional(&mut **tx).await?;
    let input = EntryEvidence::new(source, fact)?;
    if let Some(old) = &old
        && !input.revises(old)?
    {
        return Ok(());
    }
    let (place, evidence) = SpotEvidence {
        machine: fact.machine,
        position: &fact.position,
        at: fact.present_from,
        tag: fact.tag.as_ref(),
    }
    .resolve(tx, false)
    .await?;
    let id = old.as_ref().map_or_else(Uuid::new_v4, |row| row.id);
    input.save(tx, id, place).await?;
    if let (None, Some(spool)) = (old, evidence.spool()) {
        sqlx::query(
            "insert into drying_entry_spools (drying_entry_id, spool_id)
             select $1, id from spools where id = $2",
        )
        .bind(id)
        .bind(spool)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

struct EntryEvidence<'a> {
    source: Uuid,
    fact: &'a AmsDryingInterval,
    revision: Decimal,
    duration: Option<i64>,
    ended: Option<DateTime<Utc>>,
    interrupted: Option<DateTime<Utc>>,
    set_point: Option<i32>,
    payload: Value,
}

impl<'a> EntryEvidence<'a> {
    fn new(source: FeedId, fact: &'a AmsDryingInterval) -> Result<Self, CatchUpError> {
        let participation =
            Participation::from_ams(fact).map_err(crate::machines::invalid_evidence)?;
        let (duration, ended, interrupted) = match participation.end {
            ParticipationEnd::Ongoing => (None, None, None),
            ParticipationEnd::CompletedAt(at) => {
                (Some(seconds(fact.present_from, at)), Some(at), None)
            }
            ParticipationEnd::InterruptedAfter(at) => (None, None, Some(at)),
        };
        let set_point = fact
            .target_celsius
            .map(u32::from)
            .map(printer_places::number)
            .transpose()?;
        let payload = json!({
            "subject": {
                "machine": Uuid::from(fact.machine),
                "holder": fact.position.holder.as_ref(),
                "serial": fact.position.unit_serial.as_ref().map(AsRef::as_ref),
                "position": fact.position.slot.get(),
                "tag": fact.tag.as_ref().map(|tag| (&tag.kind, &tag.value)),
                "started_at": fact.present_from,
                "run": Uuid::from(fact.run)
            },
            "unit_name": fact.unit_name,
            "ended_at": ended,
            "uncertain_after": interrupted,
            "target": set_point,
        });
        Ok(Self {
            source: source.into(),
            fact,
            revision: fact.revision.get().into(),
            duration,
            ended,
            interrupted,
            set_point,
            payload,
        })
    }

    fn revises(&self, old: &Existing) -> Result<bool, CatchUpError> {
        use std::cmp::Ordering;

        if old.ams_source.is_some_and(|saved| saved != self.source)
            || old
                .ams_evidence
                .as_ref()
                .and_then(|saved| saved.get("subject"))
                .is_some_and(|subject| Some(subject) != self.payload.get("subject"))
        {
            return Err(CatchUpError::Conflict);
        }
        match old.ams_revision.map(|saved| self.revision.cmp(&saved)) {
            None | Some(Ordering::Greater) => Ok(true),
            Some(Ordering::Less) => Ok(false),
            Some(Ordering::Equal) if old.ams_evidence.as_ref() == Some(&self.payload) => Ok(false),
            Some(Ordering::Equal) => Err(CatchUpError::Conflict),
        }
    }

    async fn save(
        self,
        tx: &mut Change<'_>,
        id: Uuid,
        place: Option<Uuid>,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
        "insert into drying_entries (id, place_id, place_kind, started_at, temperature_celsius,
             duration_seconds, ams_spot_id, ams_unit_name, ams_source, ams_run, ams_revision,
             ams_ended_at, ams_uncertain_after, ams_evidence)
         values ($1, $2, 'ams', $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
         on conflict (id) do update set place_id = coalesce(drying_entries.place_id, excluded.place_id),
             temperature_celsius = excluded.temperature_celsius, duration_seconds = excluded.duration_seconds,
             ams_unit_name = excluded.ams_unit_name, ams_source = excluded.ams_source,
             ams_run = excluded.ams_run, ams_revision = excluded.ams_revision,
             ams_ended_at = excluded.ams_ended_at, ams_uncertain_after = excluded.ams_uncertain_after,
             ams_evidence = excluded.ams_evidence,
             updated_at = clock_timestamp()",
    )
        .bind(id).bind(place).bind(self.fact.present_from).bind(self.set_point).bind(self.duration)
        .bind(Uuid::from(self.fact.id)).bind(&self.fact.unit_name).bind(self.source).bind(Uuid::from(self.fact.run))
        .bind(self.revision).bind(self.ended).bind(self.interrupted).bind(self.payload)
        .execute(&mut **tx).await?;
        Ok(())
    }
}

fn seconds(started: DateTime<Utc>, ended: DateTime<Utc>) -> i64 {
    let micros = (ended - started).num_microseconds().unwrap_or(i64::MAX);
    (micros.saturating_add(999_999) / 1_000_000).max(1)
}
