use rust_decimal::Decimal;
use sea_query::{
    Expr, ExprTrait, Func, IntoTableRef, PostgresQueryBuilder, Query, UpdateStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use crate::history::Change;

fn spool(id: Uuid) -> UpdateStatement {
    Query::update()
        .table("spools")
        .and_where(Expr::col("id").eq(id))
        .take()
}

async fn update(change: &mut Change<'_>, query: &UpdateStatement) -> sqlx::Result<()> {
    let (sql, args) = query.build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **change)
        .await?;
    Ok(())
}

pub(super) async fn use_up(change: &mut Change<'_>, id: Uuid) -> sqlx::Result<()> {
    let query = spool(id)
        .value("remaining_weight_grams", Expr::Constant(0.into()))
        .value("archived_at", Func::cust("now"))
        .value("archive_reason", Expr::null())
        .take();
    update(change, &query).await
}

pub(super) async fn weigh(
    change: &mut Change<'_>,
    id: Uuid,
    remaining: Decimal,
) -> sqlx::Result<()> {
    let query = spool(id).value("remaining_weight_grams", remaining).take();
    update(change, &query).await
}

pub(super) async fn archive(change: &mut Change<'_>, id: Uuid, reason: &str) -> sqlx::Result<()> {
    let query = spool(id)
        .value("archived_at", Func::cust("now"))
        .value("archive_reason", reason)
        .take();
    update(change, &query).await
}

pub(super) async fn restore(
    change: &mut Change<'_>,
    id: Uuid,
    remaining: Decimal,
) -> sqlx::Result<()> {
    let query = spool(id)
        .value("remaining_weight_grams", remaining)
        .value("archived_at", Expr::null())
        .value("archive_reason", Expr::null())
        .take();
    update(change, &query).await?;
    forget_lost_spots(change, id).await
}

/// A used-up spool keeps its spot and its home's spot, but a place may have shrunk meanwhile.
async fn forget_lost_spots(change: &mut Change<'_>, id: Uuid) -> sqlx::Result<()> {
    for (place, column, row) in [
        ("place_id", "spot_column", "spot_row"),
        ("home_place_id", "home_column", "home_row"),
    ] {
        let query = Query::update()
            .table("spools".into_table_ref().alias("s"))
            .value(column, Expr::null())
            .value(row, Expr::null())
            .from("places".into_table_ref().alias("p"))
            .and_where(Expr::col(("s", "id")).eq(id))
            .and_where(Expr::col(("p", "id")).eq(Expr::col(("s", place))))
            .and_where(
                Expr::col(("s", column))
                    .gt(Expr::col(("p", "column_count")))
                    .or(Expr::col(("s", row)).gt(Expr::col(("p", "row_count")))),
            )
            .take();
        update(change, &query).await?;
    }
    Ok(())
}
