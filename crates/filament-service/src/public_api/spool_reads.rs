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

mod store;
pub use store::codes;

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
    // Spool rows, tags, and drying must all see the same read-only snapshot.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query("set transaction isolation level repeatable read, read only")
        .execute(&mut *tx)
        .await?;
    let rows = store::rows(&mut tx, codes).await?;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let tags = store::tags(&mut tx, &ids).await?;
    let drying = store::drying(&mut tx, &ids).await?;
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
