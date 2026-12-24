//! Persist a sampling batch for the current printer connection only.

use chrono::{DateTime, Utc};
use sea_query::{Expr, ExprTrait, OnConflict, Order, Query};
use uuid::Uuid;

use super::{KEPT, Point, Sample};
use crate::database::{Pool, Transaction, query_pool, query_tx};
use crate::postgres::is_not_distinct_from;
use crate::printers::store::Connection;

/// Deletes a printer's samples, as when it is pointed at what may be another machine: in the same
/// transaction as that edit, after it. Its old session keeps nothing after, as `keep` waits on the
/// edit's lock and writes only for the connection the printer still has.
pub async fn clear(tx: &mut Transaction<'_>, id: Uuid) -> sqlx::Result<()> {
    let statement = Query::delete()
        .from_table("readings")
        .and_where(Expr::col("printer_id").eq(id))
        .take();
    query_tx!(tx, statement, query_with, execute).map(|_| ())
}

/// Keeps a sample's readings and deletes the printer's samples past the retention period. A
/// printer removed or pointed elsewhere meanwhile keeps nothing from this machine.
pub async fn keep(pool: &Pool, printer: &Connection, sample: Option<Sample>) {
    let Some(sample) = sample else {
        return;
    };
    let id = printer.id;
    let at = sample.at;
    let kept = keep_samples(pool, printer, sample).await;
    let pruned = prune(pool, id, at).await;
    if let Err(error) = kept.and(pruned) {
        tracing::warn!(printer = %id, %error, "readings were not kept");
    }
}

async fn prune(pool: &Pool, id: Uuid, at: i64) -> sqlx::Result<()> {
    let statement = Query::delete()
        .from_table("readings")
        .and_where(Expr::col("printer_id").eq(id))
        .and_where(Expr::col("at").lt(timestamp(at - KEPT)?))
        .take();
    query_pool!(pool, statement, query_with, execute).map(|_| ())
}

async fn keep_samples(pool: &Pool, printer: &Connection, sample: Sample) -> sqlx::Result<()> {
    if sample.readings.is_empty() {
        return Ok(());
    }
    match pool {
        Pool::Postgres(pool) => keep_postgres(pool, printer, sample).await,
        Pool::Sqlite(_) => keep_sqlite(pool, printer, sample).await,
    }
}

async fn keep_postgres(
    pool: &sqlx::PgPool,
    printer: &Connection,
    sample: Sample,
) -> sqlx::Result<()> {
    let (series, rest): (Vec<String>, Vec<(f64, Option<f64>)>) = sample
        .readings
        .into_iter()
        .map(|(key, value, target)| (key, (value, target)))
        .unzip();
    let (values, targets): (Vec<f64>, Vec<Option<f64>>) = rest.into_iter().unzip();
    // PostgreSQL's multi-array unnest zips names, values and nullable targets into one batch.
    // Keep its connection check and row lock in that statement: an edit's `clear` either
    // removes this write, or this write waits and sees the new connection.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "insert into readings (printer_id, at, series, value, target)
         select $1, to_timestamp($2::int8), series, value, target
         from unnest($3::text[], $4::float8[], $5::float8[]) as sample (series, value, target)
         where exists (select 1 from printers where id = $1 and address = $6
                       and access_token is not distinct from $7 and serial is not distinct from $8
                       for share)
         on conflict do nothing",
    )
    .bind(printer.id)
    .bind(sample.at)
    .bind(&series)
    .bind(&values)
    .bind(&targets)
    .bind(&printer.address)
    .bind(&printer.token)
    .bind(&printer.serial)
    .execute(pool)
    .await?;
    Ok(())
}

async fn keep_sqlite(pool: &Pool, printer: &Connection, sample: Sample) -> sqlx::Result<()> {
    let at = timestamp(sample.at)?;
    // The writer reservation precedes the connection check. A concurrent
    // edit either clears this batch or finishes before we check the binding.
    let mut tx = pool.begin().await?;
    let current = Query::select()
        .expr(1)
        .from("printers")
        .and_where(Expr::col("id").eq(printer.id))
        .and_where(Expr::col("address").eq(&printer.address))
        .and_where(is_not_distinct_from(
            Expr::col("access_token"),
            printer.token.as_deref(),
        ))
        .and_where(is_not_distinct_from(
            Expr::col("serial"),
            printer.serial.as_deref(),
        ))
        .take();
    let matches = Query::select().expr(Expr::exists(current)).take();
    let current: bool = query_tx!(&mut tx, matches, query_scalar_with, fetch_one)?;
    if current {
        let mut insert = Query::insert();
        insert
            .into_table("readings")
            .columns(["printer_id", "at", "series", "value", "target"])
            .on_conflict(OnConflict::new().do_nothing().to_owned());
        for (series, value, target) in sample.readings {
            insert
                .values([
                    Expr::val(printer.id),
                    Expr::val(at),
                    Expr::val(series),
                    Expr::val(value),
                    Expr::val(target),
                ])
                .expect("each reading column has one value");
        }
        query_tx!(&mut tx, insert, query_with, execute)?;
    }
    tx.commit().await
}

fn timestamp(seconds: i64) -> sqlx::Result<DateTime<Utc>> {
    DateTime::from_timestamp(seconds, 0)
        .ok_or_else(|| sqlx::Error::Protocol("readings time out of range".into()))
}

fn epoch_seconds(at: DateTime<Utc>) -> i64 {
    // Preserve PostgreSQL's numeric-to-int8 rounding, including negative ties.
    let seconds = at.timestamp();
    let fraction = at.timestamp_subsec_micros();
    seconds + i64::from(fraction > 500_000 || fraction == 500_000 && seconds >= 0)
}

/// When the printer's open job was first seen, which outlasts a restart of the service.
pub(super) async fn open_job_start(pool: &Pool, id: Uuid) -> sqlx::Result<Option<i64>> {
    let statement = Query::select()
        .column("started_at")
        .from("jobs")
        .and_where(Expr::col("printer_id").eq(id))
        .and_where(Expr::col("ended_at").is_null())
        .take();
    let at: Option<DateTime<Utc>> =
        query_pool!(pool, statement, query_scalar_with, fetch_optional)?;
    Ok(at.map(epoch_seconds))
}

pub(super) async fn samples(
    pool: &Pool,
    id: Uuid,
    key: &str,
    from: i64,
) -> sqlx::Result<Vec<Point>> {
    let statement = Query::select()
        .columns(["at", "value", "target"])
        .from("readings")
        .and_where(Expr::col("printer_id").eq(id))
        .and_where(Expr::col("series").eq(key))
        .and_where(Expr::col("at").gte(timestamp(from)?))
        .order_by("at", Order::Asc)
        .take();
    let rows: Vec<(DateTime<Utc>, f64, Option<f64>)> =
        query_pool!(pool, statement, query_as_with, fetch_all)?;
    Ok(rows
        .into_iter()
        .map(|(at, value, target)| Point {
            at: epoch_seconds(at),
            value: Some(value),
            target,
        })
        .collect())
}
