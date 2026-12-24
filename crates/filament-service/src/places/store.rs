use sea_query::{
    BinOper, Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgExecutor, PgPool};
use uuid::Uuid;

use super::{OnePlace, PlaceRow};
use crate::{
    Mode,
    printer_places::{attached, current_holder, shown_holder},
};

fn workshop(mut query: SelectStatement) -> SelectStatement {
    let name = Func::cust("place_name")
        .args([("p", "name"), ("p", "label"), ("pr", "name")].map(Expr::col));
    query
        .expr_as(name.clone(), "name")
        .expr_as(Expr::col(("pr", "name")), "printer_name")
        .expr_as(Expr::col(("pr", "model")), "printer_model")
        .expr_as(
            Expr::cust(attached!()).or(Expr::cust(current_holder!())),
            "attached",
        )
        .expr_as(
            Expr::col(("pr", "status"))
                .binary(BinOper::Custom("IS NOT DISTINCT FROM"), "unavailable"),
            "printer_offline",
        )
        .column(("pr", "job_state"))
        .join_as(
            JoinType::LeftJoin,
            "filament_machine_display",
            "pr",
            Expr::col(("pr", "id")).equals(("p", "printer_id")),
        )
        .and_where(
            Expr::col(("p", "kind"))
                .is_in(["shelf", "cabinet", "dryer", "ams"])
                .or(Expr::col(("p", "kind"))
                    .eq("external")
                    .and(Expr::cust(shown_holder!()))),
        )
        .order_by_expr(Func::lower(name).into(), Order::Asc)
        .take()
}

fn standalone(mut query: SelectStatement) -> SelectStatement {
    let absent = || Func::cast_as(Expr::null(), "text");
    query
        .column(("p", "name"))
        .expr_as(absent(), "printer_name")
        .expr_as(absent(), "printer_model")
        .expr_as(Expr::val(false), "attached")
        .expr_as(Expr::val(false), "printer_offline")
        .expr_as(absent(), "job_state")
        .and_where(Expr::col(("p", "kind")).is_in(["shelf", "cabinet", "dryer"]))
        .order_by_expr(Func::lower(Expr::col(("p", "name"))).into(), Order::Asc)
        .take()
}

/// An external holder is left out once its printer no longer reports it and nothing is in it.
pub(super) async fn rows(pool: &PgPool, mode: Mode) -> sqlx::Result<Vec<PlaceRow>> {
    let select = Query::select()
        .columns(
            [
                "id",
                "code",
                "kind",
                "column_count",
                "row_count",
                "dehumidifier",
                "position",
                "printer_id",
                "label",
                "unit_model",
                "position_count",
            ]
            .map(|field| ("p", field)),
        )
        .from_as("places", "p")
        .order_by(("p", "position"), Order::Asc)
        .take();
    let mut select = if mode.has_printers() {
        workshop(select)
    } else {
        standalone(select)
    };
    let (sql, args) = select
        .order_by(("p", "id"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}

pub(super) async fn id_of(executor: impl PgExecutor<'_>, code: &str) -> sqlx::Result<Option<Uuid>> {
    let (sql, args) = Query::select()
        .column("id")
        .from("places")
        .and_where(Expr::col("code").eq(code))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(executor)
        .await
}

pub(super) async fn one(pool: &PgPool, id: Uuid) -> sqlx::Result<Option<OnePlace>> {
    let (sql, args) = Query::select()
        .columns([
            "id",
            "code",
            "name",
            "kind",
            "column_count",
            "row_count",
            "dehumidifier",
        ])
        .from("filament_places")
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}
