//! A printer's AMS position or external holder holds one spool: when another is put there, the
//! spool that was there goes to Not placed, as it does when the printer reads another tag in that
//! spot. Its home stays, so Return still puts it back on its shelf.

use serde_json::json;
use uuid::Uuid;

use crate::history::Change;
use crate::moving::spot_text;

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
    // Placements into one spot wait for each other, so each sees the one before it.
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1::text, 0))")
        .bind(place)
        .execute(&mut **change)
        .await?;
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
