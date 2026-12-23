//! Moving a spool between places (#123 step 5.4, ADR 0019). A shelf or cabinet is a spool's home:
//! moving it there sets the home, with the spot it went to, and moving it into an AMS, an external
//! holder or a dryer keeps the home, so Return puts it back on the same spot. In an AMS it takes a
//! position, or none until someone says which. A move records when the spool was placed, so a
//! printer's older report never undoes it (ADR 0019); `seen` records a move a printer saw.

use std::sync::Arc;

use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::HeaderMap;
use axum::response::Response;
use axum::{Extension, Json};
use chrono::DateTime;
use chrono::Utc;
use filament::place::Destination;
use filament::place::Grid;
use filament::place::Spot;
use filament::place::check_position;
use filament::place::check_spot;
use filament::spool_code::SpoolCode;
use prism3d_contracts::host::identity_v1::Caller;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::displace::Confirmed;
use crate::finishing;
use crate::history;
use crate::history::Change;
use crate::places;

#[derive(Debug, sqlx::FromRow)]
struct PlaceFacts {
    id: Uuid,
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
async fn facts(change: &mut Change<'_>, code: &str) -> Result<Option<PlaceFacts>, sqlx::Error> {
    sqlx::query_as(
        "select id, kind, column_count, row_count, position_count from places where code = $1 \
         for share",
    )
    .bind(places::normal(code))
    .fetch_optional(&mut **change)
    .await
}

/// The place and the spot or position as a person reads them.
pub(crate) async fn spot_text(
    change: &mut Change<'_>,
    place: Uuid,
    spot: Option<Spot>,
    position: Option<i32>,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "select spot_text(name, column_count, row_count, $2::int, $3::int, $4::int) \
         from filament_places where id = $1",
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

/// Moves the spool with `code` to `to`, and records where it came from.
pub(crate) async fn move_to(
    change: &mut Change<'_>,
    code: &str,
    to: &Destination,
) -> Result<(), Failure> {
    let spool = history::current(change, code).await?;
    spool.in_use()?;
    place_it(change, spool.id, to).await
}

/// Moves the locked spool `spool` to `to`, and records where it came from.
/// Refuses several spools for an external holder, which holds one: each would push the last out.
pub(crate) async fn check_room(
    change: &mut Change<'_>,
    to: &Destination,
    spools: usize,
) -> Result<(), Failure> {
    let Some(code) = to.place.as_deref().filter(|_| spools > 1) else {
        return Ok(());
    };
    let kind: Option<String> = sqlx::query_scalar("select kind from places where code = $1")
        .bind(crate::places::normal(code))
        .fetch_optional(&mut **change)
        .await?;
    if kind.as_deref() == Some("external") {
        return Err(Failure::Refused(
            "An external holder takes one spool. Choose a shelf or cabinet for several."
                .to_string(),
        ));
    }
    Ok(())
}

pub(crate) async fn place_it(
    change: &mut Change<'_>,
    spool: Uuid,
    to: &Destination,
) -> Result<(), Failure> {
    let from: Where = sqlx::query_as(
        "select place_id, spot_column, spot_row, position from spools where id = $1",
    )
    .bind(spool)
    .fetch_one(&mut **change)
    .await?;
    let (place, spot, position) = match &to.place {
        Some(code) => {
            let place = facts(change, code)
                .await?
                .ok_or_else(|| Failure::Refused("No place has that code.".to_string()))?;
            let spot = check_spot(place.grid(), to.column, to.row).map_err(Failure::Refused)?;
            let position =
                check_position(place.position_count, to.position).map_err(Failure::Refused)?;
            (Some(place), spot, position)
        }
        None => (None, None, None),
    };
    let target = place.as_ref().map(|place| place.id);
    // A previous version could put multiple spools in one position on add. A confirmed
    // placement must also settle that position when the chosen spool is already there.
    if let Some(place) = &place {
        crate::displace::displace(change, place.id, &place.kind, position, spool).await?;
    }
    if from.place_id == target && from.spot() == spot && from.position == position {
        return Ok(());
    }
    if place.as_ref().is_some_and(|place| place.kind == "used") {
        return Err(Failure::Refused(
            "Use Finished with it to put a spool with the used ones.".to_string(),
        ));
    }
    let landing = Landing {
        target,
        place,
        spot,
        position,
    };
    store(change, spool, &from, &landing).await
}

/// Where a move lands: the place, and the spot or position in it.
struct Landing {
    /// The place's id, or none for out of every place.
    target: Option<Uuid>,
    place: Option<PlaceFacts>,
    spot: Option<Spot>,
    position: Option<i32>,
}

/// Stores the move, sends out the spool an AMS position or external holder had, and records it.
async fn store(
    change: &mut Change<'_>,
    spool: Uuid,
    from: &Where,
    landing: &Landing,
) -> Result<(), Failure> {
    let Landing {
        target,
        place,
        spot,
        position,
    } = landing;
    let (spot, position) = (*spot, *position);
    let storage = place.as_ref().is_some_and(|place| place.grid().is_some());
    sqlx::query(
        "update spools set place_id = $2, spot_column = $3, spot_row = $4, position = $6, \
         placed_at = clock_timestamp(), home_place_id = case when $5 then $2 else home_place_id end, \
         home_column = case when $5 then $3 else home_column end, \
         home_row = case when $5 then $4 else home_row end \
         where id = $1",
    )
    .bind(spool)
    .bind(target)
    .bind(spot.map(|spot| spot.column))
    .bind(spot.map(|spot| spot.row))
    .bind(storage)
    .bind(position)
    .execute(&mut **change)
    .await?;
    let from_text = from_text(change, from).await?;
    let to_text = match target {
        Some(id) => spot_text(change, *id, spot, position).await?,
        None => None,
    };
    history::record(
        change,
        spool,
        "moved",
        json!({ "from": from_text, "to": to_text }),
    )
    .await?;
    Ok(())
}

pub async fn put(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    caller: Option<Extension<Arc<Caller>>>,
    headers: HeaderMap,
    form: Result<Json<Confirmed<Destination>>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(Confirmed { form, expected }) = form?;
    let caller = caller.as_ref().map(|caller| caller.0.as_ref());
    let token = crate::machines::review_header(&headers);
    let mut hold = if let Some(expected) = &expected {
        expected.hold(&state, caller, &form, token).await?
    } else if headers.contains_key("x-filament-placement-review") {
        if state.machines.is_none() {
            return Err(Failure::Refused(
                "This move requires a workshop printer.".into(),
            ));
        }
        let token = token.ok_or_else(|| {
            crate::machines::rejected(
                prism3d_contracts::machines::readiness_v1::PlacementError::Expired,
            )
        })?;
        Some(
            crate::machines::header_hold(
                &state,
                caller,
                form.place.as_deref(),
                form.position,
                token,
            )
            .await?,
        )
    } else {
        None
    };
    let mut change = state.pool.begin().await?;
    let outcome = async {
        if let Some(hold) = &mut hold {
            hold.check_local(&mut change).await?;
        }
        if let Some(expected) = expected {
            expected.check(&mut change, &form, &code).await?;
        }
        move_to(&mut change, &code, &form).await
    }
    .await;
    if let Some(hold) = hold {
        hold.finish(change, outcome).await?;
    } else {
        outcome?;
        change.commit().await?;
    }
    finishing::answer(&state, &code).await
}

/// Moves the spool `code` to `to`, for the app and the public API alike.
pub async fn move_spool(state: &AppState, code: &str, to: &Destination) -> Result<(), Failure> {
    let mut change = state.pool.begin().await?;
    move_to(&mut change, code, to).await?;
    change.commit().await?;
    Ok(())
}

#[derive(Debug, sqlx::FromRow)]
struct Home {
    home_code: Option<String>,
    home_column: Option<i32>,
    home_row: Option<i32>,
}

/// Puts the spool back on the spot in the shelf or cabinet it last sat in.
pub async fn put_back(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
) -> Result<Response, Failure> {
    go_home(&state, &code).await?;
    finishing::answer(&state, &code).await
}

/// Puts the spool `code` back in its home spot, for the app and the public API alike.
pub async fn go_home(state: &AppState, code: &str) -> Result<(), Failure> {
    let mut change = state.pool.begin().await?;
    let spool = history::current(&mut change, code).await?;
    spool.in_use()?;
    let home: Home = sqlx::query_as(
        "select h.code as home_code, s.home_column, s.home_row \
             from spools s left join places h on h.id = s.home_place_id where s.id = $1",
    )
    .bind(spool.id)
    .fetch_one(&mut *change)
    .await?;
    let place = home.home_code.ok_or_else(|| {
        Failure::Conflict("It has no storage place to go back to. Use Move.".to_string())
    })?;
    let destination = Destination {
        place: Some(place),
        column: home.home_column,
        row: home.home_row,
        position: None,
    };
    move_to(&mut change, code, &destination).await?;
    change.commit().await?;
    Ok(())
}
