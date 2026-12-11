//! Adding, editing, deleting and ordering places (#123 step 5.4). Printers come from the
//! workshop, so they are not added, renamed or deleted here. A place with spools in it is not
//! deleted: its spools are moved first.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use filament::place::CheckedPlace;
use filament::place::PlaceForm;
use filament::place::PlaceKind;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::history::Change;

fn no_place() -> Failure {
    Failure::NotFound("No place has that id.".to_string())
}

/// The kind of the place with `id`, locked until `change` ends.
async fn kind_of(change: &mut Change<'_>, id: Uuid) -> Result<String, Failure> {
    let kind: Option<String> =
        sqlx::query_scalar("select kind from places where id = $1 for update")
            .bind(id)
            .fetch_optional(&mut **change)
            .await?;
    kind.ok_or_else(no_place)
}

/// A box goes inside a shelf, one level deep, and a place with boxes in it stays on its own.
async fn check_parent(
    change: &mut Change<'_>,
    parent: Option<Uuid>,
    place: Option<Uuid>,
) -> Result<(), Failure> {
    let Some(parent) = parent else { return Ok(()) };
    let refused = |message: &str| Err(Failure::Refused(message.to_string()));
    if place == Some(parent) {
        return refused("A place cannot go inside itself.");
    }
    let found: Option<(String, Option<Uuid>)> =
        sqlx::query_as("select kind, parent_id from places where id = $1 for share")
            .bind(parent)
            .fetch_optional(&mut **change)
            .await?;
    match found {
        None => return refused("That place does not exist."),
        Some((kind, _)) if kind != "shelf" => {
            return refused("A box goes inside a shelf, rack or cabinet.");
        }
        Some((_, Some(_))) => {
            return refused("Boxes go one level deep: put it inside a shelf, not inside a box.");
        }
        Some(_) => {}
    }
    if let Some(place) = place {
        let has_boxes: bool =
            sqlx::query_scalar("select exists (select 1 from places where parent_id = $1)")
                .bind(place)
                .fetch_one(&mut **change)
                .await?;
        if has_boxes {
            return refused("It has boxes inside it, so it cannot go inside another place.");
        }
    }
    Ok(())
}

fn checked(form: PlaceForm, kind: Option<PlaceKind>) -> Result<CheckedPlace, Failure> {
    form.check(kind).map_err(Failure::Refused)
}

pub async fn add(
    State(state): State<AppState>,
    form: Result<Json<PlaceForm>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let place = checked(form, None)?;
    let mut change = state.pool.begin().await?;
    check_parent(&mut change, place.parent_id, None).await?;
    let id = Uuid::new_v4();
    // A new place goes last.
    sqlx::query(
        "insert into places (id, kind, name, parent_id, capacity, position) \
         values ($1, $2, $3, $4, $5, (select coalesce(max(position), 0) + 1 from places))",
    )
    .bind(id)
    .bind(place.kind.as_str())
    .bind(&place.name)
    .bind(place.parent_id)
    .bind(place.capacity)
    .execute(&mut *change)
    .await?;
    change.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

fn editable(kind: &str) -> Result<PlaceKind, Failure> {
    match kind {
        "shelf" => Ok(PlaceKind::Shelf),
        "dryer" => Ok(PlaceKind::Dryer),
        _ => Err(Failure::Conflict(
            "A printer's place comes from the workshop. Rename the printer there.".to_string(),
        )),
    }
}

pub async fn edit(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    form: Result<Json<PlaceForm>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let mut change = state.pool.begin().await?;
    let kind = editable(&kind_of(&mut change, id).await?)?;
    let place = checked(form, Some(kind))?;
    check_parent(&mut change, place.parent_id, Some(id)).await?;
    sqlx::query("update places set name = $2, parent_id = $3, capacity = $4 where id = $1")
        .bind(id)
        .bind(&place.name)
        .bind(place.parent_id)
        .bind(place.capacity)
        .execute(&mut *change)
        .await?;
    change.commit().await?;
    Ok(Json(json!({ "id": id })).into_response())
}

/// Deletes an empty place. Used up spools that were last in it keep their history, not the
/// place.
pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Response, Failure> {
    let mut change = state.pool.begin().await?;
    editable(&kind_of(&mut change, id).await?)?;
    let (spools, boxes): (i64, i64) = sqlx::query_as(
        "select (select count(*) from spools where place_id = $1 and archived_at is null), \
         (select count(*) from places where parent_id = $1)",
    )
    .bind(id)
    .fetch_one(&mut *change)
    .await?;
    if spools > 0 {
        return Err(Failure::Conflict(
            "Move its spools first. A place with spools in it is not deleted.".to_string(),
        ));
    }
    if boxes > 0 {
        return Err(Failure::Conflict(
            "Move or delete the boxes inside it first.".to_string(),
        ));
    }
    sqlx::query("update spools set place_id = null where place_id = $1")
        .bind(id)
        .execute(&mut *change)
        .await?;
    sqlx::query("update spools set home_place_id = null where home_place_id = $1")
        .bind(id)
        .execute(&mut *change)
        .await?;
    sqlx::query("delete from places where id = $1")
        .bind(id)
        .execute(&mut *change)
        .await?;
    change.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Debug, Deserialize)]
pub struct Order {
    ids: Vec<Uuid>,
}

/// Puts the places in the order given. Places left out keep their place after them.
pub async fn order(
    State(state): State<AppState>,
    form: Result<Json<Order>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let count = i32::try_from(form.ids.len())
        .map_err(|_| Failure::Refused("Too many places to order at once.".to_string()))?;
    let mut change = state.pool.begin().await?;
    sqlx::query("update places set position = position + $1")
        .bind(count)
        .execute(&mut *change)
        .await?;
    for (position, id) in (0..count).zip(&form.ids) {
        sqlx::query("update places set position = $2 where id = $1")
            .bind(id)
            .bind(position)
            .execute(&mut *change)
            .await?;
    }
    change.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
