//! Each stay in a dryer is one run on that spool's history, even if it left and came back.

use sea_query::{
    Asterisk, CommonTableExpression, Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query,
    WithClause,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;

use super::Span;

/// Rebuild the history in the same transaction that completes or corrects the session.
/// Deleting an entry also deletes its spool link. An empty session has no entries.
pub(super) async fn replace(
    db: &mut PgConnection,
    session: Uuid,
    place: Uuid,
    spans: &[Span],
) -> sqlx::Result<()> {
    let (sql, args) = Query::delete()
        .from_table("drying_entries")
        .and_where(Expr::col("automatic_session_id").eq(session))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *db)
        .await?;

    let links = Query::select()
        .columns([("added", "id"), ("stays", "spool_id")])
        .from("added")
        .join(
            JoinType::InnerJoin,
            "stays",
            Expr::col(("stays", "id")).equals(("added", "id")),
        )
        .take();
    let (sql, args) = Query::insert()
        .with_cte(
            WithClause::new()
                .cte(stays(spans))
                .cte(added(session, place))
                .to_owned(),
        )
        .into_table("drying_entry_spools")
        .columns(["drying_entry_id", "spool_id"])
        .select_from(links)
        .expect("the entry and spool selections match the link columns")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}

fn stays(spans: &[Span]) -> CommonTableExpression {
    let rows = Func::cust("unnest").args([
        Expr::val(spans.iter().map(|s| s.spool_id).collect::<Vec<_>>()).cast_as("uuid[]"),
        Expr::val(spans.iter().map(|s| s.started_at).collect::<Vec<_>>()).cast_as("timestamptz[]"),
        Expr::val(spans.iter().map(|s| s.ended_at).collect::<Vec<_>>()).cast_as("timestamptz[]"),
    ]);
    // Give each span its own id before inserting, so the links don't depend on row order.
    let select = Query::select()
        .expr(Func::cust("gen_random_uuid"))
        .column(Asterisk)
        .from_function(rows, "span")
        .take();
    CommonTableExpression::new()
        .table_name("stays")
        .columns(["id", "spool_id", "started_at", "ended_at"])
        .query(select)
        .to_owned()
}

fn added(session: Uuid, place: Uuid) -> CommonTableExpression {
    let elapsed = Expr::cust_with_expr(
        "EXTRACT(EPOCH FROM $1)",
        Expr::col("ended_at").sub(Expr::col("started_at")),
    );
    let seconds =
        Expr::from(Func::greatest([1_i64.into(), Func::round(elapsed).into()])).cast_as("bigint");
    let entries = Query::select()
        .column("id")
        .expr(Expr::val(session))
        .expr(Expr::val(place))
        .columns(["started_at", "ended_at"])
        .expr(seconds)
        .from("stays")
        .take();
    let insert = Query::insert()
        .into_table("drying_entries")
        .columns([
            "id",
            "automatic_session_id",
            "place_id",
            "started_at",
            "automatic_end",
            "duration_seconds",
        ])
        .select_from(entries)
        .expect("the stay selections match the drying entry columns")
        .returning_col("id")
        .take();
    CommonTableExpression::new()
        .table_name("added")
        .query(insert)
        .to_owned()
}
