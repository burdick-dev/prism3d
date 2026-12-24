use chrono::{DateTime, Utc};
use prism3d_contracts::machines::{
    MachineId, Position, ReportedTag,
    materials_v1::{FeedId, Occupancy, OccupancyRevision},
};
use rust_decimal::Decimal;
use uuid::Uuid;

use super::CatchUpError;
use crate::{history::Change, printer_moves, printer_places};

mod store;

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
    #[sqlx(try_from = "crate::database::Stored<Decimal>")]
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
    let old = store::recorded(tx, key).await?;
    if let Some(old) = old {
        if !next.same_subject(&old) {
            return Err(CatchUpError::Conflict);
        }
        if next.revision <= old.revision {
            return Ok(());
        }
        store::advance_revision(tx, key, next.revision).await?;
        return Ok(());
    }
    let active = active_place(tx, fact.machine, &fact.position).await?;
    let place = match active {
        Some(place) => Some(place),
        None => store::historical_place(tx, next.serial.as_deref()).await?,
    };
    let evidence = if next.state == "loaded" {
        occupant(tx, &next, place).await?
    } else {
        Evidence::MissingOccupancy
    };
    store::insert(tx, key, &next, place, evidence).await?;
    store::queue_reconciliation(tx, &next).await?;
    if let Some(place) = active.filter(|_| matches!(next.state.as_str(), "loaded" | "empty")) {
        printer_moves::apply(tx, place, fact, matches!(evidence, Evidence::Ambiguous)).await?;
    }
    Ok(())
}

pub(crate) use store::active_place;

async fn occupant(
    tx: &mut Change<'_>,
    next: &Recorded,
    place: Option<Uuid>,
) -> Result<Evidence, sqlx::Error> {
    let candidates = match (&next.tag_kind, &next.tag) {
        (Some(kind), Some(tag)) if !tag.is_empty() => {
            store::tagged_occupants_at(tx, kind, tag, next.observed_at).await?
        }
        _ => match place {
            Some(place) => store::local_occupants_at(tx, next, place).await?,
            None => return Ok(Evidence::MissingOccupancy),
        },
    };
    Ok(unique(candidates))
}

fn unique(candidates: Vec<Uuid>) -> Evidence {
    match candidates.as_slice() {
        [spool] => Evidence::Assigned(*spool),
        [] => Evidence::MissingSpool,
        _ => Evidence::Ambiguous,
    }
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
        let rows = store::latest_observations(tx, &self, exact).await?;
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
        store::also_observed_elsewhere(tx, self, tag, observed).await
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
