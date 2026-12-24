use crate::database::{
    Engine, Pool, Row as DbRow,
    expressions::{stored_spool, trim_spaces, uuid_text},
    query_pool,
};
use sea_query::{BinOper, Expr, ExprTrait, Func, JoinType, Order, Query};
use sqlx::{Row as _, types::Json};

use super::Row;

fn slot_spools(engine: Engine, position: Expr) -> Expr {
    let spools = Query::select()
        .expr_as(stored_spool(engine), "details")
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
    // Both return an empty array for an unoccupied slot. Reapply json() because
    // SQLite loses JSON's subtype at the subquery boundary.
    match engine {
        Engine::Postgres => Expr::cust_with_expr("ARRAY $1", spools),
        Engine::Sqlite => Query::select()
            .expr(Expr::cust("json_group_array(json(details))"))
            .from_subquery(spools, "slot")
            .take()
            .into(),
    }
}

fn unclaimed_tag(engine: Engine, trimmed: Expr, normalized: Expr) -> Expr {
    let printer = Expr::col(("pp", "printer_id"));
    let payload = match engine {
        Engine::Postgres => Expr::cust_with_exprs(
            "jsonb_strip_nulls(jsonb_build_object('printer', $1, 'kind', pp.tag_kind, \
             'value', $2, 'unit_id', pp.unit_id, \
             'slot', case when pp.unit_id is not null then pp.position end, \
             'holder', case when pp.unit_id is null then pp.holder end))",
            [printer, normalized],
        ),
        Engine::Sqlite => Expr::cust_with_exprs(
            "json_patch('{}', json_object('printer', ?, 'kind', pp.tag_kind, \
             'value', ?, 'unit_id', pp.unit_id, \
             'slot', case when pp.unit_id is not null then pp.position end, \
             'holder', case when pp.unit_id is null then pp.holder end))",
            [uuid_text(engine, printer), normalized],
        ),
    };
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

fn decode(row: DbRow) -> sqlx::Result<Row> {
    let spools = match &row {
        DbRow::Postgres(row) => row.try_get("spools")?,
        DbRow::Sqlite(row) => row.try_get::<Json<_>, _>("spools")?.0,
    };
    Ok(Row {
        place_id: row.try_get("place_id")?,
        position: row.try_get("position")?,
        seen_at: row.try_get("seen_at")?,
        loaded: row.try_get("loaded")?,
        material: row.try_get("material")?,
        color: row.try_get("color")?,
        remaining: row.try_get("remaining")?,
        note: row.try_get("note")?,
        linked_code: row.try_get("linked_code")?,
        brand: row.try_get("brand")?,
        product: row.try_get("product")?,
        rfid_tag: row.try_get("rfid_tag")?,
        spools,
    })
}

pub(super) async fn rows(pool: &Pool) -> sqlx::Result<Vec<Row>> {
    let engine = pool.engine();
    let position: Expr = Expr::case(
        Expr::col(("p", "kind")).eq("ams"),
        Expr::col(("pp", "position")),
    )
    .finally(Expr::null())
    .into();
    let trimmed = trim_spaces(engine, Expr::col(("pp", "tag")));
    let normalized: Expr = Func::upper(trimmed.clone()).into();
    let mut select = Query::select();
    if engine == Engine::Postgres {
        select.distinct_on([("p", "id"), ("pp", "position")]);
    }
    // SQLite already has one row per (place_id, position) and at most one active
    // owner per (tag_kind, value), enforced by the display PK and tag index.
    query_pool!(
        pool,
        select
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
            .expr_as(
                unclaimed_tag(engine, trimmed, normalized.clone()),
                "rfid_tag"
            )
            .expr_as(slot_spools(engine, position), "spools")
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
            .order_by(("pp", "printer_id"), Order::Asc),
        query_with,
        fetch_all
    )?
    .into_iter()
    .map(decode)
    .collect()
}
