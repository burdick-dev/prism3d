use sea_query::{CommonTableExpression, Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;

use super::super::{Span, Time, history};

pub(super) async fn complete(
    db: &mut PgConnection,
    place: Uuid,
    id: Uuid,
    end: Time,
    detected: bool,
) -> sqlx::Result<()> {
    let spans = take_spans(db, id, end).await?;
    let samples = Query::delete()
        .from_table("assisted_temperatures")
        .and_where(Expr::col("session_id").eq(id))
        .returning(Query::returning().columns(["celsius", "observed_at"]))
        .take();
    let peak = Query::select()
        .expr(Func::max(Expr::col("celsius")))
        .from("samples")
        .and_where(Expr::col("observed_at").lte(end))
        .take();
    let (sql, args) = Query::update()
        .with_cte(
            CommonTableExpression::new()
                .table_name("samples")
                .query(samples)
                .to_owned(),
        )
        .table("dryer_sessions")
        .value("active", false)
        .value("revision", Func::cust("gen_random_uuid"))
        .value("ended_at", end)
        .value("detected_end", detected.then_some(end))
        .value("peak_temperature_celsius", peak)
        .value("reason", spans.is_empty().then_some("unassigned"))
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *db)
        .await?;
    history::replace(db, id, place, &spans).await
}

async fn take_spans(db: &mut PgConnection, id: Uuid, end: Time) -> sqlx::Result<Vec<Span>> {
    let visits = Query::delete()
        .from_table("assisted_visits")
        .and_where(Expr::col("session_id").eq(id))
        .returning(Query::returning().columns(["spool_id", "arrived_at", "left_at"]))
        .take();
    let end = Func::least([Expr::col("left_at"), Expr::val(end)]);
    let (sql, args) = Query::select()
        .with_cte(
            CommonTableExpression::new()
                .table_name("visits")
                .query(visits)
                .to_owned(),
        )
        .column("spool_id")
        .expr_as(Expr::col("arrived_at"), "started_at")
        .expr_as(end.clone(), "ended_at")
        .from("visits")
        .and_where(Expr::col("arrived_at").lt(end))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(db)
        .await
}
