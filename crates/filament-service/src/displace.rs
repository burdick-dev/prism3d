//! A printer's AMS position or external holder holds one spool: when another is put there, the
//! spool that was there goes to Holding, as it does when the printer reads another tag in that
//! spot. Its home stays, so Return still puts it back on its shelf.

use filament::place::Destination;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::Failure;
use crate::history::Change;
use crate::moving::spot_text;
use crate::places;

/// The Places picker confirms a particular replacement. A move from the spool page or
/// an older client without this field still uses the usual unconditional move.
#[derive(Deserialize)]
pub struct Confirmed<T> {
    #[serde(flatten)]
    pub form: T,
    pub expected: Option<Expected>,
}

#[derive(Deserialize)]
pub struct Expected {
    place: String,
    occupants: Vec<String>,
}

/// A position may be empty, so locking just the occupant would not serialize assignments.
pub(crate) async fn lock(change: &mut Change<'_>, place: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1::text, 0))")
        .bind(place)
        .execute(&mut **change)
        .await?;
    Ok(())
}

impl Expected {
    pub async fn check(&self, change: &mut Change<'_>, to: &Destination) -> Result<(), Failure> {
        let place = places::known(&mut **change, &self.place).await?;
        lock(change, place).await?;
        let occupants: Vec<String> = sqlx::query_scalar(
            "select code from spools where place_id = $1 and position is not distinct from $2 \
             and archived_at is null order by number for update",
        )
        .bind(place)
        .bind(to.position)
        .fetch_all(&mut **change)
        .await?;
        if to.place.as_ref() != Some(&self.place) || occupants != self.occupants {
            return Err(Failure::Conflict(
                "The spool in this position changed. Close the dialog and choose again."
                    .to_string(),
            ));
        }
        Ok(())
    }
}

/// Sends every spool but `keep` out of the position `position` of the place `place`, of kind
/// `kind`, and records the move in each one's history.
pub(crate) async fn displace(
    change: &mut Change<'_>,
    place: Uuid,
    kind: &str,
    position: Option<i32>,
    keep: Uuid,
) -> Result<(), sqlx::Error> {
    if kind != "external" && !(kind == "ams" && position.is_some()) {
        return Ok(());
    }
    lock(change, place).await?;
    let from = spot_text(change, place, None, position).await?;
    sqlx::query(
        "with gone as (update spools set place_id = null, spot_column = null, spot_row = null, \
         position = null, placed_at = clock_timestamp() \
         where place_id = $1 and position is not distinct from $2 and id <> $3 \
         and archived_at is null returning id) \
         insert into spool_events (id, spool_id, kind, detail) \
         select gen_random_uuid(), id, 'moved', $4 from gone",
    )
    .bind(place)
    .bind(position)
    .bind(keep)
    .bind(json!({ "from": from, "to": null }))
    .execute(&mut **change)
    .await?;
    Ok(())
}
