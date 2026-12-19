//! What the public API reads about spools (ADR 0021): each spool's row, its tags and its last
//! drying run, from one snapshot. [`super::spools`] shapes them as the contract's `Spool`.

use std::collections::HashMap;

use chrono::DateTime;
use chrono::NaiveDate;
use chrono::Utc;
use sqlx::PgPool;
use sqlx::types::Json;
use uuid::Uuid;

use crate::details::Stored;
use crate::details::stored;

#[derive(Debug, sqlx::FromRow)]
pub struct Row {
    pub id: Uuid,
    pub number: i64,
    pub code: String,
    pub details: Json<Stored>,
    pub color_id: Option<String>,
    pub remaining_grams: f64,
    pub starting_grams: f64,
    pub bought_as: String,
    /// What it weighs empty: the spool it was bought on, else the reusable spool it is on.
    pub empty_grams: Option<f64>,
    pub bought_on: Option<NaiveDate>,
    pub seller: Option<String>,
    pub order_number: Option<String>,
    pub price: Option<String>,
    pub currency: Option<String>,
    pub lot: Option<String>,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub archived_at: Option<DateTime<Utc>>,
    pub removed_at: Option<DateTime<Utc>>,
    /// Bought but not yet received.
    pub on_order: bool,
    pub place_code: Option<String>,
    pub place_name: Option<String>,
    pub spot_column: Option<i32>,
    pub spot_row: Option<i32>,
    pub position: Option<i32>,
    pub home_code: Option<String>,
    pub home_name: Option<String>,
    pub home_column: Option<i32>,
    pub home_row: Option<i32>,
}

/// A tag on the spool now. A released tag is no longer the spool's, so it is not read.
#[derive(Debug, sqlx::FromRow)]
pub struct Tag {
    pub id: Uuid,
    pub kind: String,
    pub value: String,
    pub added_at: DateTime<Utc>,
}

/// The spool's most recent drying run.
#[derive(Debug, sqlx::FromRow)]
pub struct Drying {
    pub id: Uuid,
    pub started_at: DateTime<Utc>,
    pub duration_seconds: Option<i64>,
    pub temperature_celsius: Option<i32>,
    pub place_code: Option<String>,
    pub place_name: Option<String>,
}

/// A spool with what belongs to it.
pub struct Read {
    pub row: Row,
    pub tags: Vec<Tag>,
    pub drying: Option<Drying>,
}

#[derive(sqlx::FromRow)]
struct Related<T> {
    spool_id: Uuid,
    #[sqlx(flatten)]
    row: T,
}

/// The spools with these codes, in the order of `codes`, from one snapshot.
pub async fn read(pool: &PgPool, codes: &[String]) -> Result<Vec<Read>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("set transaction isolation level repeatable read, read only")
        .execute(&mut *tx)
        .await?;
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "select s.id, s.number, s.code, ",
        stored!(),
        " as details, s.catalog_id::text as color_id, \
         s.remaining_weight_grams::float8 as remaining_grams, \
         s.starting_weight_grams::float8 as starting_grams, s.bought_as, \
         coalesce(s.own_spool_weight_grams, r.empty_weight_grams)::float8 as empty_grams, \
         s.bought_on, s.seller, s.order_number, s.price::text as price, s.currency, s.lot, \
         s.notes, s.created_at, s.archived_at, s.removed_at, s.on_order, \
         greatest(s.created_at, (select max(e.created_at) from spool_events e \
         where e.spool_id = s.id)) as updated_at, \
         p.code as place_code, place_name(p.name, p.label, pr.name) as place_name, \
         s.spot_column, s.spot_row, s.position, h.code as home_code, h.name as home_name, \
         s.home_column, s.home_row \
         from spools s left join places p on p.id = s.place_id and p.kind <> 'used' \
         left join printers pr on pr.id = p.printer_id \
         left join places h on h.id = s.home_place_id \
         left join reusable_spool_types r on r.id = s.reusable_spool_type_id \
         where s.code = any($1)",
    ))
    .bind(codes)
    .fetch_all(&mut *tx)
    .await?;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let tags: Vec<Related<Tag>> = sqlx::query_as(
        "select spool_id, id, kind, value, created_at as added_at from spool_tags \
         where spool_id = any($1) and released_at is null order by spool_id, created_at, id",
    )
    .bind(&ids)
    .fetch_all(&mut *tx)
    .await?;
    let drying: Vec<Related<Drying>> = sqlx::query_as(
        "select distinct on (d.spool_id) d.spool_id, e.id, e.started_at, e.duration_seconds, \
         e.temperature_celsius, p.code as place_code, \
         place_name(p.name, p.label, pr.name) as place_name \
         from drying_entry_spools d join drying_entries e on e.id = d.drying_entry_id \
         left join places p on p.id = e.place_id left join printers pr on pr.id = p.printer_id \
         where d.spool_id = any($1) order by d.spool_id, e.started_at desc, e.id desc",
    )
    .bind(&ids)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let mut tags = grouped(tags);
    let mut drying: HashMap<Uuid, Drying> = drying
        .into_iter()
        .map(|related| (related.spool_id, related.row))
        .collect();
    let mut by_code: HashMap<String, Row> = rows
        .into_iter()
        .map(|row| (row.code.clone(), row))
        .collect();
    Ok(codes
        .iter()
        .filter_map(|code| by_code.remove(code))
        .map(|row| Read {
            tags: tags.remove(&row.id).unwrap_or_default(),
            drying: drying.remove(&row.id),
            row,
        })
        .collect())
}

fn grouped<T>(rows: Vec<Related<T>>) -> HashMap<Uuid, Vec<T>> {
    let mut grouped: HashMap<Uuid, Vec<T>> = HashMap::new();
    for Related { spool_id, row } in rows {
        grouped.entry(spool_id).or_default().push(row);
    }
    grouped
}

/// What a list of spools is filtered by. A filter left out keeps every spool.
pub struct Filter<'a> {
    pub state: Option<&'a str>,
    pub place: Option<String>,
    pub color_id: Option<&'a str>,
    /// Compared without regard to case with the material shown: the spool's edit, else its copy.
    pub material: Option<&'a str>,
    /// A tag's letters and digits in upper case, as tags are compared.
    pub tag: Option<String>,
    /// Whether removed spools are kept too.
    pub removed: bool,
}

/// The codes of the spools `filter` keeps, newest first.
pub async fn codes(pool: &PgPool, filter: &Filter<'_>) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "select s.code from spools s \
         left join places p on p.id = s.place_id and p.kind <> 'used' \
         where ($1::text is null \
             or (case when s.on_order then 'on_order' when s.archived_at is null then 'in_stock' \
             else 'used_up' end) = $1) \
         and ($2::text is null or p.code = $2) \
         and ($3::text is null or lower(s.catalog_id::text) = lower($3)) \
         and ($4::text is null or exists (select 1 from spool_tags t where t.spool_id = s.id \
             and t.released_at is null \
             and upper(regexp_replace(t.value, '[^0-9A-Za-z]', '', 'g')) = $4)) \
         and ($5::text is null or lower(btrim(coalesce(s.details_edited ->> 'filament.material', \
             s.details -> 'filament' ->> 'material'))) = lower(btrim($5))) \
         and ($6 or s.removed_at is null) \
         order by s.created_at desc, s.number desc",
    )
    .bind(filter.state)
    .bind(&filter.place)
    .bind(filter.color_id)
    .bind(&filter.tag)
    .bind(filter.material)
    .bind(filter.removed)
    .fetch_all(pool)
    .await
}
