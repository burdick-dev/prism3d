use crate::database::{
    Engine, Pool, Transaction,
    expressions::{in_array, json_text, price_text, stored_spool, tag_key, trim_spaces, uuid_text},
    query_pool, query_tx,
};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};
use uuid::Uuid;

use super::{Drying, Filter, Related, Row, Tag};

const SPOOL_COLUMNS: [&str; 19] = [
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
];

pub(super) async fn rows(
    connection: &mut Transaction<'_>,
    codes: &[String],
) -> sqlx::Result<Vec<Row>> {
    let engine = connection.engine();
    let last_event = Query::select()
        .expr(Func::max(Expr::col(("e", "created_at"))))
        .from_as("spool_events", "e")
        .and_where(Expr::col(("e", "spool_id")).equals(("s", "id")))
        .and_where(Expr::col(("e", "created_at")).gt(Expr::col(("s", "created_at"))))
        .take();
    let empty_weight = Func::coalesce([
        Expr::col(("s", "own_spool_weight_grams")),
        Expr::col(("r", "empty_weight_grams")),
    ]);
    query_tx!(
        connection,
        Query::select()
            .columns(SPOOL_COLUMNS.map(|column| ("s", column)))
            .expr_as(stored_spool(engine), "details")
            .expr_as(
                uuid_text(engine, Expr::col(("s", "catalog_id"))),
                "color_id"
            )
            .expr_as(
                Expr::col(("s", "remaining_weight_grams")).cast_as("double precision"),
                "remaining_grams",
            )
            .expr_as(
                Expr::col(("s", "starting_weight_grams")).cast_as("double precision"),
                "starting_grams",
            )
            .expr_as(empty_weight.cast_as("double precision"), "empty_grams")
            .expr_as(price_text(engine, Expr::col(("s", "price"))), "price")
            .expr_as(
                Func::coalesce([last_event.into(), Expr::col(("s", "created_at"))]),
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
            .and_where(in_array(engine, Expr::col(("s", "code")), codes.to_vec())),
        query_as_with,
        fetch_all
    )
}

pub(super) async fn tags(
    connection: &mut Transaction<'_>,
    ids: &[Uuid],
) -> sqlx::Result<Vec<Related<Tag>>> {
    let requested = in_array(connection.engine(), Expr::col("spool_id"), ids.to_vec());
    query_tx!(
        connection,
        Query::select()
            .columns(["spool_id", "id", "kind", "value"])
            .expr_as(Expr::col("created_at"), "added_at")
            .from("spool_tags")
            .and_where(requested)
            .and_where(Expr::col("released_at").is_null())
            .order_by("spool_id", Order::Asc)
            .order_by("created_at", Order::Asc)
            .order_by("id", Order::Asc),
        query_as_with,
        fetch_all
    )
}

fn last_drying_entry() -> SelectStatement {
    Query::select()
        .column(("last", "id"))
        .from_as("drying_entry_spools", "member")
        .join_as(
            JoinType::InnerJoin,
            "drying_entries",
            "last",
            Expr::col(("last", "id")).equals(("member", "drying_entry_id")),
        )
        .and_where(Expr::col(("member", "spool_id")).equals(("d", "spool_id")))
        .order_by(("last", "started_at"), Order::Desc)
        .order_by(("last", "id"), Order::Desc)
        .limit(1)
        .take()
}

pub(super) async fn drying(
    connection: &mut Transaction<'_>,
    ids: &[Uuid],
) -> sqlx::Result<Vec<Related<Drying>>> {
    let engine = connection.engine();
    let mut select = Query::select();
    match engine {
        Engine::Postgres => select.distinct_on([("d", "spool_id")]),
        Engine::Sqlite => select.and_where(Expr::col(("e", "id")).eq(last_drying_entry())),
    };
    query_tx!(
        connection,
        select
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
            .and_where(in_array(engine, Expr::col(("d", "spool_id")), ids.to_vec()))
            .order_by(("d", "spool_id"), Order::Asc)
            .order_by(("e", "started_at"), Order::Desc)
            .order_by(("e", "id"), Order::Desc),
        query_as_with,
        fetch_all
    )
}

fn public_place() -> Expr {
    Expr::col(("p", "id"))
        .equals(("s", "place_id"))
        .and(Expr::col(("p", "kind")).ne("used"))
}

fn has_tag(engine: Engine, tag: &str) -> Expr {
    let normalized = tag_key(engine, Expr::col(("t", "value")));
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

fn material_matches(engine: Engine, material: &str) -> Expr {
    let shown = Func::coalesce([
        json_text(
            engine,
            Expr::col(("s", "details_edited")),
            &["filament.material"],
        ),
        json_text(
            engine,
            Expr::col(("s", "details")),
            &["filament", "material"],
        ),
    ]);
    Func::lower(trim_spaces(engine, shown.into()))
        .eq(Func::lower(trim_spaces(engine, Expr::val(material))))
}

/// The codes of the spools `filter` keeps, newest first.
pub async fn codes(pool: &Pool, filter: &Filter<'_>) -> sqlx::Result<Vec<String>> {
    let engine = pool.engine();
    let state: Expr = Expr::case(Expr::col(("s", "on_order")), "on_order")
        .case(Expr::col(("s", "archived_at")).is_null(), "in_stock")
        .finally("used_up")
        .into();
    let color = Func::lower(uuid_text(engine, Expr::col(("s", "catalog_id"))));
    query_pool!(
        pool,
        Query::select()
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
            .and_where_option(filter.tag.as_deref().map(|tag| has_tag(engine, tag)))
            .and_where_option(
                filter
                    .material
                    .map(|material| material_matches(engine, material))
            )
            .and_where_option((!filter.removed).then(|| Expr::col(("s", "removed_at")).is_null()))
            .order_by(("s", "created_at"), Order::Desc)
            .order_by(("s", "number"), Order::Desc),
        query_scalar_with,
        fetch_all
    )
}
