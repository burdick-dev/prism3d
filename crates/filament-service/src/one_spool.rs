//! One spool, by the number on its label (#123 step 5.2). Archived spools are still found, so a
//! label on a used-up spool still opens it.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use chrono::DateTime;
use chrono::NaiveDate;
use chrono::Utc;
use filament::catalogue::Catalogue;
use serde::Serialize;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::my_spools::ColourName;
use crate::my_spools::FilamentName;
use crate::my_spools::Place;
use crate::my_spools::running_low;

#[derive(Debug, sqlx::FromRow)]
struct Row {
    id: Uuid,
    number: i64,
    colour_id: Option<String>,
    remaining_grams: f64,
    starting_grams: f64,
    bought_as: String,
    own_spool_grams: Option<f64>,
    bought_on: Option<NaiveDate>,
    seller: Option<String>,
    price: Option<String>,
    currency: Option<String>,
    lot: Option<String>,
    notes: Option<String>,
    added_at: DateTime<Utc>,
    archived_at: Option<DateTime<Utc>>,
    archive_reason: Option<String>,
    place_id: Option<Uuid>,
    place_name: Option<String>,
    place_kind: Option<String>,
}

#[derive(Debug, Serialize)]
struct Filament {
    #[serde(flatten)]
    name: FilamentName,
    /// g/cm³, for the length left.
    density: Option<f64>,
}

#[derive(Debug, Serialize)]
struct Spool {
    id: Uuid,
    number: i64,
    /// `None` when the colour is no longer in the catalogue; so is `filament`.
    colour: Option<ColourName>,
    filament: Option<Filament>,
    place: Option<Place>,
    remaining_grams: f64,
    starting_grams: f64,
    running_low: bool,
    bought_as: String,
    /// The empty weight of the spool it came on. A refill has none.
    own_spool_grams: Option<f64>,
    bought_on: Option<NaiveDate>,
    seller: Option<String>,
    /// Exact, as text, so a price is never rounded on the way.
    price: Option<String>,
    currency: Option<String>,
    lot: Option<String>,
    notes: Option<String>,
    added_at: DateTime<Utc>,
    archived_at: Option<DateTime<Utc>>,
    archive_reason: Option<String>,
}

pub async fn one(
    State(state): State<AppState>,
    Path(number): Path<i64>,
) -> Result<Response, Failure> {
    let row: Option<Row> = sqlx::query_as(
        "select s.id, s.number, s.catalog_id::text as colour_id, \
         s.remaining_weight_grams::float8 as remaining_grams, \
         s.starting_weight_grams::float8 as starting_grams, s.bought_as, \
         s.own_spool_weight_grams::float8 as own_spool_grams, s.bought_on, s.seller, \
         s.price::text as price, s.currency, s.lot, s.notes, s.created_at as added_at, \
         s.archived_at, s.archive_reason, p.id as place_id, p.name as place_name, \
         p.kind as place_kind \
         from spools s left join places p on p.id = s.place_id where s.number = $1",
    )
    .bind(number)
    .fetch_optional(&state.pool)
    .await?;
    Ok(match row {
        Some(row) => Json(spool(row, &state.catalogue)).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    })
}

fn spool(row: Row, catalogue: &Catalogue) -> Spool {
    let found = row.colour_id.as_deref().and_then(|id| catalogue.colour(id));
    let colour = found.map(|(_, colour)| ColourName::from(colour));
    let filament = found.map(|(filament, _)| Filament {
        name: FilamentName::from(filament),
        density: filament.density,
    });
    let place = match (row.place_id, row.place_name, row.place_kind) {
        (Some(id), Some(name), Some(kind)) => Some(Place { id, name, kind }),
        _ => None,
    };
    Spool {
        id: row.id,
        number: row.number,
        colour,
        filament,
        place,
        remaining_grams: row.remaining_grams,
        starting_grams: row.starting_grams,
        running_low: running_low(row.remaining_grams, row.starting_grams),
        bought_as: row.bought_as,
        own_spool_grams: row.own_spool_grams,
        bought_on: row.bought_on,
        seller: row.seller,
        price: row.price,
        currency: row.currency,
        lot: row.lot,
        notes: row.notes,
        added_at: row.added_at,
        archived_at: row.archived_at,
        archive_reason: row.archive_reason,
    }
}
