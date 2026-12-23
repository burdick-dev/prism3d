//! Adding, editing, deleting and ordering places (#123 step 5.4, ADR 0019). AMS units and
//! external holders come from what the printers report, so they are not added here; an AMS can
//! be renamed, and either is deleted only once no printer reports it. A place with spools in it is
//! not deleted: its spools are moved first. A shelf or cabinet is not made smaller while a spool
//! sits in, or has its home in, a column or row it would lose.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use filament::place::CheckedPlace;
use filament::place::Grid;
use filament::place::PlaceForm;
use filament::place::PlaceKind;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details::Stored;
use crate::details::stored;
use crate::history::Change;
use crate::places;
use crate::printer_places::attached;
use crate::printer_places::current_holder;
use crate::spool_name::spool_name;

/// The id and kind of the place with `code`, locked until `change` ends.
async fn locked(change: &mut Change<'_>, code: &str) -> Result<(Uuid, String), Failure> {
    let found: Option<(Uuid, String)> =
        sqlx::query_as("select id, kind from places where code = $1 for update")
            .bind(places::normal(code))
            .fetch_optional(&mut **change)
            .await?;
    found.ok_or_else(places::no_place)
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
    // A new place goes last.
    let code: String = sqlx::query_scalar(
        "insert into places (id, kind, name, column_count, row_count, dehumidifier, position) \
         values ($1, $2, $3, $4, $5, $6, (select coalesce(max(position), 0) + 1 from places)) \
         returning code",
    )
    .bind(Uuid::new_v4())
    .bind(place.kind.as_str())
    .bind(&place.name)
    .bind(place.grid.map(|grid| grid.columns))
    .bind(place.grid.map(|grid| grid.rows))
    .bind(place.dehumidifier)
    .fetch_one(&state.pool)
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "code": code }))).into_response())
}

fn editable(kind: &str) -> Result<PlaceKind, Failure> {
    PlaceKind::parse(kind).ok_or_else(|| {
        Failure::Conflict(match kind {
            "external" => {
                "An external holder is named after its printer. Rename the printer on Printers."
                    .to_string()
            }
            _ => "This place is not changed here.".to_string(),
        })
    })
}

/// Renames the AMS with `id` and `code`, the one thing about it a person changes.
async fn rename(
    mut change: Change<'_>,
    (id, code): (Uuid, String),
    form: PlaceForm,
) -> Result<Response, Failure> {
    let name = form.rename().map_err(Failure::Refused)?;
    sqlx::query("update places set name = $2 where id = $1")
        .bind(id)
        .bind(&name)
        .execute(&mut *change)
        .await?;
    change.commit().await?;
    Ok(Json(json!({ "code": code })).into_response())
}

/// Refuses to delete an AMS or external holder a printer still reports: it would come back.
async fn check_unreported(change: &mut Change<'_>, id: Uuid) -> Result<(), Failure> {
    let reported: bool = sqlx::query_scalar(concat!(
        "select ",
        attached!(),
        " or ",
        current_holder!(),
        " from places p where p.id = $1",
    ))
    .bind(id)
    .fetch_one(&mut **change)
    .await?;
    if reported {
        return Err(Failure::Conflict(
            "A printer reports it, so it would come back. Unplug it or remove the printer first."
                .to_string(),
        ));
    }
    Ok(())
}

/// Refuses to make the place with `id` smaller than `grid` while a spool sits in, or has its
/// home in, a column or row it would lose, and names those spools.
async fn check_size(change: &mut Change<'_>, id: Uuid, grid: Grid) -> Result<(), Failure> {
    let spools: Vec<(String, sqlx::types::Json<Stored>)> = sqlx::query_as(concat!(
        "select s.code, ",
        stored!(),
        " from spools s where s.archived_at is null and ( \
         (s.place_id = $1 and (s.spot_column > $2 or s.spot_row > $3)) \
         or (s.home_place_id = $1 and (s.home_column > $2 or s.home_row > $3))) \
         order by s.number",
    ))
    .bind(id)
    .bind(grid.columns)
    .bind(grid.rows)
    .fetch_all(&mut **change)
    .await?;
    if spools.is_empty() {
        return Ok(());
    }
    let named: Vec<String> = spools
        .iter()
        .map(|(code, stored)| format!("spool {}", spool_name(code, &stored.0)))
        .collect();
    Err(Failure::Conflict(format!(
        "Move {} first. A spool sits in, or has its home in, a column or row this would remove.",
        named.join(", ")
    )))
}

pub async fn edit(
    State(state): State<AppState>,
    Path(code): Path<String>,
    form: Result<Json<PlaceForm>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let mut change = state.pool.begin().await?;
    let (id, kind) = locked(&mut change, &code).await?;
    let code = places::normal(&code);
    if kind == "ams" {
        return rename(change, (id, code), form).await;
    }
    let place = checked(form, Some(editable(&kind)?))?;
    if let Some(grid) = place.grid {
        check_size(&mut change, id, grid).await?;
    }
    sqlx::query(
        "update places set name = $2, column_count = $3, row_count = $4, dehumidifier = $5 \
         where id = $1",
    )
    .bind(id)
    .bind(&place.name)
    .bind(place.grid.map(|grid| grid.columns))
    .bind(place.grid.map(|grid| grid.rows))
    .bind(place.dehumidifier)
    .execute(&mut *change)
    .await?;
    change.commit().await?;
    Ok(Json(json!({ "code": code })).into_response())
}

/// Deletes an empty place. Used up spools that were last in it keep their history, not the
/// place.
pub async fn delete(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Response, Failure> {
    let machine: bool = sqlx::query_scalar(
        "select exists(select from places where code = $1 and kind in ('ams', 'external'))",
    )
    .bind(places::normal(&code))
    .fetch_one(&state.pool)
    .await?;
    if machine {
        state.reconcile_before_delete().await?;
    }
    let mut change = state.pool.begin().await?;
    let (id, kind) = locked(&mut change, &code).await?;
    if matches!(kind.as_str(), "ams" | "external") {
        check_unreported(&mut change, id).await?;
    } else {
        editable(&kind)?;
    }
    let spools: i64 = sqlx::query_scalar(
        "select count(*) from spools where place_id = $1 and archived_at is null",
    )
    .bind(id)
    .fetch_one(&mut *change)
    .await?;
    if spools > 0 {
        return Err(Failure::Conflict(
            "Move its spools first. A place with spools in it is not deleted.".to_string(),
        ));
    }
    if kind == "dryer" {
        check_dryer_empty(&mut change, id).await?;
    }
    sqlx::query("update spools set place_id = null, spot_column = null, spot_row = null where place_id = $1")
        .bind(id)
        .execute(&mut *change)
        .await?;
    sqlx::query(
        "update spools set home_place_id = null, home_column = null, home_row = null \
         where home_place_id = $1",
    )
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

// An empty dryer may still be recording, or waiting for someone to identify
// the spools. Do not lose its state through the settings cascade.
async fn check_dryer_empty(change: &mut Change<'_>, id: Uuid) -> Result<(), Failure> {
    let in_use: bool = sqlx::query_scalar(
        "select exists (select from dryer_settings where place_id = $1 and tracking)
             or exists (select from dryer_sessions where place_id = $1)
             or exists (select from drying_entries where place_id = $1)",
    )
    .bind(id)
    .fetch_one(&mut **change)
    .await?;
    if in_use {
        return Err(Failure::Conflict(
            "This dryer has drying records or a session in progress. It can't be deleted.".into(),
        ));
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct Order {
    codes: Vec<String>,
}

/// Puts the places in the order given. Places left out keep their place after them.
pub async fn order(
    State(state): State<AppState>,
    form: Result<Json<Order>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let count = i32::try_from(form.codes.len()).or(Err(Failure::Refused(
        "Too many places to order at once.".to_string(),
    )))?;
    let mut change = state.pool.begin().await?;
    sqlx::query("update places set position = position + $1")
        .bind(count)
        .execute(&mut *change)
        .await?;
    for (position, code) in (0..count).zip(&form.codes) {
        sqlx::query("update places set position = $2 where code = $1")
            .bind(places::normal(code))
            .bind(position)
            .execute(&mut *change)
            .await?;
    }
    change.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
