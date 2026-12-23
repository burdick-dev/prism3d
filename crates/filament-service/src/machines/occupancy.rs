use chrono::{DateTime, Utc};
use prism3d_contracts::machines::{
    MachineId, Position, ReportedTag,
    materials_v1::{FeedId, Occupancy, OccupancyRevision},
};
use rust_decimal::Decimal;
use uuid::Uuid;

use super::CatchUpError;
use crate::{history::Change, printer_moves, printer_places};

/// Only retained local or source evidence can identify a historical occupant.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Evidence {
    Assigned(Uuid),
    MissingOccupancy,
    Ambiguous,
    MissingSpool,
}

impl Evidence {
    pub(crate) fn spool(self) -> Option<Uuid> {
        match self {
            Self::Assigned(spool) => Some(spool),
            _ => None,
        }
    }

    pub(crate) fn gap(self) -> Option<&'static str> {
        match self {
            Self::Assigned(_) => None,
            Self::MissingOccupancy => Some("occupancy"),
            Self::Ambiguous => Some("ambiguous"),
            Self::MissingSpool => Some("spool"),
        }
    }
}

#[derive(sqlx::FromRow, PartialEq)]
struct Recorded {
    revision: Decimal,
    machine: Uuid,
    holder: String,
    serial: Option<String>,
    position: i32,
    observed_at: DateTime<Utc>,
    state: String,
    tag_kind: Option<String>,
    tag: Option<String>,
}

impl Recorded {
    fn new(fact: &OccupancyRevision) -> Result<Self, sqlx::Error> {
        let (state, tag) = match &fact.state {
            Occupancy::Detached => ("detached", None),
            Occupancy::Unreported => ("unreported", None),
            Occupancy::Empty => ("empty", None),
            Occupancy::Loaded { tag } => ("loaded", tag.as_ref()),
        };
        Ok(Self {
            revision: fact.revision.get().into(),
            machine: fact.machine.into(),
            holder: fact.position.holder.as_ref().to_owned(),
            serial: fact
                .position
                .unit_serial
                .as_ref()
                .map(|serial| serial.as_ref().to_owned()),
            position: printer_places::number(fact.position.slot.get())?,
            observed_at: fact.observed_at,
            state: state.to_owned(),
            tag_kind: tag.map(|tag| tag.kind.clone()),
            tag: tag.map(|tag| normalized(&tag.value)),
        })
    }

    fn same_subject(&self, other: &Self) -> bool {
        self.machine == other.machine
            && self.holder == other.holder
            && self.serial == other.serial
            && self.position == other.position
            && self.tag_kind == other.tag_kind
            && self.tag == other.tag
            && self.state == other.state
            && self.observed_at == other.observed_at
    }
}

pub(super) async fn apply(
    tx: &mut Change<'_>,
    source: FeedId,
    fact: &OccupancyRevision,
) -> Result<(), CatchUpError> {
    let next = Recorded::new(fact)?;
    let key = (Uuid::from(source), Uuid::from(fact.id));
    let old: Option<Recorded> = sqlx::query_as(
        "select revision, machine, holder, serial, position, observed_at, state, tag_kind, tag
         from filament_occupancy_evidence where (source, fact) = ($1, $2)",
    )
    .bind(key.0)
    .bind(key.1)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(old) = old {
        if !next.same_subject(&old) {
            return Err(CatchUpError::Conflict);
        }
        if next.revision <= old.revision {
            return Ok(());
        }
        sqlx::query(
            "update filament_occupancy_evidence set revision = $3 where (source, fact) = ($1, $2)",
        )
        .bind(key.0)
        .bind(key.1)
        .bind(next.revision)
        .execute(&mut **tx)
        .await?;
        return Ok(());
    }
    let active = active_place(&mut **tx, fact.machine, &fact.position).await?;
    let place = match active {
        Some(place) => Some(place),
        None => historical_place(tx, &next).await?,
    };
    let evidence = if next.state == "loaded" {
        occupant(tx, &next, place).await?
    } else {
        Evidence::MissingOccupancy
    };
    store(tx, key, &next, place, evidence).await?;
    queue_reconciliation(tx, &next).await?;
    if let Some(place) = active.filter(|_| matches!(next.state.as_str(), "loaded" | "empty")) {
        printer_moves::apply(tx, place, fact, matches!(evidence, Evidence::Ambiguous)).await?;
    }
    Ok(())
}

pub(crate) async fn active_place(
    db: impl sqlx::PgExecutor<'_>,
    machine: MachineId,
    position: &Position,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "select place_id from filament_slot_display
         where printer_id = $1 and holder = $2 and unit_serial is not distinct from $3 and position = $4",
    )
    .bind(Uuid::from(machine))
    .bind(position.holder.as_ref())
    .bind(position.unit_serial.as_ref().map(AsRef::as_ref))
    .bind(printer_places::number(position.slot.get())?)
    .fetch_optional(db)
    .await
}

async fn historical_place(
    tx: &mut Change<'_>,
    next: &Recorded,
) -> Result<Option<Uuid>, sqlx::Error> {
    // Only a serial independently identifies the same AMS when the original mount is gone.
    sqlx::query_scalar("select id from places where kind = 'ams' and unit_serial = $1")
        .bind(&next.serial)
        .fetch_optional(&mut **tx)
        .await
}

async fn occupant(
    tx: &mut Change<'_>,
    next: &Recorded,
    place: Option<Uuid>,
) -> Result<Evidence, sqlx::Error> {
    let candidates: Vec<Uuid> = match (&next.tag_kind, &next.tag) {
        (Some(kind), Some(tag)) if !tag.is_empty() => {
            sqlx::query_scalar(
                "select distinct spool_id from spool_tags where kind = $1 and value = $2
                 and created_at <= $3 and (released_at is null or released_at > $3) limit 2",
            )
            .bind(kind)
            .bind(tag)
            .bind(next.observed_at)
            .fetch_all(&mut **tx)
            .await?
        }
        _ => return local_occupant(tx, next, place).await,
    };
    Ok(unique(candidates))
}

async fn local_occupant(
    tx: &mut Change<'_>,
    next: &Recorded,
    place: Option<Uuid>,
) -> Result<Evidence, sqlx::Error> {
    let Some(place) = place else {
        return Ok(Evidence::MissingOccupancy);
    };
    let candidates = sqlx::query_scalar(
        "select distinct v.spool_id from filament_placement_visits v join places p on p.id = v.place_id
         where v.place_id = $1 and v.position is not distinct from case when p.kind = 'ams' then $2 end
         and v.entered_at <= $3 and (v.left_at is null or v.left_at > $3) limit 2",
    )
    .bind(place).bind(next.position).bind(next.observed_at).fetch_all(&mut **tx).await?;
    Ok(unique(candidates))
}

fn unique(candidates: Vec<Uuid>) -> Evidence {
    match candidates.as_slice() {
        [spool] => Evidence::Assigned(*spool),
        [] => Evidence::MissingSpool,
        _ => Evidence::Ambiguous,
    }
}

async fn store(
    tx: &mut Change<'_>,
    key: (Uuid, Uuid),
    record: &Recorded,
    place: Option<Uuid>,
    evidence: Evidence,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into filament_occupancy_evidence
         (source, fact, revision, machine, holder, serial, position, observed_at,
          state, tag_kind, tag, place_id, spool_id, unassigned)
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)",
    )
    .bind(key.0)
    .bind(key.1)
    .bind(record.revision)
    .bind(record.machine)
    .bind(&record.holder)
    .bind(&record.serial)
    .bind(record.position)
    .bind(record.observed_at)
    .bind(&record.state)
    .bind(&record.tag_kind)
    .bind(&record.tag)
    .bind(place)
    .bind(evidence.spool())
    .bind(evidence.gap())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(crate) struct SpotEvidence<'a> {
    pub machine: MachineId,
    pub position: &'a Position,
    pub at: DateTime<Utc>,
    pub tag: Option<&'a ReportedTag>,
}

#[derive(sqlx::FromRow)]
struct Observed {
    serial: Option<String>,
    state: String,
    tag_kind: Option<String>,
    tag: Option<String>,
    observed_at: DateTime<Utc>,
    place_id: Option<Uuid>,
    spool_id: Option<Uuid>,
    unassigned: Option<String>,
}

impl SpotEvidence<'_> {
    pub(crate) async fn resolve(
        self,
        tx: &mut Change<'_>,
        exact: bool,
    ) -> Result<(Option<Uuid>, Evidence), sqlx::Error> {
        let position = printer_places::number(self.position.slot.get())?;
        let rows: Vec<Observed> = sqlx::query_as(
            "select state, serial, tag_kind, tag, observed_at, place_id, spool_id, unassigned
             from filament_occupancy_evidence where (machine, holder, position) = ($1, $2, $3)
               and observed_at <= $4 and (not $5 or observed_at = $4)
             order by observed_at desc fetch first 1 row with ties",
        )
        .bind(Uuid::from(self.machine))
        .bind(self.position.holder.as_ref())
        .bind(position)
        .bind(self.at)
        .bind(exact)
        .fetch_all(&mut **tx)
        .await?;
        let evidence = match rows.as_slice() {
            [row] if row.state == "loaded" && row.matches_tag(self.tag) => row,
            [] | [_] => return Ok((None, Evidence::MissingOccupancy)),
            _ => return Ok((None, Evidence::Ambiguous)),
        };
        if evidence.serial.as_deref() != self.position.unit_serial.as_ref().map(AsRef::as_ref) {
            return Ok((None, Evidence::MissingOccupancy));
        }
        if self.duplicate_tag(tx, evidence.observed_at).await? {
            return Ok((evidence.place_id, Evidence::Ambiguous));
        }
        Ok((evidence.place_id, evidence.mapping()))
    }

    async fn duplicate_tag(
        &self,
        tx: &mut Change<'_>,
        observed: DateTime<Utc>,
    ) -> Result<bool, sqlx::Error> {
        let Some(tag) = self.tag else {
            return Ok(false);
        };
        sqlx::query_scalar(
            "select exists(select from filament_occupancy_evidence where (tag_kind, tag, observed_at) = ($1, $2, $3)
             and (machine, holder, position) <> ($4, $5, $6))",
        )
        .bind(&tag.kind).bind(normalized(&tag.value)).bind(observed)
        .bind(Uuid::from(self.machine)).bind(self.position.holder.as_ref())
        .bind(printer_places::number(self.position.slot.get())?)
        .fetch_one(&mut **tx).await
    }
}

impl Observed {
    fn matches_tag(&self, tag: Option<&ReportedTag>) -> bool {
        match tag {
            Some(tag) => {
                self.tag_kind.as_deref() == Some(&tag.kind)
                    && self.tag.as_deref() == Some(normalized(&tag.value).as_str())
            }
            None => self.tag.is_none(),
        }
    }

    fn mapping(&self) -> Evidence {
        match (self.spool_id, self.unassigned.as_deref()) {
            (Some(spool), _) => Evidence::Assigned(spool),
            (_, Some("ambiguous")) => Evidence::Ambiguous,
            (_, Some("spool")) => Evidence::MissingSpool,
            _ => Evidence::MissingOccupancy,
        }
    }
}

fn normalized(tag: &str) -> String {
    tag.trim().to_ascii_uppercase()
}

async fn queue_reconciliation(tx: &mut Change<'_>, record: &Recorded) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into filament_usage_reconcile (usage_source, usage_fact)
         select usage_source, usage_fact from spool_prints
         where attribution_gap = 'occupancy' and (holder, position, usage_at) = ($1, $2, $3)
           and (usage_evidence ->> 'machine')::uuid = $4
         on conflict do nothing",
    )
    .bind(&record.holder)
    .bind(record.position)
    .bind(record.observed_at)
    .bind(record.machine)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
