//! The numbers the Spoolman-compatible API gives vendors and filaments (ADR 0014), and the only
//! code that reads or writes `spoolman_vendors` and `spoolman_filaments`. A number is given the
//! first time a vendor or filament is shown, and kept.

use std::collections::HashMap;

use chrono::DateTime;
use chrono::Utc;
use serde_json::Value;
use sqlx::PgPool;

/// A vendor's or filament's number, and when it was first shown, as Spoolman's `registered`.
#[derive(Debug, Clone, Copy, PartialEq, sqlx::FromRow)]
pub struct Numbered {
    pub number: i64,
    pub registered: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct Keyed<K> {
    key: K,
    #[sqlx(flatten)]
    numbered: Numbered,
}

/// The number of each brand, given now to any that has none, keyed by the brand in lower case.
pub async fn vendors(
    pool: &PgPool,
    brands: &[String],
) -> Result<HashMap<String, Numbered>, sqlx::Error> {
    sqlx::query(
        "insert into spoolman_vendors (brand) select distinct on (lower(b)) b from unnest($1::text[]) b \
         on conflict (lower(brand)) do nothing",
    )
    .bind(brands)
    .execute(pool)
    .await?;
    let rows: Vec<Keyed<String>> = sqlx::query_as(
        "select lower(brand) as key, number, created_at as registered from spoolman_vendors \
         where lower(brand) = any(select lower(b) from unnest($1::text[]) b)",
    )
    .bind(brands)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.key, row.numbered))
        .collect())
}

/// The number of each filament key, given now to any that has none, keyed by the key as text.
pub async fn filaments(
    pool: &PgPool,
    keys: &[Value],
) -> Result<HashMap<String, Numbered>, sqlx::Error> {
    let keys: Vec<sqlx::types::Json<&Value>> = keys.iter().map(sqlx::types::Json).collect();
    sqlx::query(
        "insert into spoolman_filaments (key) select distinct k from unnest($1::jsonb[]) k \
         on conflict (key) do nothing",
    )
    .bind(&keys)
    .execute(pool)
    .await?;
    let rows: Vec<Keyed<sqlx::types::Json<Value>>> = sqlx::query_as(
        "select key, number, created_at as registered from spoolman_filaments \
         where key = any($1::jsonb[])",
    )
    .bind(&keys)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.key.0.to_string(), row.numbered))
        .collect())
}
