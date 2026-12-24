//! Record Machines' observed participation; an interrupted interval is not completion.

use crate::database::{Stored, clock, query_tx};
use chrono::{DateTime, Utc};
use prism3d_contracts::{
    filament::drying_v1::{Participation, ParticipationEnd},
    machines::materials_v1::{AmsDryingInterval, FeedId},
};
use rust_decimal::Decimal;
use sea_query::{Expr, ExprTrait, Func, OnConflict, Query};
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
    ams_revision: Stored<Option<Decimal>>,
    ams_evidence: Option<Value>,
}

pub(crate) async fn apply(
    tx: &mut Change<'_>,
    source: FeedId,
    fact: &AmsDryingInterval,
) -> Result<(), CatchUpError> {
    let old: Option<Existing> = query_tx!(
        tx,
        Query::select()
            .columns(["id", "ams_source", "ams_revision", "ams_evidence"])
            .from("drying_entries")
            .and_where(Expr::col("ams_spot_id").eq(Uuid::from(fact.id))),
        query_as_with,
        fetch_optional
    )?;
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
        query_tx!(
            tx,
            Query::insert()
                .into_table("drying_entry_spools")
                .columns(["drying_entry_id", "spool_id"])
                .select_from(
                    Query::select()
                        .expr(Expr::val(id))
                        .column("id")
                        .from("spools")
                        .and_where(Expr::col("id").eq(spool))
                        .take(),
                )
                .expect("the entry and spool selections match the link columns"),
            query_with,
            execute
        )?;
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
        match old.ams_revision.0.map(|saved| self.revision.cmp(&saved)) {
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
        const REVISED: [&str; 9] = [
            "temperature_celsius",
            "duration_seconds",
            "ams_unit_name",
            "ams_source",
            "ams_run",
            "ams_revision",
            "ams_ended_at",
            "ams_uncertain_after",
            "ams_evidence",
        ];
        let clock = clock(tx.engine());
        query_tx!(
            tx,
            Query::insert()
                .into_table("drying_entries")
                .columns([
                    "id",
                    "place_id",
                    "place_kind",
                    "started_at",
                    "temperature_celsius",
                    "duration_seconds",
                    "ams_spot_id",
                    "ams_unit_name",
                    "ams_source",
                    "ams_run",
                    "ams_revision",
                    "ams_ended_at",
                    "ams_uncertain_after",
                    "ams_evidence",
                ])
                .values_panic([
                    id.into(),
                    place.into(),
                    "ams".into(),
                    self.fact.present_from.into(),
                    self.set_point.into(),
                    self.duration.into(),
                    Uuid::from(self.fact.id).into(),
                    self.fact.unit_name.as_str().into(),
                    self.source.into(),
                    Uuid::from(self.fact.run).into(),
                    self.revision.into(),
                    self.ended.into(),
                    self.interrupted.into(),
                    self.payload.into(),
                ])
                .on_conflict(
                    OnConflict::column("id")
                        .update_columns(REVISED)
                        .value(
                            "place_id",
                            Func::coalesce([
                                Expr::col(("drying_entries", "place_id")),
                                Expr::col(("excluded", "place_id")),
                            ]),
                        )
                        .value("updated_at", clock)
                        .to_owned(),
                ),
            query_with,
            execute
        )?;
        Ok(())
    }
}

fn seconds(started: DateTime<Utc>, ended: DateTime<Utc>) -> i64 {
    let micros = (ended - started).num_microseconds().unwrap_or(i64::MAX);
    std::cmp::max(micros.saturating_add(999_999) / 1_000_000, 1)
}
