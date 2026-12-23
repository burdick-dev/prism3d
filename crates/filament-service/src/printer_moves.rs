//! Apply retained occupancy to Filament placements, never to equipment.

use chrono::{DateTime, Utc};
use prism3d_contracts::machines::{
    ReportedTag,
    materials_v1::{Occupancy, OccupancyRevision},
};
use uuid::Uuid;

use crate::{history::Change, moving, printer_places};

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
    if !mark_report(tx, place, position, fact.observed_at).await? || ambiguous {
        return Ok(());
    }
    let Some(tag) = action_tag(&fact.state) else {
        return Ok(());
    };
    let (ams, name): (bool, String) = sqlx::query_as(
        "select p.kind = 'ams', m.name from places p
         join filament_machine_display m on m.id = $2 where p.id = $1",
    )
    .bind(place)
    .bind(Uuid::from(fact.machine))
    .fetch_one(&mut **tx)
    .await?;
    let here = ams.then_some(position);
    let mut occupants: Vec<Placed> = sqlx::query_as(
        "select id, placed_at, place_id, position from spools
         where place_id = $1 and position is not distinct from $2 and archived_at is null
           and removed_at is null and not on_order order by number for update",
    )
    .bind(place)
    .bind(here)
    .fetch_all(&mut **tx)
    .await?;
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

async fn mark_report(
    tx: &mut Change<'_>,
    place: Uuid,
    position: i32,
    observed: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let fresh: Option<bool> = sqlx::query_scalar(
        "insert into printer_reports_applied (place_id, position, seen_at) values ($1, $2, $3)
         on conflict (place_id, position) do update set seen_at = excluded.seen_at
         where printer_reports_applied.seen_at < excluded.seen_at returning true",
    )
    .bind(place)
    .bind(position)
    .bind(observed)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(fresh.is_some())
}

async fn prepare_tagged(
    tx: &mut Change<'_>,
    occupants: &mut Vec<Placed>,
    tag: &ReportedTag,
    observed: DateTime<Utc>,
) -> Result<Option<Placed>, sqlx::Error> {
    let value = tag.value.trim().to_ascii_uppercase();
    if !unambiguous_tag(tx, &tag.kind, &value).await? {
        occupants.clear();
        return Ok(None);
    }
    let tagged = tagged(tx, &tag.kind, &value, observed).await?;
    filter_occupants(tx, occupants, tagged.as_ref(), &tag.kind, &value).await?;
    Ok(tagged)
}

async fn unambiguous_tag(
    tx: &mut Change<'_>,
    kind: &str,
    value: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "select count(*) <= 1 from filament_slot_display where loaded and tag_kind = $1 and tag = $2",
    )
    .bind(kind).bind(value).fetch_one(&mut **tx).await
}

async fn tagged(
    tx: &mut Change<'_>,
    kind: &str,
    value: &str,
    observed_at: DateTime<Utc>,
) -> Result<Option<Placed>, sqlx::Error> {
    // Don't let a historical report move a spool to which the tag was linked later.
    sqlx::query_as(
        "select s.id, s.placed_at, s.place_id, s.position from spool_tags t
         join spools s on s.id = t.spool_id
         where t.kind = $1 and t.value = $2 and t.released_at is null and t.created_at <= $3
           and s.archived_at is null and s.removed_at is null and not s.on_order for update of s",
    )
    .bind(kind)
    .bind(value)
    .bind(observed_at)
    .fetch_optional(&mut **tx)
    .await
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
    let ruled_out: Vec<Uuid> = sqlx::query_scalar(
        "select spool_id from spool_tags where spool_id = any($1)
         and released_at is null and kind = $2 and value <> $3",
    )
    .bind(occupants.iter().map(|spool| spool.id).collect::<Vec<_>>())
    .bind(kind)
    .bind(value)
    .fetch_all(&mut **tx)
    .await?;
    occupants.retain(|spool| ruled_out.contains(&spool.id));
    Ok(())
}
