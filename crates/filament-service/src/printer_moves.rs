//! Apply retained occupancy to Filament placements, never to equipment.

use chrono::{DateTime, Utc};
use prism3d_contracts::machines::{
    ReportedTag,
    materials_v1::{Occupancy, OccupancyRevision},
};
use uuid::Uuid;

use crate::{history::Change, moving, printer_places};

mod store;

#[derive(Debug, sqlx::FromRow)]
struct Placed {
    id: Uuid,
    placed_at: DateTime<Utc>,
    place_id: Option<Uuid>,
    position: Option<i32>,
}

pub(crate) async fn apply(
    tx: &mut Change<'_>,
    place: Uuid,
    fact: &OccupancyRevision,
    ambiguous: bool,
) -> Result<(), sqlx::Error> {
    let position = printer_places::number(fact.position.slot.get())?;
    crate::displace::lock(tx, place).await?;
    if !store::mark_report(tx, place, position, fact.observed_at).await? || ambiguous {
        return Ok(());
    }
    let Some(tag) = action_tag(&fact.state) else {
        return Ok(());
    };
    let (ams, name) = store::place_and_machine(tx, place, fact.machine.into()).await?;
    let here = ams.then_some(position);
    let mut occupants = store::occupants(tx, place, here).await?;
    let tagged = match tag {
        Some(tag) => prepare_tagged(tx, &mut occupants, tag, fact.observed_at).await?,
        None => None,
    };
    let coming = tagged.filter(|spool| spool.place_id != Some(place) || spool.position != here);
    if coming
        .iter()
        .chain(&occupants)
        .any(|spool| spool.placed_at > fact.observed_at)
    {
        return Ok(());
    }
    for spool in occupants {
        moving::seen(tx, spool.id, None, None, fact.observed_at, &name).await?;
    }
    if let Some(spool) = coming {
        moving::seen(tx, spool.id, Some(place), here, fact.observed_at, &name).await?;
    }
    Ok(())
}

/// None means no move; Some(None) means an observed empty position.
fn action_tag(state: &Occupancy) -> Option<Option<&ReportedTag>> {
    match state {
        Occupancy::Loaded { tag: Some(tag) } if !tag.value.trim().is_empty() => Some(Some(tag)),
        Occupancy::Empty => Some(None),
        _ => None,
    }
}

async fn prepare_tagged(
    tx: &mut Change<'_>,
    occupants: &mut Vec<Placed>,
    tag: &ReportedTag,
    observed: DateTime<Utc>,
) -> Result<Option<Placed>, sqlx::Error> {
    let value = tag.value.trim().to_ascii_uppercase();
    if !store::unambiguous_tag(tx, &tag.kind, &value).await? {
        occupants.clear();
        return Ok(None);
    }
    let tagged = store::tagged(tx, &tag.kind, &value, observed).await?;
    filter_occupants(tx, occupants, tagged.as_ref(), &tag.kind, &value).await?;
    Ok(tagged)
}

async fn filter_occupants(
    tx: &mut Change<'_>,
    occupants: &mut Vec<Placed>,
    tagged: Option<&Placed>,
    kind: &str,
    value: &str,
) -> Result<(), sqlx::Error> {
    if let Some(tagged) = tagged {
        occupants.retain(|spool| spool.id != tagged.id);
        return Ok(());
    }
    // An unclaimed tag only rules out spools positively known by a different tag of this kind.
    let ids = occupants.iter().map(|spool| spool.id).collect();
    let ruled_out = store::different_tags(tx, ids, kind, value).await?;
    occupants.retain(|spool| ruled_out.contains(&spool.id));
    Ok(())
}
