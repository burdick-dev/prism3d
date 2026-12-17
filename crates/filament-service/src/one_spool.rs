//! One spool, by the code on its label (#123 step 5.2), with what it sits on and its history
//! (step 5.3). Archived spools are still found, so a label on a used-up spool still opens it.

use std::collections::HashMap;

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use chrono::DateTime;
use chrono::NaiveDate;
use chrono::Utc;
use filament::details::Details;
use filament::details::MeasurementDetails;
use filament::spool_code::SpoolCode;
use serde::Serialize;
use sqlx::PgConnection;
use sqlx::PgPool;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::ams_drying;
use crate::details::Stored;
use crate::details::stored;
use crate::drying;
use crate::drying::Run;
use crate::my_spools::ColorName;
use crate::my_spools::FilamentName;
use crate::my_spools::Place;
use crate::my_spools::running_low;
use crate::print_usage;
use crate::printer_moves;
use crate::recent_prints;
use crate::recent_prints::Print;

#[derive(Debug, sqlx::FromRow)]
struct Row {
    id: Uuid,
    code: String,
    details: sqlx::types::Json<Stored>,
    custom: bool,
    remaining_grams: f64,
    starting_grams: f64,
    bought_as: String,
    own_spool_grams: Option<f64>,
    bought_on: Option<NaiveDate>,
    seller: Option<String>,
    order_number: Option<String>,
    price: Option<String>,
    currency: Option<String>,
    lot: Option<String>,
    notes: Option<String>,
    added_at: DateTime<Utc>,
    archived_at: Option<DateTime<Utc>>,
    archive_reason: Option<String>,
    place_code: Option<String>,
    place_name: Option<String>,
    place_kind: Option<String>,
    place_path: Option<String>,
    spot_column: Option<i32>,
    spot_row: Option<i32>,
    position: Option<i32>,
    home_code: Option<String>,
    home_path: Option<String>,
    home_column: Option<i32>,
    home_row: Option<i32>,
    reusable_id: Option<Uuid>,
    reusable_name: Option<String>,
    reusable_grams: Option<f64>,
}

/// Where a spool goes back to: the last shelf, rack or box it sat in.
#[derive(Debug, Serialize)]
pub struct Home {
    code: String,
    path: String,
    /// The spot in it, when the home has one.
    column: Option<i32>,
    row: Option<i32>,
}

/// What the filament sits on now. A refill that has not gone on a spool has none.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Holder {
    /// The spool it was bought on.
    Own { empty_grams: f64 },
    /// A reusable spool type.
    Reusable {
        id: Uuid,
        name: String,
        empty_grams: f64,
    },
}

/// One change in the spool's history.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Event {
    pub kind: String,
    pub detail: serde_json::Value,
    pub at: DateTime<Utc>,
}

/// An NFC or Bambu RFID tag on the spool. A released one stays listed, free for another spool.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Tag {
    pub id: Uuid,
    /// `nfc` or `bambu_rfid`.
    pub kind: String,
    pub value: String,
    pub added_at: DateTime<Utc>,
    pub released_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize)]
struct Filament {
    #[serde(flatten)]
    name: FilamentName,
    /// g/cm³, for the length left.
    density: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct Spool {
    id: Uuid,
    code: String,
    /// A custom spool: linked to no catalog color, its values its own.
    custom: bool,
    /// `None` while it has no copy of a catalog color; so is `filament`.
    color: Option<ColorName>,
    filament: Option<Filament>,
    /// Its filament's data sheet results, from its copy, with the values edited on it.
    datasheet: Vec<MeasurementDetails>,
    place: Option<Place>,
    /// The shelf it goes back to when it comes out of an AMS, an external holder or a dryer.
    home: Option<Home>,
    remaining_grams: f64,
    starting_grams: f64,
    running_low: bool,
    bought_as: String,
    holder: Option<Holder>,
    bought_on: Option<NaiveDate>,
    seller: Option<String>,
    order_number: Option<String>,
    /// Exact, as text, so a price is never rounded on the way.
    price: Option<String>,
    currency: Option<String>,
    lot: Option<String>,
    notes: Option<String>,
    added_at: DateTime<Utc>,
    archived_at: Option<DateTime<Utc>>,
    archive_reason: Option<String>,
    /// Oldest first. The QR label is not one: every spool has it.
    tags: Vec<Tag>,
    /// The drying runs it was in, newest first.
    drying: Vec<Run>,
    /// The prints it fed, newest first.
    prints: Vec<Print>,
    /// Oldest first.
    history: Vec<Event>,
}

pub async fn one(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
) -> Result<Response, Failure> {
    printer_moves::apply(&state.pool).await?;
    print_usage::apply(&state.pool).await?;
    ams_drying::apply(&state.pool).await?;
    Ok(match load(&state.pool, &code).await? {
        Some(spool) => Json(spool).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    })
}

/// The spool with `code`, or `None` when no spool has it.
pub async fn load(pool: &PgPool, code: &str) -> Result<Option<Spool>, Failure> {
    Ok(load_many(pool, &[code]).await?.pop())
}

/// The existing spools with these codes, once each in the order they were added, from one snapshot.
pub async fn load_many(pool: &PgPool, codes: &[&str]) -> Result<Vec<Spool>, Failure> {
    let mut tx = pool.begin().await?;
    sqlx::query("set transaction isolation level repeatable read, read only")
        .execute(&mut *tx)
        .await?;
    let rows = read_rows(&mut tx, codes).await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let mut history = by_spool(
        sqlx::query_as(
            "select spool_id, kind, detail, created_at as at from spool_events \
             where spool_id = any($1) order by spool_id, position",
        )
        .bind(&ids)
        .fetch_all(&mut *tx)
        .await?,
    );
    let mut tags = by_spool(
        sqlx::query_as(
            "select spool_id, id, kind, value, created_at as added_at, released_at from spool_tags \
             where spool_id = any($1) order by spool_id, created_at, id",
        )
        .bind(&ids)
        .fetch_all(&mut *tx)
        .await?,
    );
    let mut drying = drying::runs(&mut tx, &ids).await?;
    let mut prints = recent_prints::recent(&mut tx, &ids).await?;
    tx.commit().await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let id = row.id;
            let details = row.details.0.shown();
            let lists = Lists {
                tags: tags.remove(&id).unwrap_or_default(),
                drying: drying.remove(&id).unwrap_or_default(),
                prints: prints.remove(&id).unwrap_or_default(),
                history: history.remove(&id).unwrap_or_default(),
            };
            spool(row, details, lists)
        })
        .collect())
}

async fn read_rows(connection: &mut PgConnection, codes: &[&str]) -> Result<Vec<Row>, sqlx::Error> {
    sqlx::query_as(concat!(
        "select s.id, s.code, ",
        stored!(),
        " as details, s.catalog_id is null as custom, \
         s.remaining_weight_grams::float8 as remaining_grams, \
         s.starting_weight_grams::float8 as starting_grams, s.bought_as, \
         s.own_spool_weight_grams::float8 as own_spool_grams, s.bought_on, s.seller, s.order_number, \
         s.price::text as price, s.currency, s.lot, s.notes, s.created_at as added_at, \
         s.archived_at, s.archive_reason, p.code as place_code, \
         place_name(p.name, p.label, pr.name) as place_name, p.kind as place_kind, \
         spot_text(place_name(p.name, p.label, pr.name), p.column_count, s.spot_column, \
         s.spot_row, s.position) as place_path, \
         s.spot_column, s.spot_row, s.position, h.code as home_code, \
         spot_text(h.name, h.column_count, s.home_column, s.home_row) as home_path, \
         s.home_column, s.home_row, r.id as reusable_id, r.name as reusable_name, \
         r.empty_weight_grams::float8 as reusable_grams \
         from spools s left join places p on p.id = s.place_id \
         left join printers pr on pr.id = p.printer_id \
         left join places h on h.id = s.home_place_id \
         left join reusable_spool_types r on r.id = s.reusable_spool_type_id \
         where s.code = any($1) order by s.number",
    ))
    .bind(codes)
    .fetch_all(connection)
    .await
}

#[derive(sqlx::FromRow)]
struct Related<T> {
    spool_id: Uuid,
    #[sqlx(flatten)]
    row: T,
}

fn by_spool<T>(rows: Vec<Related<T>>) -> HashMap<Uuid, Vec<T>> {
    let mut grouped: HashMap<_, Vec<_>> = HashMap::new();
    for Related { spool_id, row } in rows {
        grouped.entry(spool_id).or_default().push(row);
    }
    grouped
}

fn holder(row: &Row) -> Option<Holder> {
    held(
        row.own_spool_grams,
        row.reusable_id,
        &row.reusable_name,
        row.reusable_grams,
    )
}

/// The spool it was bought on wins over a reusable one; a reusable one needs all its parts.
fn held(
    own_grams: Option<f64>,
    reusable_id: Option<Uuid>,
    reusable_name: &Option<String>,
    reusable_grams: Option<f64>,
) -> Option<Holder> {
    match (own_grams, reusable_id, reusable_name, reusable_grams) {
        (Some(empty_grams), _, _, _) => Some(Holder::Own { empty_grams }),
        (None, Some(id), Some(name), Some(empty_grams)) => Some(Holder::Reusable {
            id,
            name: name.clone(),
            empty_grams,
        }),
        _ => None,
    }
}

/// What the spool's other tables hold for it.
struct Lists {
    tags: Vec<Tag>,
    drying: Vec<Run>,
    prints: Vec<Print>,
    history: Vec<Event>,
}

fn spool(row: Row, details: Option<Details>, lists: Lists) -> Spool {
    let entry = details.as_ref().map(Details::entry);
    let datasheet = details
        .map(|details| details.filament.datasheet)
        .unwrap_or_default();
    let color = entry.as_ref().map(|entry| ColorName::from(&entry.color));
    let filament = entry.as_ref().map(|entry| Filament {
        name: FilamentName::from(&entry.filament),
        density: entry.filament.density,
    });
    let holder = holder(&row);
    let place = match (
        row.place_code,
        row.place_name,
        row.place_kind,
        row.place_path,
    ) {
        (Some(code), Some(name), Some(kind), Some(path)) => Some(Place {
            code,
            name,
            kind,
            path,
            column: row.spot_column,
            row: row.spot_row,
            position: row.position,
        }),
        _ => None,
    };
    let home = match (row.home_code, row.home_path) {
        (Some(code), Some(path)) => Some(Home {
            code,
            path,
            column: row.home_column,
            row: row.home_row,
        }),
        _ => None,
    };
    Spool {
        id: row.id,
        code: row.code,
        custom: row.custom,
        color,
        filament,
        datasheet,
        place,
        home,
        remaining_grams: row.remaining_grams,
        starting_grams: row.starting_grams,
        // An archived spool drops out of running low.
        running_low: row.archived_at.is_none()
            && running_low(row.remaining_grams, row.starting_grams),
        bought_as: row.bought_as,
        holder,
        bought_on: row.bought_on,
        seller: row.seller,
        order_number: row.order_number,
        price: row.price,
        currency: row.currency,
        lot: row.lot,
        notes: row.notes,
        added_at: row.added_at,
        archived_at: row.archived_at,
        archive_reason: row.archive_reason,
        tags: lists.tags,
        drying: lists.drying,
        prints: lists.prints,
        history: lists.history,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spool_sits_on_its_own_spool_before_a_reusable_one_and_a_refill_has_none() {
        let reusable = Uuid::nil();
        let name = Some("Masterspool".to_string());
        assert!(matches!(
            held(Some(250.0), Some(reusable), &name, Some(200.0)),
            Some(Holder::Own { empty_grams }) if empty_grams == 250.0
        ));
        assert!(matches!(
            held(None, Some(reusable), &name, Some(200.0)),
            Some(Holder::Reusable { empty_grams, .. }) if empty_grams == 200.0
        ));
        assert!(held(None, Some(reusable), &None, Some(200.0)).is_none());
        assert!(held(None, Some(reusable), &name, None).is_none());
        assert!(held(None, None, &None, None).is_none());
    }
}
