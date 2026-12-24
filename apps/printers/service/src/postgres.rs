//! PostgreSQL expressions shared by Machines stores. Keep dialect-specific
//! syntax here while the stores own the statements and their transactions.

use sea_query::{
    BinOper, Expr, ExprTrait, Func, Query, SelectStatement,
    extension::postgres::{PgExpr, PgFunc},
};

pub(crate) fn json<T: serde::Serialize>(value: T) -> sqlx::Result<serde_json::Value> {
    serde_json::to_value(value).map_err(|error| sqlx::Error::Encode(Box::new(error)))
}

pub(crate) fn epoch(value: Expr) -> Expr {
    Func::cast_as(epoch_numeric(value), "float8").into()
}

pub(crate) fn epoch_numeric(value: Expr) -> Expr {
    Expr::cust_with_expr("extract(epoch from $1)", value)
}

/// Multiple replay and placement reads must see the same snapshot, with no writes.
pub(crate) async fn read_snapshot(
    pool: &sqlx::PgPool,
) -> sqlx::Result<sqlx::PgTransaction<'static>> {
    pool.begin_with("begin isolation level repeatable read read only")
        .await
}

pub(crate) fn is_distinct_from(left: Expr, right: impl Into<Expr>) -> Expr {
    left.binary(BinOper::Custom("IS DISTINCT FROM"), right)
}

pub(crate) fn is_not_distinct_from(left: Expr, right: impl Into<Expr>) -> Expr {
    left.binary(BinOper::Custom("IS NOT DISTINCT FROM"), right)
}

pub(crate) fn uuid() -> Expr {
    PgFunc::gen_random_uuid().into()
}

pub(crate) fn minute_ago() -> Expr {
    Expr::cust("now() - interval '1 minute'")
}

pub(crate) fn hours_from_now(hours: i32) -> Expr {
    Expr::cust_with_expr("now() + make_interval(hours => $1)", Expr::val(hours))
}

pub(crate) fn overlay_revision() -> Expr {
    // SeaQuery treats brackets as a quoted token and won't substitute expression
    // placeholders inside them. This fixed projection is shared with token creation.
    Expr::cust("array[connection_revision, camera_revision, still_revision, webcam_revision]")
}

pub(crate) fn without_connection_details(details: Expr) -> Expr {
    Expr::cust_with_expr("$1 - 'configured_mode' - 'firmware_version'", details)
}

pub(crate) fn selectable_webcam(uid: &str) -> SelectStatement {
    let device = Expr::col("device");
    Query::select()
        .expr(1)
        .from_function(
            Func::cust("jsonb_array_elements").arg(Expr::col("webcams")),
            "device",
        )
        .and_where(device.clone().cast_json_field("uid").eq(uid))
        .and_where(device.clone().cast_json_field("enabled").eq("true"))
        .and_where(
            device
                .clone()
                .cast_json_field("url")
                .is_not_null()
                .or(device.cast_json_field("signaling").is_not_null()),
        )
        .take()
}

pub(crate) fn first_text_element(array: Expr) -> Expr {
    Expr::cust_with_expr("($1::text[])[1]", array)
}
