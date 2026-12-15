//! Moving a spool between places (#123 step 5.4, ADR 0019). A shelf or cabinet is a spool's home:
//! moving it there sets the home, with the spot it went to, and moving it into an AMS, an external
//! holder or a dryer keeps the home, so Return puts it back on the same spot. In an AMS it takes a
//! position, or none until someone says which. A move records when the spool was placed, so a
//! printer's older report never undoes it (ADR 0019); `seen` records a move a printer saw.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::Response;
use chrono::DateTime;
use chrono::Utc;
use filament::place::Destination;
use filament::place::Grid;
use filament::place::Spot;
use filament::place::check_position;
use filament::place::check_spot;
use filament::spool_code::SpoolCode;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::finishing;
use crate::history;
use crate::history::Change;

#[derive(Debug, sqlx::FromRow)]
struct PlaceFacts {
    kind: String,
    column_count: Option<i32>,
    row_count: Option<i32>,
    position_count: Option<i32>,
}

impl PlaceFacts {
    fn grid(&self) -> Option<Grid> {
        match (self.column_count, self.row_count) {
            (Some(columns), Some(rows)) => Some(Grid { columns, rows }),
            _ => None,
        }
    }
}

/// Reads a place's kind and size, holding the row so a resize waits until this move is stored.
async fn facts(change: &mut Change<'_>, id: Uuid) -> Result<Option<PlaceFacts>, sqlx::Error> {
    sqlx::query_as(
        "select kind, column_count, row_count, position_count from places where id = $1 for share",
    )
    .bind(id)
    .fetch_optional(&mut **change)
    .await
}

/// The place and the spot or position as a person reads them.
async fn spot_text(
    change: &mut Change<'_>,
    place: Uuid,
    spot: Option<Spot>,
    position: Option<i32>,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "select spot_text(place_name(p.name, p.label, pr.name), p.column_count, $2::int, \
         $3::int, $4::int) from places p left join printers pr on pr.id = p.printer_id \
         where p.id = $1",
    )
    .bind(place)
    .bind(spot.map(|spot| spot.column))
    .bind(spot.map(|spot| spot.row))
    .bind(position)
    .fetch_optional(&mut **change)
    .await
}

#[derive(Debug, sqlx::FromRow)]
struct Where {
    place_id: Option<Uuid>,
    spot_column: Option<i32>,
    spot_row: Option<i32>,
    position: Option<i32>,
}

impl Where {
    fn spot(&self) -> Option<Spot> {
        Some(Spot {
            column: self.spot_column?,
            row: self.spot_row?,
        })
    }
}

async fn from_text(change: &mut Change<'_>, from: &Where) -> Result<Option<String>, sqlx::Error> {
    match from.place_id {
        Some(id) => spot_text(change, id, from.spot(), from.position).await,
        None => Ok(None),
    }
}

/// Moves the spool `spool` into `place` at `position`, or out of every place when `place` is
/// `None`, as the printer named `printer` saw it at `seen_at`, and records that in its history.
/// Its home stays: a printer holds spools only in AMS units and on external holders.
pub(crate) async fn seen(
    change: &mut Change<'_>,
    spool: Uuid,
    place: Option<Uuid>,
    position: Option<i32>,
    seen_at: DateTime<Utc>,
    printer: &str,
) -> Result<(), sqlx::Error> {
    let from: Where = sqlx::query_as(
        "select place_id, spot_column, spot_row, position from spools where id = $1",
    )
    .bind(spool)
    .fetch_one(&mut **change)
    .await?;
    sqlx::query(
        "update spools set place_id = $2, spot_column = null, spot_row = null, position = $3, \
         placed_at = $4 where id = $1",
    )
    .bind(spool)
    .bind(place)
    .bind(position)
    .bind(seen_at)
    .execute(&mut **change)
    .await?;
    let from_text = from_text(change, &from).await?;
    let to_text = match place {
        Some(id) => spot_text(change, id, None, position).await?,
        None => None,
    };
    let detail = json!({ "from": from_text, "to": to_text, "printer": printer });
    history::record(change, spool, "moved", detail).await
}

/// A printer's AMS position or external holder holds one spool: the spool that was there goes to
/// Not placed, as it does when the printer reads another tag in that spot.
async fn displace(
    change: &mut Change<'_>,
    place: Uuid,
    kind: &str,
    position: Option<i32>,
    keep: Uuid,
) -> Result<(), sqlx::Error> {
    if kind != "external" && !(kind == "ams" && position.is_some()) {
        return Ok(());
    }
    let others: Vec<Uuid> = sqlx::query_scalar(
        "select id from spools where place_id = $1 and position is not distinct from $2 \
         and id <> $3 and archived_at is null",
    )
    .bind(place)
    .bind(position)
    .bind(keep)
    .fetch_all(&mut **change)
    .await?;
    for other in others {
        let from: Where = sqlx::query_as(
            "select place_id, spot_column, spot_row, position from spools where id = $1",
        )
        .bind(other)
        .fetch_one(&mut **change)
        .await?;
        sqlx::query(
            "update spools set place_id = null, spot_column = null, spot_row = null, \
             position = null, placed_at = clock_timestamp() where id = $1",
        )
        .bind(other)
        .execute(&mut **change)
        .await?;
        let from_text = from_text(change, &from).await?;
        history::record(
            change,
            other,
            "moved",
            json!({ "from": from_text, "to": null }),
        )
        .await?;
    }
    Ok(())
}

/// Moves the spool with `code` to `to`, and records where it came from.
async fn move_to(change: &mut Change<'_>, code: &str, to: &Destination) -> Result<(), Failure> {
    let spool = history::current(change, code).await?;
    spool.in_use()?;
    let from: Where = sqlx::query_as(
        "select place_id, spot_column, spot_row, position from spools where id = $1",
    )
    .bind(spool.id)
    .fetch_one(&mut **change)
    .await?;
    let (place, spot, position) = match to.place_id {
        Some(id) => {
            let place = facts(change, id)
                .await?
                .ok_or_else(|| Failure::Refused("That place does not exist.".to_string()))?;
            let spot = check_spot(place.grid(), to.column, to.row).map_err(Failure::Refused)?;
            let position =
                check_position(place.position_count, to.position).map_err(Failure::Refused)?;
            (Some(place), spot, position)
        }
        None => (None, None, None),
    };
    if from.place_id == to.place_id && from.spot() == spot && from.position == position {
        return Ok(());
    }
    if place.as_ref().is_some_and(|place| place.kind == "used") {
        return Err(Failure::Refused(
            "Use Finished with it to put a spool with the used ones.".to_string(),
        ));
    }
    let storage = place.as_ref().is_some_and(|place| place.grid().is_some());
    sqlx::query(
        "update spools set place_id = $2, spot_column = $3, spot_row = $4, position = $6, \
         placed_at = clock_timestamp(), home_place_id = case when $5 then $2 else home_place_id end, \
         home_column = case when $5 then $3 else home_column end, \
         home_row = case when $5 then $4 else home_row end \
         where id = $1",
    )
    .bind(spool.id)
    .bind(to.place_id)
    .bind(spot.map(|spot| spot.column))
    .bind(spot.map(|spot| spot.row))
    .bind(storage)
    .bind(position)
    .execute(&mut **change)
    .await?;
    if let (Some(id), Some(place)) = (to.place_id, place.as_ref()) {
        displace(change, id, &place.kind, position, spool.id).await?;
    }
    let from_text = from_text(change, &from).await?;
    let to_text = match to.place_id {
        Some(id) => spot_text(change, id, spot, position).await?,
        None => None,
    };
    history::record(
        change,
        spool.id,
        "moved",
        json!({ "from": from_text, "to": to_text }),
    )
    .await?;
    Ok(())
}

pub async fn put(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    form: Result<Json<Destination>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let mut change = state.pool.begin().await?;
    move_to(&mut change, &code, &form).await?;
    change.commit().await?;
    finishing::answer(&state, &code).await
}

#[derive(Debug, sqlx::FromRow)]
struct Home {
    home_place_id: Option<Uuid>,
    home_column: Option<i32>,
    home_row: Option<i32>,
}

/// Puts the spool back on the spot in the shelf or cabinet it last sat in.
pub async fn put_back(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
) -> Result<Response, Failure> {
    let mut change = state.pool.begin().await?;
    let spool = history::current(&mut change, &code).await?;
    let home: Home =
        sqlx::query_as("select home_place_id, home_column, home_row from spools where id = $1")
            .bind(spool.id)
            .fetch_one(&mut *change)
            .await?;
    let place = home.home_place_id.ok_or_else(|| {
        Failure::Conflict("It has no storage place to go back to. Use Move.".to_string())
    })?;
    let destination = Destination {
        place_id: Some(place),
        column: home.home_column,
        row: home.home_row,
        position: None,
    };
    move_to(&mut change, &code, &destination).await?;
    change.commit().await?;
    finishing::answer(&state, &code).await
}
