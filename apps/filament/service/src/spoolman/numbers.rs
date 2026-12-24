//! The numbers the Spoolman-compatible API gives vendors and filaments (ADR 0014), and the only
//! code that reads or writes `spoolman_vendors` and `spoolman_filaments`. A number is given the
//! first time a vendor or filament is shown, and kept.

use chrono::DateTime;
use chrono::Utc;
use sea_query::{
    Expr, ExprTrait, Func, FunctionCall, JoinType, OnConflict, Order, PostgresQueryBuilder, Query,
    SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgPool};

use crate::database::{Pool, query_pool};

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

/// The numbers of `rows`, placed as the values asked for, including any duplicates.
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
pub async fn vendors(pool: &Pool, brands: &[String]) -> Result<Vec<Option<Numbered>>, sqlx::Error> {
    match pool {
        Pool::Postgres(pool) => postgres_vendors(pool, brands).await,
        Pool::Sqlite(_) => sqlite_vendors(pool, brands).await,
    }
}

async fn postgres_vendors(
    pool: &PgPool,
    brands: &[String],
) -> Result<Vec<Option<Numbered>>, sqlx::Error> {
    // DISTINCT ON the same folded key as the unique index, without changing the stored spelling.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "insert into spoolman_vendors (brand) \
         select distinct on (lower(brand)) brand \
         from unnest($1::text[]) with ordinality b (brand, place) \
         order by lower(brand), place \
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
pub async fn filaments(pool: &Pool, keys: &[Value]) -> Result<Vec<Option<Numbered>>, sqlx::Error> {
    match pool {
        Pool::Postgres(pool) => postgres_filaments(pool, keys).await,
        Pool::Sqlite(_) => sqlite_filaments(pool, keys).await,
    }
}

async fn postgres_filaments(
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

/// SQLite's json_each retains the zero-based positions even when input values repeat.
fn sqlite_input(values: Value) -> FunctionCall {
    Func::cust("json_each").arg(values)
}

fn sqlite_placed(input: FunctionCall) -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("input", "key")).add(1), "place")
        .column(("saved", "number"))
        .expr_as(Expr::col(("saved", "created_at")), "registered")
        .from_function(input, "input")
        .take()
}

async fn sqlite_vendors(
    pool: &Pool,
    brands: &[String],
) -> Result<Vec<Option<Numbered>>, sqlx::Error> {
    let input = sqlite_input(serde_json::json!(brands));
    let ranked = Query::select()
        .column(("b", "value"))
        .expr_as(
            Expr::cust("row_number() over (partition by lower(b.value) order by b.key)"),
            "rank",
        )
        .from_function(input.clone(), "b")
        .take();
    let source = Query::select()
        .column("value")
        .from_subquery(ranked, "ranked")
        .and_where(Expr::col("rank").eq(1))
        .order_by_expr(Func::lower(Expr::col("value")).into(), Order::Asc)
        .take();
    let mut conflict = OnConflict::new();
    conflict.expr(Func::lower(Expr::col("brand"))).do_nothing();
    let insert = Query::insert()
        .into_table("spoolman_vendors")
        .columns(["brand"])
        .select_from(source)
        .expect("the source returns one brand for the one brand column")
        .on_conflict(conflict)
        .take();
    query_pool!(pool, insert, query_with, execute)?;
    let mut select = sqlite_placed(input);
    select.join_as(
        JoinType::InnerJoin,
        "spoolman_vendors",
        "saved",
        Func::lower(Expr::col(("saved", "brand"))).eq(Func::lower(Expr::col(("input", "value")))),
    );
    let rows = query_pool!(pool, select, query_as_with, fetch_all)?;
    Ok(placed(brands.len(), rows))
}

async fn sqlite_filaments(
    pool: &Pool,
    keys: &[Value],
) -> Result<Vec<Option<Numbered>>, sqlx::Error> {
    // Spoolman builds these keys from the same typed fields on every read. Sort objects
    // recursively so their insertion order doesn't affect the SQLite TEXT unique key.
    let encoded: Vec<_> = keys
        .iter()
        .cloned()
        .map(|mut key| {
            key.sort_all_objects();
            key.to_string()
        })
        .collect();
    let input = sqlite_input(serde_json::json!(encoded));
    let source = Query::select()
        .distinct()
        .column("value")
        .from_function(input.clone(), "k")
        // A WHERE clause disambiguates SQLite's UPSERT from a SELECT join.
        .and_where(Expr::col("value").is_not_null())
        .take();
    let insert = Query::insert()
        .into_table("spoolman_filaments")
        .columns(["key"])
        .select_from(source)
        .expect("the source returns one key for the one key column")
        .on_conflict(OnConflict::column("key").do_nothing().to_owned())
        .take();
    query_pool!(pool, insert, query_with, execute)?;
    let mut select = sqlite_placed(input);
    select.join_as(
        JoinType::InnerJoin,
        "spoolman_filaments",
        "saved",
        Expr::col(("saved", "key")).equals(("input", "value")),
    );
    let rows = query_pool!(pool, select, query_as_with, fetch_all)?;
    Ok(placed(keys.len(), rows))
}

#[derive(sqlx::FromRow)]
struct Kept<T> {
    #[sqlx(flatten)]
    numbered: Numbered,
    kept: T,
}

/// The filament with `number`, and the values it shows, if one was ever given it.
pub async fn filament(pool: &Pool, number: i64) -> Result<Option<(Numbered, Value)>, sqlx::Error> {
    let select = numbered("spoolman_filaments", "key", number);
    let found: Option<Kept<sqlx::types::Json<Value>>> =
        query_pool!(pool, select, query_as_with, fetch_optional)?;
    Ok(found.map(|found| (found.numbered, found.kept.0)))
}

/// The vendor with `number`, and its brand as first shown, if one was ever given it.
pub async fn vendor(pool: &Pool, number: i64) -> Result<Option<(Numbered, String)>, sqlx::Error> {
    let select = numbered("spoolman_vendors", "brand", number);
    let found: Option<Kept<String>> = query_pool!(pool, select, query_as_with, fetch_optional)?;
    Ok(found.map(|found| (found.numbered, found.kept)))
}

fn numbered(table: &'static str, column: &'static str, number: i64) -> SelectStatement {
    Query::select()
        .column("number")
        .expr_as(Expr::col("created_at"), "registered")
        .expr_as(Expr::col(column), "kept")
        .from(table)
        .and_where(Expr::col("number").eq(number))
        .take()
}

/// The highest filament and vendor numbers given so far, 0 for none: a number above them is one
/// given since.
pub async fn latest(pool: &Pool) -> Result<(i64, i64), sqlx::Error> {
    let highest = |table| {
        Query::select()
            .expr(Func::coalesce([
                Func::max(Expr::col("number")).into(),
                Expr::Constant(0.into()),
            ]))
            .from(table)
            .take()
    };
    query_pool!(
        pool,
        Query::select()
            .expr(highest("spoolman_filaments"))
            .expr(highest("spoolman_vendors")),
        query_as_with,
        fetch_one
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn sqlite() -> Pool {
        let pool = Pool::Sqlite(
            sqlx::sqlite::SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("in-memory owner"),
        );
        pool.migrate().await.expect("owner schema");
        pool
    }

    #[tokio::test]
    async fn sqlite_vendors_keep_the_first_spelling_and_return_every_input_position() {
        let pool = sqlite().await;
        let brands = ["Makers", "Another", "MAKERS"].map(str::to_owned);
        let numbers = vendors(&pool, &brands).await.expect("numbered brands");
        let [Some(makers), Some(another), Some(repeated)] = numbers.as_slice() else {
            panic!("numbers for all three positions: {numbers:?}");
        };
        assert_eq!(makers, repeated);
        assert_ne!(makers.number, another.number);
        assert_eq!(
            vendor(&pool, makers.number)
                .await
                .expect("registered brand"),
            Some((*makers, String::from("Makers")))
        );
        assert_eq!(
            vendors(&pool, &["makers".to_owned()])
                .await
                .expect("existing number"),
            [Some(*makers)]
        );
    }

    #[tokio::test]
    async fn sqlite_filament_numbers_ignore_object_order_and_return_duplicate_positions() {
        let pool = sqlite().await;
        let key = serde_json::json!({ "material": "PETG", "density": 1.25 });
        let other = serde_json::json!({ "material": "PLA", "density": 1.25 });
        let reordered = serde_json::json!({ "density": 1.25, "material": "PETG" });
        let numbers = filaments(&pool, &[key.clone(), other, reordered])
            .await
            .expect("numbered filaments");
        let [Some(original), Some(other), Some(repeated)] = numbers.as_slice() else {
            panic!("numbers for all three positions: {numbers:?}");
        };
        assert_eq!(original, repeated);
        assert_ne!(original.number, other.number);
        assert_eq!(
            filament(&pool, original.number)
                .await
                .expect("registered filament"),
            Some((*original, key))
        );
    }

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
