//! The numbers the Spoolman-compatible API gives vendors and filaments (ADR 0014), and the only
//! code that reads or writes `spoolman_vendors` and `spoolman_filaments`. A number is given the
//! first time a vendor or filament is shown, and kept.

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
struct Placed {
    place: i64,
    #[sqlx(flatten)]
    numbered: Numbered,
}

/// The numbers of `rows`, placed as the values asked for: Postgres matches each value to its row,
/// so a key is compared as jsonb and a brand as its SQL `lower()`, never as Rust text.
fn placed(count: usize, rows: Vec<Placed>) -> Vec<Option<Numbered>> {
    let mut numbers = vec![None; count];
    for row in rows {
        if let Some(slot) = usize::try_from(row.place - 1)
            .ok()
            .and_then(|place| numbers.get_mut(place))
        {
            *slot = Some(row.numbered);
        }
    }
    numbers
}

/// The number of each brand, in order, given now to any that has none; case is ignored.
pub async fn vendors(
    pool: &PgPool,
    brands: &[String],
) -> Result<Vec<Option<Numbered>>, sqlx::Error> {
    sqlx::query(
        "insert into spoolman_vendors (brand) select distinct on (lower(b)) b from unnest($1::text[]) b \
         on conflict (lower(brand)) do nothing",
    )
    .bind(brands)
    .execute(pool)
    .await?;
    let rows: Vec<Placed> = sqlx::query_as(
        "select b.place, v.number, v.created_at as registered \
         from unnest($1::text[]) with ordinality b (brand, place) \
         join spoolman_vendors v on lower(v.brand) = lower(b.brand)",
    )
    .bind(brands)
    .fetch_all(pool)
    .await?;
    Ok(placed(brands.len(), rows))
}

/// The number of each filament key, in order, given now to any that has none.
pub async fn filaments(
    pool: &PgPool,
    keys: &[Value],
) -> Result<Vec<Option<Numbered>>, sqlx::Error> {
    let keys: Vec<sqlx::types::Json<&Value>> = keys.iter().map(sqlx::types::Json).collect();
    sqlx::query(
        "insert into spoolman_filaments (key) select distinct k from unnest($1::jsonb[]) k \
         on conflict (key) do nothing",
    )
    .bind(&keys)
    .execute(pool)
    .await?;
    let rows: Vec<Placed> = sqlx::query_as(
        "select k.place, f.number, f.created_at as registered \
         from unnest($1::jsonb[]) with ordinality k (key, place) \
         join spoolman_filaments f on f.key = k.key",
    )
    .bind(&keys)
    .fetch_all(pool)
    .await?;
    Ok(placed(keys.len(), rows))
}

#[derive(sqlx::FromRow)]
struct Kept<T> {
    #[sqlx(flatten)]
    numbered: Numbered,
    kept: T,
}

/// The filament with `number`, and the values it shows, if one was ever given it.
pub async fn filament(
    pool: &PgPool,
    number: i64,
) -> Result<Option<(Numbered, Value)>, sqlx::Error> {
    let found: Option<Kept<sqlx::types::Json<Value>>> = sqlx::query_as(
        "select number, created_at as registered, key as kept from spoolman_filaments \
         where number = $1",
    )
    .bind(number)
    .fetch_optional(pool)
    .await?;
    Ok(found.map(|found| (found.numbered, found.kept.0)))
}

/// The vendor with `number`, and its brand as first shown, if one was ever given it.
pub async fn vendor(pool: &PgPool, number: i64) -> Result<Option<(Numbered, String)>, sqlx::Error> {
    let found: Option<Kept<String>> = sqlx::query_as(
        "select number, created_at as registered, brand as kept from spoolman_vendors \
         where number = $1",
    )
    .bind(number)
    .fetch_optional(pool)
    .await?;
    Ok(found.map(|found| (found.numbered, found.kept)))
}

/// The highest filament and vendor numbers given so far, 0 for none: a number above them is one
/// given since.
pub async fn latest(pool: &PgPool) -> Result<(i64, i64), sqlx::Error> {
    sqlx::query_as(
        "select (select coalesce(max(number), 0) from spoolman_filaments), \
         (select coalesce(max(number), 0) from spoolman_vendors)",
    )
    .fetch_one(pool)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_placed_as_the_values_were_asked_for() {
        let at = |number| Numbered {
            number,
            registered: DateTime::UNIX_EPOCH,
        };
        let rows = vec![
            Placed {
                place: 3,
                numbered: at(7),
            },
            Placed {
                place: 1,
                numbered: at(5),
            },
            Placed {
                place: 9,
                numbered: at(1),
            },
        ];
        assert_eq!(placed(3, rows), [Some(at(5)), None, Some(at(7))]);
    }
}
