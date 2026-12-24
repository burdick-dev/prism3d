//! Transfer print attribution oldest first. PostgreSQL keeps the write CTEs; SQLite uses the
//! caller's reserved write transaction to keep the same budget across statements.

use rust_decimal::Decimal;
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, FunctionCall, IntoTableRef, JoinType, Query,
    SelectStatement, SubQueryStatement, UpdateStatement, WithClause,
};
use uuid::Uuid;

use super::store::grams_at_scale;
use crate::database::{Engine, Stored, now, query_tx};
use crate::history::{Change, Current};

pub(super) async fn move_machine_prints(
    change: &mut Change<'_>,
    spool: &Current,
    to: Uuid,
    budget: Decimal,
) -> sqlx::Result<Decimal> {
    let engine = change.engine();
    let mut moved = cte("moved", machine_moves(engine, spool.id));
    let mut update = machine_move(engine, spool, to, budget);
    match engine {
        Engine::Postgres => {
            let done = update.returning_col(("p", "taken")).take();
            let Stored(total) = query_tx!(
                &mut *change,
                Query::select().expr(sum_taken()).from("done").with_cte(
                    WithClause::new()
                        .cte(moved)
                        .cte(cte("done", done))
                        .to_owned()
                ),
                query_scalar_with,
                fetch_one
            )?;
            Ok(total)
        }
        Engine::Sqlite => {
            let amounts: Vec<Stored<Decimal>> = query_tx!(
                &mut *change,
                update
                    .with_cte(
                        WithClause::new()
                            .cte(moved.materialized(true).to_owned())
                            .to_owned()
                    )
                    .returning_col("taken"),
                query_scalar_with,
                fetch_all
            )?;
            Ok(amounts.into_iter().map(Decimal::from).sum())
        }
    }
}

fn machine_move(engine: Engine, spool: &Current, to: Uuid, budget: Decimal) -> UpdateStatement {
    let revision = match engine {
        Engine::Postgres => Func::cust("gen_random_uuid"),
        // This is an opaque version token, and every affected fact needs its own new BLOB.
        Engine::Sqlite => Func::cust("randomblob").arg(Expr::Constant(16.into())),
    };
    Query::update()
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
                engine,
                Expr::col(("m", "taken")),
                budget,
                Expr::col(("m", "before")),
            ),
        )
        .value(
            "attribution_revision",
            Expr::case(Expr::col(("p", "usage_fact")).is_not_null(), revision),
        )
        .from("moved".into_table_ref().alias("m"))
        .and_where(Expr::col(("p", "job_id")).eq(Expr::col(("m", "job_id"))))
        .and_where(Expr::col(("p", "holder")).eq(Expr::col(("m", "holder"))))
        .and_where(Expr::col(("p", "position")).eq(Expr::col(("m", "position"))))
        .take()
}

fn machine_moves(engine: Engine, from: Uuid) -> SelectStatement {
    // SeaQuery only adds OVER to a top-level SELECT item, not inside a budget expression.
    let window = match engine {
        Engine::Postgres => "$1 OVER (ORDER BY $2, $3, $4, $5)",
        Engine::Sqlite => "? OVER (ORDER BY ?, ?, ?, ?)",
    };
    let before = Expr::cust_with_exprs(
        window,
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

/// A print the client reported on both spools becomes one report.
pub(super) async fn move_client_prints(
    change: &mut Change<'_>,
    from: Uuid,
    to: Uuid,
    budget: Decimal,
) -> sqlx::Result<Decimal> {
    match change.engine() {
        Engine::Postgres => move_client_prints_postgres(change, from, to, budget).await,
        Engine::Sqlite => move_client_prints_sqlite(change, from, to, budget).await,
    }
}

fn client_merge(engine: Engine, to: Uuid) -> UpdateStatement {
    let sum = |col| grams_at_scale(engine, Expr::col(("t", col)).add(Expr::col(("m", col))));
    let updated_at = match engine {
        Engine::Postgres => Func::cust("now").into(),
        Engine::Sqlite => now(engine),
    };
    Query::update()
        .table("client_prints".into_table_ref().alias("t"))
        .value("grams", sum("grams"))
        .value("taken", sum("taken"))
        .value("updated_at", updated_at)
        .from("moved".into_table_ref().alias("m"))
        .and_where(Expr::col(("t", "spool_id")).eq(to))
        .and_where(Expr::col(("t", "client_id")).eq(Expr::col(("m", "client_id"))))
        .and_where(Expr::col(("t", "print_ref")).eq(Expr::col(("m", "print_ref"))))
        .take()
}

fn client_move(to: Uuid) -> UpdateStatement {
    Query::update()
        .table("client_prints".into_table_ref().alias("p"))
        .value("spool_id", to)
        .value("taken", Expr::col(("m", "taken")))
        .from("moved".into_table_ref().alias("m"))
        .and_where(Expr::col(("p", "id")).eq(Expr::col(("m", "id"))))
        .take()
}

async fn move_client_prints_postgres(
    change: &mut Change<'_>,
    from: Uuid,
    to: Uuid,
    budget: Decimal,
) -> sqlx::Result<Decimal> {
    let merged = client_merge(Engine::Postgres, to)
        .returning(Query::returning().columns([("m", "id"), ("m", "taken")]))
        .take();
    let merged_ids = Query::select().column("id").from("merged").take();
    let gone = Query::delete()
        .from_table("client_prints")
        .and_where(Expr::col("id").in_subquery(merged_ids.clone()))
        .take();
    let done = client_move(to)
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
    let Stored(total) = query_tx!(
        &mut *change,
        Query::select()
            .expr(total("done").add(total("merged")))
            .with_cte(
                WithClause::new()
                    .cte(cte("moved", client_moves(Engine::Postgres, from, budget)))
                    .cte(cte("merged", merged))
                    .cte(cte("gone", gone))
                    .cte(cte("done", done))
                    .to_owned(),
            ),
        query_scalar_with,
        fetch_one
    )?;
    Ok(total)
}

async fn move_client_prints_sqlite(
    change: &mut Change<'_>,
    from: Uuid,
    to: Uuid,
    budget: Decimal,
) -> sqlx::Result<Decimal> {
    let moved = WithClause::new()
        .cte(
            cte("moved", client_moves(Engine::Sqlite, from, budget))
                .materialized(true)
                .to_owned(),
        )
        .to_owned();
    let Stored(total) = query_tx!(
        &mut *change,
        Query::select()
            .expr(grams_at_scale(Engine::Sqlite, sum_taken().into()))
            .from("moved")
            .with_cte(moved.clone()),
        query_scalar_with,
        fetch_one
    )?;
    // Update the overlapping target rows first so they do not perturb the source's budget.
    // Then move non-overlapping rows against that same source, before deleting the overlaps.
    query_tx!(
        &mut *change,
        client_merge(Engine::Sqlite, to).with_cte(moved.clone()),
        query_with,
        execute
    )?;
    query_tx!(
        &mut *change,
        client_move(to)
            .and_where(Expr::exists(same_client_print(to, "m")).not())
            .with_cte(moved),
        query_with,
        execute
    )?;
    query_tx!(
        &mut *change,
        Query::delete()
            .from_table("client_prints")
            .and_where(Expr::col("spool_id").eq(from))
            .and_where(Expr::exists(same_client_print(to, "client_prints"))),
        query_with,
        execute
    )?;
    Ok(total)
}

fn same_client_print(to: Uuid, source: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::Constant(1.into()))
        .from_as("client_prints", "t")
        .and_where(Expr::col(("t", "spool_id")).eq(to))
        .and_where(Expr::col(("t", "client_id")).equals((source, "client_id")))
        .and_where(Expr::col(("t", "print_ref")).equals((source, "print_ref")))
        .take()
}

fn client_moves(engine: Engine, from: Uuid, budget: Decimal) -> SelectStatement {
    let window = match engine {
        Engine::Postgres => "$1 OVER (ORDER BY $2, $3)",
        Engine::Sqlite => "? OVER (ORDER BY ?, ?)",
    };
    let before = Expr::cust_with_exprs(
        window,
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
            limited(
                engine,
                Expr::col("taken"),
                budget.max(Decimal::ZERO),
                before,
            ),
            "taken",
        )
        .from("client_prints")
        .and_where(Expr::col("spool_id").eq(from))
        .take()
}

fn limited(engine: Engine, taken: Expr, budget: Decimal, before: Expr) -> Expr {
    grams_at_scale(
        engine,
        Func::greatest([
            Expr::Constant(0.into()),
            Func::least([taken, Expr::val(budget).sub(before)]).into(),
        ])
        .into(),
    )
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
