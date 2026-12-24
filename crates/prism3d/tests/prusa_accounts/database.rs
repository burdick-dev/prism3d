use chrono::{DateTime, TimeDelta, Utc};
use printer_service::{database::Pool, query_pool, query_tx};
use sea_query::{Expr, Query};

pub(super) async fn now(pool: &Pool) -> DateTime<Utc> {
    let mut tx = pool.read().await.unwrap();
    let query = Query::select().expr(tx.now()).take();
    let time = query_tx!(&mut tx, query, query_scalar_with, fetch_one).unwrap();
    tx.commit().await.unwrap();
    time
}

pub(super) async fn shifted_time(pool: &Pool, seconds: i64) -> DateTime<Utc> {
    now(pool).await + TimeDelta::seconds(seconds)
}

pub(super) async fn set_time(
    pool: &Pool,
    table: &'static str,
    column: &'static str,
    seconds: i64,
    scope: Option<Expr>,
) -> DateTime<Utc> {
    let time = shifted_time(pool, seconds).await;
    let update = Query::update()
        .table(table)
        .value(column, time)
        .and_where_option(scope)
        .take();
    query_pool!(pool, update, query_with, execute).unwrap();
    time
}
