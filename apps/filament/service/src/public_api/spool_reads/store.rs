use sea_query::extension::postgres::{PgExpr, PgFunc};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use super::{Drying, Filter, Related, Row, Tag};
use crate::details::stored;

pub(super) async fn rows(
    connection: &mut PgConnection,
    codes: &[String],
) -> sqlx::Result<Vec<Row>> {
    let last_event = Query::select()
        .expr(Func::max(Expr::col(("e", "created_at"))))
        .from_as("spool_events", "e")
        .and_where(Expr::col(("e", "spool_id")).equals(("s", "id")))
        .take();
    let empty_weight = Func::coalesce([
        Expr::col(("s", "own_spool_weight_grams")),
        Expr::col(("r", "empty_weight_grams")),
    ]);
    let (sql, args) = Query::select()
        .columns(
            [
                "id",
                "number",
                "code",
                "bought_as",
                "bought_on",
                "seller",
                "order_number",
                "currency",
                "lot",
                "notes",
                "created_at",
                "archived_at",
                "removed_at",
                "on_order",
                "spot_column",
                "spot_row",
                "position",
                "home_column",
                "home_row",
            ]
            .map(|column| ("s", column)),
        )
        .expr_as(Expr::cust(stored!()), "details")
        .expr_as(Expr::col(("s", "catalog_id")).cast_as("text"), "color_id")
        .expr_as(
            Expr::col(("s", "remaining_weight_grams")).cast_as("float8"),
            "remaining_grams",
        )
        .expr_as(
            Expr::col(("s", "starting_weight_grams")).cast_as("float8"),
            "starting_grams",
        )
        .expr_as(empty_weight.cast_as("float8"), "empty_grams")
        .expr_as(Expr::col(("s", "price")).cast_as("text"), "price")
        .expr_as(
            Func::greatest([Expr::col(("s", "created_at")), last_event.into()]),
            "updated_at",
        )
        .expr_as(Expr::col(("p", "code")), "place_code")
        .expr_as(Expr::col(("p", "name")), "place_name")
        .expr_as(Expr::col(("h", "code")), "home_code")
        .expr_as(Expr::col(("h", "name")), "home_name")
        .from_as("spools", "s")
        .join_as(JoinType::LeftJoin, "filament_places", "p", public_place())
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
        .and_where(Expr::col(("s", "code")).eq(PgFunc::any(codes.to_vec())))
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
        .columns(["spool_id", "id", "kind", "value"])
        .expr_as(Expr::col("created_at"), "added_at")
        .from("spool_tags")
        .and_where(Expr::col("spool_id").eq(PgFunc::any(ids.to_vec())))
        .and_where(Expr::col("released_at").is_null())
        .order_by("spool_id", Order::Asc)
        .order_by("created_at", Order::Asc)
        .order_by("id", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(connection)
        .await
}

pub(super) async fn drying(
    connection: &mut PgConnection,
    ids: &[Uuid],
) -> sqlx::Result<Vec<Related<Drying>>> {
    let (sql, args) = Query::select()
        .distinct_on([("d", "spool_id")])
        .columns([
            ("d", "spool_id"),
            ("e", "id"),
            ("e", "started_at"),
            ("e", "duration_seconds"),
            ("e", "temperature_celsius"),
        ])
        .expr_as(Expr::col(("p", "code")), "place_code")
        .expr_as(Expr::col(("p", "name")), "place_name")
        .from_as("drying_entry_spools", "d")
        .join_as(
            JoinType::InnerJoin,
            "drying_entries",
            "e",
            Expr::col(("e", "id")).equals(("d", "drying_entry_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "filament_places",
            "p",
            Expr::col(("p", "id")).equals(("e", "place_id")),
        )
        .and_where(Expr::col(("d", "spool_id")).eq(PgFunc::any(ids.to_vec())))
        .order_by(("d", "spool_id"), Order::Asc)
        .order_by(("e", "started_at"), Order::Desc)
        .order_by(("e", "id"), Order::Desc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(connection)
        .await
}

fn public_place() -> Expr {
    Expr::col(("p", "id"))
        .equals(("s", "place_id"))
        .and(Expr::col(("p", "kind")).ne("used"))
}

fn has_tag(tag: &str) -> Expr {
    let normalized = Func::upper(
        Func::cust("regexp_replace")
            .arg(Expr::col(("t", "value")))
            .arg("[^0-9A-Za-z]")
            .arg("")
            .arg("g"),
    );
    Expr::exists(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from_as("spool_tags", "t")
            .and_where(Expr::col(("t", "spool_id")).equals(("s", "id")))
            .and_where(Expr::col(("t", "released_at")).is_null())
            .and_where(normalized.eq(tag))
            .take(),
    )
}

fn material_matches(material: &str) -> Expr {
    let shown = Func::coalesce([
        Expr::col(("s", "details_edited")).cast_json_field("filament.material"),
        Expr::col(("s", "details"))
            .get_json_field("filament")
            .cast_json_field("material"),
    ]);
    Func::lower(Func::cust("btrim").arg(shown)).eq(Func::lower(Func::cust("btrim").arg(material)))
}

/// The codes of the spools `filter` keeps, newest first.
pub async fn codes(pool: &PgPool, filter: &Filter<'_>) -> sqlx::Result<Vec<String>> {
    let state: Expr = Expr::case(Expr::col(("s", "on_order")), "on_order")
        .case(Expr::col(("s", "archived_at")).is_null(), "in_stock")
        .finally("used_up")
        .into();
    let color = Func::lower(Expr::col(("s", "catalog_id")).cast_as("text"));
    let (sql, args) = Query::select()
        .column(("s", "code"))
        .from_as("spools", "s")
        .join_as(JoinType::LeftJoin, "places", "p", public_place())
        .and_where_option(filter.state.map(|wanted| state.eq(wanted)))
        .and_where_option(
            filter
                .place
                .as_deref()
                .map(|code| Expr::col(("p", "code")).eq(code)),
        )
        .and_where_option(
            filter
                .color_id
                .map(|id| color.eq(Func::lower(Expr::val(id)))),
        )
        .and_where_option(filter.tag.as_deref().map(has_tag))
        .and_where_option(filter.material.map(material_matches))
        .and_where_option((!filter.removed).then(|| Expr::col(("s", "removed_at")).is_null()))
        .order_by(("s", "created_at"), Order::Desc)
        .order_by(("s", "number"), Order::Desc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}
