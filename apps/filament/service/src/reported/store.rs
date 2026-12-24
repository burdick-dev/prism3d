use sea_query::{BinOper, Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};

use super::Row;
use crate::details::stored;

fn slot_spools(position: Expr) -> Expr {
    let spools = Query::select()
        .expr(Expr::cust(stored!()))
        .from_as("spools", "s")
        .and_where(Expr::col(("s", "place_id")).equals(("p", "id")))
        .and_where(Expr::col(("s", "archived_at")).is_null())
        .and_where(
            Expr::col(("s", "catalog_id"))
                .is_not_null()
                .or(Expr::col(("s", "details")).is_not_null()),
        )
        .and_where(
            Expr::col(("s", "position")).binary(BinOper::Custom("IS NOT DISTINCT FROM"), position),
        )
        .order_by(("s", "number"), Order::Asc)
        .take();
    // The subquery includes its parentheses. ARRAY(SELECT ...) returns an empty array, not null.
    Expr::cust_with_expr("ARRAY $1", spools)
}

fn unclaimed_tag(trimmed: Expr, normalized: Expr) -> Expr {
    let payload = Expr::cust_with_expr(
        "jsonb_strip_nulls(jsonb_build_object('printer', pp.printer_id, 'kind', pp.tag_kind, \
         'value', $1, 'unit_id', pp.unit_id, \
         'slot', case when pp.unit_id is not null then pp.position end, \
         'holder', case when pp.unit_id is null then pp.holder end))",
        normalized,
    );
    Expr::case(
        Expr::col(("owner", "id"))
            .is_null()
            .and(Expr::col(("pp", "tag_kind")).is_not_null())
            .and(trimmed.ne("")),
        payload,
    )
    .finally(Expr::null())
    .into()
}

pub(super) async fn rows(pool: &PgPool) -> sqlx::Result<Vec<Row>> {
    let position: Expr = Expr::case(
        Expr::col(("p", "kind")).eq("ams"),
        Expr::col(("pp", "position")),
    )
    .finally(Expr::null())
    .into();
    let trimmed: Expr = Func::cust("btrim").arg(Expr::col(("pp", "tag"))).into();
    let normalized: Expr = Func::upper(trimmed.clone()).into();
    let (sql, args) = Query::select()
        .distinct_on([("p", "id"), ("pp", "position")])
        .expr_as(Expr::col(("p", "id")), "place_id")
        .expr_as(position.clone(), "position")
        .columns(
            [
                "seen_at",
                "loaded",
                "material",
                "color",
                "remaining",
                "brand",
                "product",
                "note",
            ]
            .map(|column| ("pp", column)),
        )
        .expr_as(Expr::col(("owner", "code")), "linked_code")
        .expr_as(unclaimed_tag(trimmed, normalized.clone()), "rfid_tag")
        .expr_as(slot_spools(position), "spools")
        .from_as("filament_slot_display", "pp")
        .join_as(
            JoinType::InnerJoin,
            "places",
            "p",
            Expr::col(("p", "id")).equals(("pp", "place_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            "spool_tags",
            "t",
            Expr::col(("pp", "loaded"))
                .and(Expr::col(("t", "kind")).equals(("pp", "tag_kind")))
                .and(Expr::col(("t", "value")).eq(normalized))
                .and(Expr::col(("t", "released_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            "spools",
            "owner",
            Expr::col(("owner", "id"))
                .equals(("t", "spool_id"))
                .and(Expr::col(("owner", "archived_at")).is_null()),
        )
        .and_where(Expr::col(("pp", "seen_at")).is_not_null())
        .order_by(("p", "id"), Order::Asc)
        .order_by(("pp", "position"), Order::Asc)
        .order_by(("pp", "seen_at"), Order::Desc)
        .order_by(("pp", "printer_id"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}
