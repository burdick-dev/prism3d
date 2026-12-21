//! My spools: the spools you have, grouped by filament (#123 step 5.2). Archived spools are not
//! listed or counted. Names, colors and materials are each spool's own copy of the catalog; a
//! spool without one, whose color no loaded catalog has had, is still listed, under no filament.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::response::Response;
use chrono::DateTime;
use chrono::Utc;
use filament::catalog::Catalog;
use filament::catalog::ColorEntry;
use filament::catalog::Drying;
use filament::catalog::Entry;
use filament::catalog::FilamentEntry;
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details::Stored;
use crate::details::entry;
use crate::details::stored;
use crate::printer_moves;

/// A spool is running low below this share of its starting weight.
const RUNNING_LOW: f64 = 0.25;

/// A spool as the list reads it from the database.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Row {
    pub id: Uuid,
    pub code: String,
    /// Its copy of the catalog and the values edited on it.
    pub details: sqlx::types::Json<Stored>,
    pub remaining_grams: f64,
    pub starting_grams: f64,
    /// Its place's id, which only the service reads, and code, which names it in answers.
    pub place_id: Option<Uuid>,
    pub place_code: Option<String>,
    pub place_name: Option<String>,
    pub place_kind: Option<String>,
    pub place_path: Option<String>,
    pub spot_column: Option<i32>,
    pub spot_row: Option<i32>,
    pub position: Option<i32>,
    pub has_rfid: bool,
    /// Where it goes back to, as a person reads it, when it has a home.
    pub home_path: Option<String>,
    /// For a spool in no place whose last move took it out of one, that place and spot as a
    /// person reads them, and when.
    pub left_from: Option<String>,
    pub left_at: Option<DateTime<Utc>>,
    /// Where and in which order it was purchased, which the search also looks in.
    pub seller: Option<String>,
    pub order_number: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Place {
    pub code: String,
    pub name: String,
    pub kind: String,
    /// The place and the spot as a person reads them: "Cube shelf, column 3, row 1", or
    /// "H2D A, position 3".
    pub path: String,
    /// The spool's column and row on a shelf or cabinet, when it has a spot.
    pub column: Option<i32>,
    pub row: Option<i32>,
    /// The spool's position in an AMS, when it has one.
    pub position: Option<i32>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct ColorName {
    pub id: String,
    pub name: String,
    pub hex: Option<String>,
    pub hexes: Vec<String>,
    /// How far light passes through, for HueForge.
    pub transmission_distance: Option<f64>,
}

impl From<&ColorEntry> for ColorName {
    fn from(color: &ColorEntry) -> Self {
        Self {
            id: color.id.clone(),
            name: color.name.clone(),
            hex: color.hex.clone(),
            hexes: color.hexes.clone(),
            transmission_distance: color.transmission_distance,
        }
    }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Spool {
    pub id: Uuid,
    pub code: String,
    /// `None` while it has no copy of a catalog color.
    pub color: Option<ColorName>,
    pub place: Option<Place>,
    pub remaining_grams: f64,
    pub starting_grams: f64,
    pub running_low: bool,
    pub seller: Option<String>,
    pub order_number: Option<String>,
    /// For a spool whose filament is still to be chosen, the name the seller gave it.
    pub to_choose: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct FilamentName {
    pub id: String,
    pub brand: String,
    pub name: String,
    pub material: String,
    pub diameters: Vec<f64>,
    /// How the catalog says to dry it, for Record drying's suggestion.
    pub drying: Option<Drying>,
}

impl From<&FilamentEntry> for FilamentName {
    fn from(filament: &FilamentEntry) -> Self {
        Self {
            id: filament.id.clone(),
            brand: filament.brand.clone(),
            name: filament.name.clone(),
            material: filament.material.clone(),
            diameters: filament.diameters.clone(),
            drying: filament.drying,
        }
    }
}

/// One filament's spools. `filament` is `None` for spools without a copy of a catalog color:
/// those whose filament is still to be chosen, `to_choose`, and those whose color left the
/// catalog, each a group of their own.
#[derive(Debug, PartialEq, Serialize)]
pub struct Group {
    pub filament: Option<FilamentName>,
    pub to_choose: bool,
    pub spools: Vec<Spool>,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Counts {
    pub spools: usize,
    pub in_printers: usize,
    pub drying: usize,
    pub running_low: usize,
    /// Used up and archived spools, which the rest of the counts leave out.
    pub used_up: usize,
    /// Spools bought but not yet received, which the rest of the counts leave out too.
    pub on_order: usize,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Shelf {
    pub attribution: Option<String>,
    pub counts: Counts,
    pub groups: Vec<Group>,
}

/// Whether a spool with this much left of its starting weight is running low.
pub fn running_low(remaining: f64, starting: f64) -> bool {
    starting > 0.0 && remaining < starting * RUNNING_LOW
}

/// Groups `rows` by filament, in the order brand then name, with each group's spools in the order
/// of `rows`. Spools without a copy come last, those whose filament is to be chosen first. The
/// credit is the catalog's.
pub fn shelf(rows: Vec<Row>, catalog: &Catalog) -> Shelf {
    let mut counts = Counts::default();
    let mut known: BTreeMap<(String, String, String), Group> = BTreeMap::new();
    let mut to_choose = Vec::new();
    let mut unknown = Vec::new();
    for row in rows {
        let entry = entry(&row.details);
        let spool = spool(&row, entry.as_ref());
        counts.spools += 1;
        counts.in_printers += usize::from(matches!(
            row.place_kind.as_deref(),
            Some("ams" | "external")
        ));
        counts.drying += usize::from(row.place_kind.as_deref() == Some("dryer"));
        counts.running_low += usize::from(spool.running_low);
        match entry {
            Some(Entry { filament, .. }) => {
                let key = (
                    filament.brand.to_lowercase(),
                    filament.name.to_lowercase(),
                    filament.id.clone(),
                );
                known
                    .entry(key)
                    .or_insert_with(|| Group {
                        filament: Some(FilamentName::from(&filament)),
                        to_choose: false,
                        spools: Vec::new(),
                    })
                    .spools
                    .push(spool);
            }
            None if spool.to_choose.is_some() => to_choose.push(spool),
            None => unknown.push(spool),
        }
    }
    let mut groups: Vec<Group> = known.into_values().collect();
    for (to_choose, spools) in [(true, to_choose), (false, unknown)] {
        if !spools.is_empty() {
            groups.push(Group {
                filament: None,
                to_choose,
                spools,
            });
        }
    }
    Shelf {
        attribution: catalog.attribution().map(str::to_string),
        counts,
        groups,
    }
}

fn spool(row: &Row, entry: Option<&Entry>) -> Spool {
    let color = entry.map(|entry| ColorName::from(&entry.color));
    let place = match (
        &row.place_code,
        &row.place_name,
        &row.place_kind,
        &row.place_path,
    ) {
        (Some(code), Some(name), Some(kind), Some(path)) => Some(Place {
            code: code.clone(),
            name: name.clone(),
            kind: kind.clone(),
            path: path.clone(),
            column: row.spot_column,
            row: row.spot_row,
            position: row.position,
        }),
        _ => None,
    };
    Spool {
        id: row.id,
        code: row.code.clone(),
        color,
        place,
        remaining_grams: row.remaining_grams,
        starting_grams: row.starting_grams,
        running_low: running_low(row.remaining_grams, row.starting_grams),
        seller: row.seller.clone(),
        order_number: row.order_number.clone(),
        to_choose: row.details.0.to_choose(),
    }
}

/// The spools you have, archived spools and spools on order left out, in the order they were
/// added.
pub async fn rows(pool: &PgPool) -> Result<Vec<Row>, sqlx::Error> {
    sqlx::query_as(concat!(
        "select s.id, s.code, ",
        stored!(),
        " as details, s.remaining_weight_grams::float8 as remaining_grams, \
         s.starting_weight_grams::float8 as starting_grams, \
         p.id as place_id, p.code as place_code, place_name(p.name, p.label, pr.name) as place_name, \
         p.kind as place_kind, spot_text(place_name(p.name, p.label, pr.name), p.column_count, \
         p.row_count, s.spot_column, s.spot_row, s.position) as place_path, \
         s.spot_column, s.spot_row, s.position, \
         exists (select 1 from spool_tags t where t.spool_id = s.id and t.kind <> 'nfc' \
                 and t.released_at is null) as has_rfid, \
         spot_text(h.name, h.column_count, h.row_count, s.home_column, s.home_row, null) as home_path, \
         m.left_from, m.left_at, s.seller, s.order_number \
         from spools s left join places p on p.id = s.place_id \
         left join places h on h.id = s.home_place_id \
         left join printers pr on pr.id = p.printer_id \
         left join lateral (select l.detail->>'from' as left_from, s.placed_at as left_at \
             from (select e.detail from spool_events e \
                   where e.spool_id = s.id and e.kind = 'moved' \
                   order by e.position desc limit 1) l \
             where l.detail->>'to' is null) m on s.place_id is null \
         where s.archived_at is null and not s.on_order order by s.number",
    ))
    .fetch_all(pool)
    .await
}

/// Guest reads use the last committed reports from the background watcher.
/// Never reconcile a printer or expose purchase fields on their behalf.
pub async fn visible_rows(
    pool: &PgPool,
    access: crate::access::Inventory,
) -> Result<Vec<Row>, Failure> {
    if access.can_edit {
        printer_moves::apply(pool).await?;
    }
    let mut rows = rows(pool).await?;
    if !access.can_edit {
        for row in &mut rows {
            row.seller = None;
            row.order_number = None;
        }
    }
    Ok(rows)
}

pub async fn list(
    State(state): State<AppState>,
    axum::Extension(access): axum::Extension<crate::access::Inventory>,
) -> Result<Response, Failure> {
    let rows = visible_rows(&state.pool, access).await?;
    let mut shelf = shelf(rows, &state.catalog);
    let (used_up, on_order): (i64, i64) = sqlx::query_as(
        "select count(*) filter (where archived_at is not null and removed_at is null), \
         count(*) filter (where on_order) from spools",
    )
    .fetch_one(&state.pool)
    .await?;
    shelf.counts.used_up = usize::try_from(used_up).unwrap_or_default();
    shelf.counts.on_order = usize::try_from(on_order).unwrap_or_default();
    Ok(Json(shelf).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spool_is_running_low_below_a_quarter_of_what_it_started_with() {
        assert!(running_low(249.0, 1000.0));
        assert!(!running_low(250.0, 1000.0), "a quarter is not yet low");
        assert!(!running_low(1000.0, 1000.0));
        assert!(running_low(0.0, 1000.0));
    }

    #[test]
    fn a_spool_that_started_with_nothing_is_never_running_low() {
        assert!(!running_low(0.0, 0.0));
    }
}
