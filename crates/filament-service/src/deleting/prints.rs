//! Transfer print attribution without splitting the PostgreSQL write CTEs. Each transfer budgets
//! oldest prints first, and its total comes from the amounts actually written.

use rust_decimal::Decimal;
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, FunctionCall, IntoTableRef, JoinType,
    PostgresQueryBuilder, Query, SelectStatement, SubQueryStatement, WithClause,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use crate::history::{Change, Current};

pub(super) async fn move_machine_prints(
    change: &mut Change<'_>,
    spool: &Current,
    to: Uuid,
    budget: Decimal,
) -> sqlx::Result<Decimal> {
    let done = Query::update()
        .table("spool_prints".into_table_ref().alias("p"))
        .value("spool_id", to)
        .value(
            "charged_net_grams",
            Func::coalesce([
                Expr::col(("p", "charged_net_grams")),
                Expr::val(spool.starting),
            ]),
        )
        .value(
            "taken",
            limited(
                Expr::col(("m", "taken")),
                budget,
                Expr::col(("m", "before")),
            ),
        )
        .value(
            "attribution_revision",
            Expr::case(
                Expr::col(("p", "usage_fact")).is_not_null(),
                Func::cust("gen_random_uuid"),
            ),
        )
        .from("moved".into_table_ref().alias("m"))
        .and_where(Expr::col(("p", "job_id")).eq(Expr::col(("m", "job_id"))))
        .and_where(Expr::col(("p", "holder")).eq(Expr::col(("m", "holder"))))
        .and_where(Expr::col(("p", "position")).eq(Expr::col(("m", "position"))))
        .returning_col(("p", "taken"))
        .take();
    let (sql, args) = Query::select()
        .expr(sum_taken())
        .from("done")
        .with_cte(
            WithClause::new()
                .cte(cte("moved", machine_moves(spool.id)))
                .cte(cte("done", done))
                .to_owned(),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **change)
        .await
}

fn machine_moves(from: Uuid) -> SelectStatement {
    let before = Expr::cust_with_exprs(
        // SeaQuery only adds OVER to a top-level SELECT item, not inside a budget expression.
        "$1 OVER (ORDER BY $2, $3, $4, $5)",
        [
            Func::sum(Expr::col(("p", "taken"))).into(),
            Func::coalesce([
                Expr::col(("j", "started_at")),
                Expr::col(("p", "created_at")),
            ])
            .into(),
            Expr::col(("p", "job_id")),
            Expr::col(("p", "holder")),
            Expr::col(("p", "position")),
        ],
    )
    .sub(Expr::col(("p", "taken")));
    Query::select()
        .columns([
            ("p", "job_id"),
            ("p", "holder"),
            ("p", "position"),
            ("p", "taken"),
        ])
        .expr_as(before, "before")
        .from_as("spool_prints", "p")
        .join_as(
            JoinType::LeftJoin,
            "filament_job_display",
            "j",
            Expr::col(("p", "job_id")).eq(Expr::col(("j", "id"))),
        )
        .and_where(Expr::col(("p", "spool_id")).eq(from))
        .take()
}

/// A print the client reported on both spools becomes one report. Update those rows and delete
/// their sources in the same statement that moves the remaining (non-overlapping) reports.
pub(super) async fn move_client_prints(
    change: &mut Change<'_>,
    from: Uuid,
    to: Uuid,
    budget: Decimal,
) -> sqlx::Result<Decimal> {
    let merged = Query::update()
        .table("client_prints".into_table_ref().alias("t"))
        .value(
            "grams",
            Expr::col(("t", "grams")).add(Expr::col(("m", "grams"))),
        )
        .value(
            "taken",
            Expr::col(("t", "taken")).add(Expr::col(("m", "taken"))),
        )
        .value("updated_at", Func::cust("now"))
        .from("moved".into_table_ref().alias("m"))
        .and_where(Expr::col(("t", "spool_id")).eq(to))
        .and_where(Expr::col(("t", "client_id")).eq(Expr::col(("m", "client_id"))))
        .and_where(Expr::col(("t", "print_ref")).eq(Expr::col(("m", "print_ref"))))
        .returning(Query::returning().columns([("m", "id"), ("m", "taken")]))
        .take();
    let merged_ids = Query::select().column("id").from("merged").take();
    let gone = Query::delete()
        .from_table("client_prints")
        .and_where(Expr::col("id").in_subquery(merged_ids.clone()))
        .take();
    let done = Query::update()
        .table("client_prints".into_table_ref().alias("p"))
        .value("spool_id", to)
        .value("taken", Expr::col(("m", "taken")))
        .from("moved".into_table_ref().alias("m"))
        .and_where(Expr::col(("p", "id")).eq(Expr::col(("m", "id"))))
        .and_where(Expr::col(("m", "id")).not_in_subquery(merged_ids))
        .returning_col(("p", "taken"))
        .take();
    let total = |table| -> Expr {
        let subtotal = Query::select()
            .expr(Func::sum(Expr::col("taken")))
            .from(table)
            .take();
        Func::coalesce([subtotal.into(), Expr::Constant(0.into())]).into()
    };
    let (sql, args) = Query::select()
        .expr(total("done").add(total("merged")))
        .with_cte(
            WithClause::new()
                .cte(cte("moved", client_moves(from, budget)))
                .cte(cte("merged", merged))
                .cte(cte("gone", gone))
                .cte(cte("done", done))
                .to_owned(),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **change)
        .await
}

fn client_moves(from: Uuid, budget: Decimal) -> SelectStatement {
    let before = Expr::cust_with_exprs(
        "$1 OVER (ORDER BY $2, $3)",
        [
            Func::sum(Expr::col("taken")).into(),
            Expr::col("created_at"),
            Expr::col("id"),
        ],
    )
    .sub(Expr::col("taken"));
    Query::select()
        .columns(["id", "client_id", "print_ref", "grams"])
        .expr_as(
            limited(Expr::col("taken"), budget.max(Decimal::ZERO), before),
            "taken",
        )
        .from("client_prints")
        .and_where(Expr::col("spool_id").eq(from))
        .take()
}

fn limited(taken: Expr, budget: Decimal, before: Expr) -> FunctionCall {
    Func::greatest([
        Expr::Constant(0.into()),
        Func::least([taken, Expr::val(budget).sub(before)]).into(),
    ])
}

pub(super) fn sum_taken() -> FunctionCall {
    Func::coalesce([
        Func::sum(Expr::col("taken")).into(),
        Expr::Constant(0.into()),
    ])
}

fn cte(name: &'static str, query: impl Into<SubQueryStatement>) -> CommonTableExpression {
    CommonTableExpression::new()
        .table_name(name)
        .query(query)
        .to_owned()
}
