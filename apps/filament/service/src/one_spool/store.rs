use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use uuid::Uuid;

use super::{Event, Related, Row, Tag};
use crate::database::{
    Transaction,
    expressions::{current_spot_text, home_spot_text, in_array, price_text, stored_spool},
    query_tx,
};

const SPOOL_COLUMNS: [&str; 18] = [
    "id",
    "code",
    "bought_as",
    "bought_on",
    "seller",
    "order_number",
    "currency",
    "lot",
    "notes",
    "archived_at",
    "archive_reason",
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
    codes: &[&str],
) -> sqlx::Result<Vec<Row>> {
    let engine = connection.engine();
    let codes = codes
        .iter()
        .map(|&code| code.to_owned())
        .collect::<Vec<_>>();
    query_tx!(
        connection,
        Query::select()
            .columns(SPOOL_COLUMNS.map(|column| ("s", column)))
            .expr_as(stored_spool(engine), "details")
            .expr_as(
                Expr::col(("s", "catalog_id"))
                    .is_null()
                    .and(Expr::col(("s", "to_choose")).is_null()),
                "custom",
            )
            .expr_as(
                Expr::col(("s", "remaining_weight_grams")).cast_as("double precision"),
                "remaining_grams",
            )
            .expr_as(
                Expr::col(("s", "starting_weight_grams")).cast_as("double precision"),
                "starting_grams",
            )
            .expr_as(
                Expr::col(("s", "own_spool_weight_grams")).cast_as("double precision"),
                "own_spool_grams",
            )
            .expr_as(price_text(engine, Expr::col(("s", "price"))), "price")
            .expr_as(Expr::col(("s", "created_at")), "added_at")
            .expr_as(Expr::col(("p", "code")), "place_code")
            .expr_as(Expr::col(("p", "name")), "place_name")
            .expr_as(Expr::col(("p", "kind")), "place_kind")
            .expr_as(current_spot_text(engine), "place_path")
            .expr_as(Expr::col(("h", "code")), "home_code")
            .expr_as(home_spot_text(engine), "home_path")
            .expr_as(Expr::col(("r", "id")), "reusable_id")
            .expr_as(Expr::col(("r", "name")), "reusable_name")
            .expr_as(
                Expr::col(("r", "empty_weight_grams")).cast_as("double precision"),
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
            .and_where(in_array(engine, Expr::col(("s", "code")), codes))
            .order_by(("s", "number"), Order::Asc),
        query_as_with,
        fetch_all
    )
}

pub(super) async fn history(
    connection: &mut Transaction<'_>,
    ids: &[Uuid],
) -> sqlx::Result<Vec<Related<Event>>> {
    let requested = in_array(connection.engine(), Expr::col("spool_id"), ids.to_vec());
    query_tx!(
        connection,
        Query::select()
            .columns(["spool_id", "kind", "detail"])
            .expr_as(Expr::col("created_at"), "at")
            .from("spool_events")
            .and_where(requested)
            .order_by("spool_id", Order::Asc)
            .order_by("position", Order::Asc),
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
            .columns(["spool_id", "id", "kind", "value", "released_at"])
            .expr_as(Expr::col("created_at"), "added_at")
            .from("spool_tags")
            .and_where(requested)
            .order_by("spool_id", Order::Asc)
            .order_by("created_at", Order::Asc)
            .order_by("id", Order::Asc),
        query_as_with,
        fetch_all
    )
}
