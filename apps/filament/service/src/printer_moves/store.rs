use chrono::{DateTime, Utc};
use sea_query::{
    Asterisk, BinOper, Expr, ExprTrait, Func, JoinType, LockType, OnConflict, Order,
    PostgresQueryBuilder, Query, extension::postgres::PgFunc,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use super::Placed;
use crate::history::Change;

const REPORTS: &str = "printer_reports_applied";
const PLACEMENT: [&str; 4] = ["id", "placed_at", "place_id", "position"];

fn moveable_spool() -> Expr {
    Expr::col(("s", "archived_at"))
        .is_null()
        .and(Expr::col(("s", "removed_at")).is_null())
        .and(Expr::col(("s", "on_order")).not())
}

pub(super) async fn mark_report(
    tx: &mut Change<'_>,
    place: Uuid,
    position: i32,
    observed: DateTime<Utc>,
) -> sqlx::Result<bool> {
    let conflict = OnConflict::columns(["place_id", "position"])
        .update_column("seen_at")
        .action_and_where(Expr::col((REPORTS, "seen_at")).lt(Expr::col(("excluded", "seen_at"))))
        .to_owned();
    let (sql, args) = Query::insert()
        .into_table(REPORTS)
        .columns(["place_id", "position", "seen_at"])
        .values([Expr::val(place), Expr::val(position), Expr::val(observed)])
        .expect("every stored report column has one value")
        .on_conflict(conflict)
        .returning(Query::returning().expr(Expr::val(true)))
        .build_sqlx(PostgresQueryBuilder);
    let fresh: Option<bool> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(fresh.is_some())
}

pub(super) async fn place_and_machine(
    tx: &mut Change<'_>,
    place: Uuid,
    machine: Uuid,
) -> sqlx::Result<(bool, String)> {
    let (sql, args) = Query::select()
        .expr(Expr::col(("p", "kind")).eq("ams"))
        .column(("m", "name"))
        .from_as("places", "p")
        .join_as(
            JoinType::InnerJoin,
            "filament_machine_display",
            "m",
            Expr::col(("m", "id")).eq(machine),
        )
        .and_where(Expr::col(("p", "id")).eq(place))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **tx)
        .await
}

pub(super) async fn occupants(
    tx: &mut Change<'_>,
    place: Uuid,
    position: Option<i32>,
) -> sqlx::Result<Vec<Placed>> {
    let (sql, args) = Query::select()
        .columns(PLACEMENT.map(|col| ("s", col)))
        .from_as("spools", "s")
        .and_where(Expr::col(("s", "place_id")).eq(place))
        .and_where(
            Expr::col(("s", "position")).binary(BinOper::Custom("IS NOT DISTINCT FROM"), position),
        )
        .and_where(moveable_spool())
        .order_by(("s", "number"), Order::Asc)
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **tx)
        .await
}

pub(super) async fn unambiguous_tag(
    tx: &mut Change<'_>,
    kind: &str,
    value: &str,
) -> sqlx::Result<bool> {
    let (sql, args) = Query::select()
        .expr(Func::count(Expr::col(Asterisk)).lte(1_i64))
        .from("filament_slot_display")
        .and_where(Expr::col("loaded"))
        .and_where(Expr::col("tag_kind").eq(kind))
        .and_where(Expr::col("tag").eq(value))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **tx)
        .await
}

pub(super) async fn tagged(
    tx: &mut Change<'_>,
    kind: &str,
    value: &str,
    observed_at: DateTime<Utc>,
) -> sqlx::Result<Option<Placed>> {
    // Don't let a historical report move a spool to which the tag was linked later.
    let (sql, args) = Query::select()
        .columns(PLACEMENT.map(|col| ("s", col)))
        .from_as("spool_tags", "t")
        .join_as(
            JoinType::InnerJoin,
            "spools",
            "s",
            Expr::col(("s", "id")).equals(("t", "spool_id")),
        )
        .and_where(Expr::col(("t", "kind")).eq(kind))
        .and_where(Expr::col(("t", "value")).eq(value))
        .and_where(Expr::col(("t", "released_at")).is_null())
        .and_where(Expr::col(("t", "created_at")).lte(observed_at))
        .and_where(moveable_spool())
        .lock_with_tables(LockType::Update, ["s"])
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await
}

pub(super) async fn different_tags(
    tx: &mut Change<'_>,
    occupants: Vec<Uuid>,
    kind: &str,
    value: &str,
) -> sqlx::Result<Vec<Uuid>> {
    let (sql, args) = Query::select()
        .column("spool_id")
        .from("spool_tags")
        .and_where(Expr::col("spool_id").eq(PgFunc::any(occupants)))
        .and_where(Expr::col("released_at").is_null())
        .and_where(Expr::col("kind").eq(kind))
        .and_where(Expr::col("value").ne(value))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **tx)
        .await
}
