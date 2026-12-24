//! The numbers the Spoolman-compatible API gives vendors and filaments (ADR 0014), and the only
//! code that reads or writes `spoolman_vendors` and `spoolman_filaments`. A number is given the
//! first time a vendor or filament is shown, and kept.

use chrono::DateTime;
use chrono::Utc;
use sea_query::{Expr, ExprTrait, Func, OnConflict, PostgresQueryBuilder, Query};
use sea_query_sqlx::{SqlxBinder, SqlxValues};
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgPool};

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
    // DISTINCT ON the same folded key as the unique index, without changing the stored spelling.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "insert into spoolman_vendors (brand) select distinct on (lower(b)) b from unnest($1::text[]) b \
         on conflict (lower(brand)) do nothing",
    )
    .bind(brands)
    .execute(pool)
    .await?;
    // WITH ORDINALITY maps duplicates and case variants back to their exact input positions.
    // ast-grep-ignore: owner-handwritten-query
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
    let source = Query::select()
        .distinct()
        .column("k")
        .from_function(Func::cust("unnest").arg(Expr::val(keys.to_vec())), "k")
        .take();
    let (sql, args) = Query::insert()
        .into_table("spoolman_filaments")
        .columns(["key"])
        .select_from(source)
        .expect("the source returns one key for the one key column")
        .on_conflict(OnConflict::column("key").do_nothing().to_owned())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    let keys: Vec<sqlx::types::Json<&Value>> = keys.iter().map(sqlx::types::Json).collect();
    // WITH ORDINALITY maps matching jsonb rows back to their input positions.
    // ast-grep-ignore: owner-handwritten-query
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
    let (sql, args) = numbered("spoolman_filaments", "key", number);
    let found: Option<Kept<sqlx::types::Json<Value>>> =
        sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_optional(pool)
            .await?;
    Ok(found.map(|found| (found.numbered, found.kept.0)))
}

/// The vendor with `number`, and its brand as first shown, if one was ever given it.
pub async fn vendor(pool: &PgPool, number: i64) -> Result<Option<(Numbered, String)>, sqlx::Error> {
    let (sql, args) = numbered("spoolman_vendors", "brand", number);
    let found: Option<Kept<String>> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await?;
    Ok(found.map(|found| (found.numbered, found.kept)))
}

fn numbered(table: &'static str, column: &'static str, number: i64) -> (String, SqlxValues) {
    Query::select()
        .column("number")
        .expr_as(Expr::col("created_at"), "registered")
        .expr_as(Expr::col(column), "kept")
        .from(table)
        .and_where(Expr::col("number").eq(number))
        .build_sqlx(PostgresQueryBuilder)
}

/// The highest filament and vendor numbers given so far, 0 for none: a number above them is one
/// given since.
pub async fn latest(pool: &PgPool) -> Result<(i64, i64), sqlx::Error> {
    let highest = |table| {
        Query::select()
            .expr(Func::coalesce([
                Func::max(Expr::col("number")).into(),
                Expr::Constant(0.into()),
            ]))
            .from(table)
            .take()
    };
    let (sql, args) = Query::select()
        .expr(highest("spoolman_filaments"))
        .expr(highest("spoolman_vendors"))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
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
