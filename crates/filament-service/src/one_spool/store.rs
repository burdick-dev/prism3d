use sea_query::extension::postgres::PgFunc;
use sea_query::{Expr, ExprTrait, JoinType, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;

use super::{Event, Related, Row, Tag};
use crate::details::stored;

pub(super) async fn rows(connection: &mut PgConnection, codes: &[&str]) -> sqlx::Result<Vec<Row>> {
    let codes = codes
        .iter()
        .map(|&code| code.to_owned())
        .collect::<Vec<_>>();
    let (sql, args) = Query::select()
        .columns([
            "id", "code", "bought_as", "bought_on", "seller", "order_number", "currency", "lot",
            "notes", "archived_at", "archive_reason", "removed_at", "on_order", "spot_column",
            "spot_row", "position", "home_column", "home_row",
        ].map(|column| ("s", column)))
        .expr_as(Expr::cust(stored!()), "details")
        .expr_as(
            Expr::col(("s", "catalog_id")).is_null().and(Expr::col(("s", "to_choose")).is_null()),
            "custom",
        )
        .expr_as(
            Expr::col(("s", "remaining_weight_grams")).cast_as("float8"),
            "remaining_grams",
        )
        .expr_as(
            Expr::col(("s", "starting_weight_grams")).cast_as("float8"),
            "starting_grams",
        )
        .expr_as(
            Expr::col(("s", "own_spool_weight_grams")).cast_as("float8"),
            "own_spool_grams",
        )
        .expr_as(Expr::col(("s", "price")).cast_as("text"), "price")
        .expr_as(Expr::col(("s", "created_at")), "added_at")
        .expr_as(Expr::col(("p", "code")), "place_code")
        .expr_as(Expr::col(("p", "name")), "place_name")
        .expr_as(Expr::col(("p", "kind")), "place_kind")
        .expr_as(
            Expr::cust("spot_text(p.name, p.column_count, p.row_count, s.spot_column, s.spot_row, s.position)"),
            "place_path",
        )
        .expr_as(Expr::col(("h", "code")), "home_code")
        .expr_as(
            Expr::cust("spot_text(h.name, h.column_count, h.row_count, s.home_column, s.home_row, null)"),
            "home_path",
        )
        .expr_as(Expr::col(("r", "id")), "reusable_id")
        .expr_as(Expr::col(("r", "name")), "reusable_name")
        .expr_as(
            Expr::col(("r", "empty_weight_grams")).cast_as("float8"),
            "reusable_grams",
        )
        .from_as("spools", "s")
        .join_as(
            JoinType::LeftJoin,
            "filament_places",
            "p",
            Expr::col(("p", "id")).equals(("s", "place_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "places",
            "h",
            Expr::col(("h", "id")).equals(("s", "home_place_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "reusable_spool_types",
            "r",
            Expr::col(("r", "id")).equals(("s", "reusable_spool_type_id")),
        )
        .and_where(Expr::col(("s", "code")).eq(PgFunc::any(codes)))
        .order_by(("s", "number"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(connection)
        .await
}

pub(super) async fn history(
    connection: &mut PgConnection,
    ids: &[Uuid],
) -> sqlx::Result<Vec<Related<Event>>> {
    let (sql, args) = Query::select()
        .columns(["spool_id", "kind", "detail"])
        .expr_as(Expr::col("created_at"), "at")
        .from("spool_events")
        .and_where(Expr::col("spool_id").eq(PgFunc::any(ids.to_vec())))
        .order_by("spool_id", Order::Asc)
        .order_by("position", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(connection)
        .await
}

pub(super) async fn tags(
    connection: &mut PgConnection,
    ids: &[Uuid],
) -> sqlx::Result<Vec<Related<Tag>>> {
    let (sql, args) = Query::select()
        .columns(["spool_id", "id", "kind", "value", "released_at"])
        .expr_as(Expr::col("created_at"), "added_at")
        .from("spool_tags")
        .and_where(Expr::col("spool_id").eq(PgFunc::any(ids.to_vec())))
        .order_by("spool_id", Order::Asc)
        .order_by("created_at", Order::Asc)
        .order_by("id", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(connection)
        .await
}
