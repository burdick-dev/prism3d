//! The Places page and one place (#123 step 5.4, ADR 0019). Each workshop printer is a place,
//! added here the first time Places is read; every read names it as the printer is named now.
//! Archived spools are left out.

use std::collections::HashMap;

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::response::Response;
use chrono::DateTime;
use chrono::Utc;
use filament::catalog::Catalog;
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::drying;
use crate::my_spools::ColorName;
use crate::my_spools::FilamentName;
use crate::my_spools::Row;
use crate::my_spools::entry_of;
use crate::my_spools::rows;
use crate::my_spools::running_low;
use crate::my_spools::shelf;

/// A spool as a place card shows it.
#[derive(Debug, Serialize)]
pub struct Chip {
    id: Uuid,
    number: i64,
    color: Option<ColorName>,
    filament: Option<FilamentName>,
    remaining_grams: f64,
    starting_grams: f64,
    running_low: bool,
    /// Its column and row on a shelf or cabinet, when it has a spot.
    column: Option<i32>,
    row: Option<i32>,
    /// Where Return puts it, as a person reads it, when it has a home.
    home: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct PlaceRow {
    id: Uuid,
    name: String,
    kind: String,
    column_count: Option<i32>,
    row_count: Option<i32>,
    dehumidifier: bool,
    position: i32,
    printer_model: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PlaceCard {
    id: Uuid,
    name: String,
    kind: String,
    /// For a shelf or cabinet, how many columns stand side by side and how many rows each has.
    columns: Option<i32>,
    rows: Option<i32>,
    /// Whether a cabinet has an active dehumidifier.
    dehumidifier: bool,
    position: i32,
    /// For a printer place, the printer's model as the workshop knows it.
    printer_model: Option<String>,
    /// For a dryer, when its latest drying run started.
    last_dried: Option<DateTime<Utc>>,
    spools: Vec<Chip>,
}

fn chip(row: &Row, catalog: &Catalog) -> Result<Chip, filament::catalog::Error> {
    let found = entry_of(catalog, row.color_id.as_deref())?;
    Ok(Chip {
        id: row.id,
        number: row.number,
        color: found.as_ref().map(|entry| ColorName::from(&entry.color)),
        filament: found
            .as_ref()
            .map(|entry| FilamentName::from(&entry.filament)),
        remaining_grams: row.remaining_grams,
        starting_grams: row.starting_grams,
        running_low: running_low(row.remaining_grams, row.starting_grams),
        column: row.spot_column,
        row: row.spot_row,
        home: row.home_path.clone(),
    })
}

/// Adds a place for each workshop printer that has none, and follows a printer's new name.
pub async fn sync_printers(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into places (id, kind, name, printer_id) \
         select gen_random_uuid(), 'printer', pr.name, pr.id from printers pr \
         where not exists (select 1 from places p where p.printer_id = pr.id) \
         on conflict (printer_id) where printer_id is not null do nothing",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "update places p set name = pr.name from printers pr \
         where p.printer_id = pr.id and p.name <> pr.name",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Every place in your order, then by name. A printer the workshop no longer has is left out
/// once nothing is in it.
async fn place_rows(pool: &PgPool) -> Result<Vec<PlaceRow>, sqlx::Error> {
    sqlx::query_as(
        "select p.id, coalesce(pr.name, p.name) as name, p.kind, p.column_count, p.row_count, \
         p.dehumidifier, p.position, pr.model as printer_model \
         from places p left join printers pr on pr.id = p.printer_id \
         where p.kind in ('shelf', 'cabinet', 'dryer', 'printer') \
         and (p.printer_id is null or pr.id is not null \
              or exists (select 1 from spools s where s.place_id = p.id and s.archived_at is null)) \
         order by p.position, lower(p.name), p.id",
    )
    .fetch_all(pool)
    .await
}

/// Places with the spools in each, and the spools in none.
pub async fn overview(State(state): State<AppState>) -> Result<Response, Failure> {
    sync_printers(&state.pool).await?;
    let places = place_rows(&state.pool).await?;
    let last_dried = drying::last_dried(&state.pool).await?;
    let mut by_place: HashMap<Uuid, Vec<Chip>> = HashMap::new();
    let mut not_placed = Vec::new();
    for row in rows(&state.pool).await? {
        let chip = chip(&row, &state.catalog)?;
        match row.place_id {
            Some(place) => by_place.entry(place).or_default().push(chip),
            None => not_placed.push(chip),
        }
    }
    let places: Vec<PlaceCard> = places
        .into_iter()
        .map(|place| PlaceCard {
            spools: by_place.remove(&place.id).unwrap_or_default(),
            last_dried: last_dried.get(&place.id).copied(),
            id: place.id,
            name: place.name,
            kind: place.kind,
            columns: place.column_count,
            rows: place.row_count,
            dehumidifier: place.dehumidifier,
            position: place.position,
            printer_model: place.printer_model,
        })
        .collect();
    Ok(Json(json!({ "places": places, "not_placed": not_placed })).into_response())
}

#[derive(Debug, sqlx::FromRow)]
struct OnePlace {
    id: Uuid,
    name: String,
    kind: String,
    column_count: Option<i32>,
    row_count: Option<i32>,
    dehumidifier: bool,
}

/// One place: My spools for the spools in it.
pub async fn one(State(state): State<AppState>, Path(id): Path<Uuid>) -> Result<Response, Failure> {
    let place: Option<OnePlace> = sqlx::query_as(
        "select p.id, coalesce(pr.name, p.name) as name, p.kind, p.column_count, p.row_count, \
         p.dehumidifier from places p left join printers pr on pr.id = p.printer_id where p.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    let place = place.ok_or_else(|| Failure::NotFound("No place has that id.".to_string()))?;
    let rows: Vec<Row> = rows(&state.pool)
        .await?
        .into_iter()
        .filter(|row| row.place_id == Some(id))
        .collect();
    let shelf = shelf(rows, &state.catalog)?;
    let last_dried = drying::last_dried(&state.pool).await?.remove(&place.id);
    Ok(Json(json!({
        "place": {
            "id": place.id,
            "name": place.name,
            "kind": place.kind,
            "path": place.name,
            "columns": place.column_count,
            "rows": place.row_count,
            "dehumidifier": place.dehumidifier,
            "last_dried": last_dried,
        },
        "shelf": shelf,
    }))
    .into_response())
}
