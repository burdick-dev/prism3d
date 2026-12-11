//! Moving a spool between places (#123 step 5.4). Storage is a spool's home: moving it into a
//! printer or a dryer keeps the home, and Return puts it back there.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::Response;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::finishing;
use crate::history;
use crate::history::Change;

#[derive(Debug, Deserialize)]
pub struct Destination {
    /// Where the spool goes; none takes it out of every place.
    place_id: Option<Uuid>,
}

#[derive(Debug, sqlx::FromRow)]
struct Spot {
    kind: String,
    path: String,
}

/// The place with `id`, with the place it sits inside.
async fn spot(change: &mut Change<'_>, id: Uuid) -> Result<Option<Spot>, sqlx::Error> {
    sqlx::query_as(
        "select p.kind, coalesce(pp.name || ' › ', '') || coalesce(pr.name, p.name) as path \
         from places p left join places pp on pp.id = p.parent_id \
         left join printers pr on pr.id = p.printer_id where p.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut **change)
    .await
}

/// Moves the spool with `number` to `to`, and records where it came from.
async fn move_to(change: &mut Change<'_>, number: i64, to: Option<Uuid>) -> Result<(), Failure> {
    let spool = history::current(change, number).await?;
    spool.in_use()?;
    let from: Option<Uuid> = sqlx::query_scalar("select place_id from spools where id = $1")
        .bind(spool.id)
        .fetch_one(&mut **change)
        .await?;
    if from == to {
        return Ok(());
    }
    let destination = match to {
        Some(id) => Some(
            spot(change, id)
                .await?
                .ok_or_else(|| Failure::Refused("That place does not exist.".to_string()))?,
        ),
        None => None,
    };
    if destination.as_ref().is_some_and(|spot| spot.kind == "used") {
        return Err(Failure::Refused(
            "Use Finished with it to put a spool with the used ones.".to_string(),
        ));
    }
    let storage = destination
        .as_ref()
        .is_some_and(|spot| spot.kind == "shelf");
    sqlx::query(
        "update spools set place_id = $2, \
         home_place_id = case when $3 then $2 else home_place_id end \
         where id = $1",
    )
    .bind(spool.id)
    .bind(to)
    .bind(storage)
    .execute(&mut **change)
    .await?;
    let from_path = match from {
        Some(id) => spot(change, id).await?.map(|spot| spot.path),
        None => None,
    };
    let to_path = destination.map(|spot| spot.path);
    history::record(
        change,
        spool.id,
        "moved",
        json!({ "from": from_path, "to": to_path }),
    )
    .await?;
    Ok(())
}

pub async fn put(
    State(state): State<AppState>,
    Path(number): Path<i64>,
    form: Result<Json<Destination>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let mut change = state.pool.begin().await?;
    move_to(&mut change, number, form.place_id).await?;
    change.commit().await?;
    finishing::answer(&state, number).await
}

/// Puts the spool back in the storage it last sat in.
pub async fn put_back(
    State(state): State<AppState>,
    Path(number): Path<i64>,
) -> Result<Response, Failure> {
    let mut change = state.pool.begin().await?;
    let spool = history::current(&mut change, number).await?;
    let home: Option<Uuid> = sqlx::query_scalar("select home_place_id from spools where id = $1")
        .bind(spool.id)
        .fetch_one(&mut *change)
        .await?;
    let home = home.ok_or_else(|| {
        Failure::Conflict("It has no storage place to go back to. Use Move.".to_string())
    })?;
    move_to(&mut change, number, Some(home)).await?;
    change.commit().await?;
    finishing::answer(&state, number).await
}
