use chrono::{DateTime, Utc};
use filament::place::Spot;
use sea_query::{
    CaseStatement, Expr, ExprTrait, Func, JoinType, LockType, PostgresQueryBuilder, Query,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use super::{Home, Landing, PlaceFacts, Where};
use crate::{history::Change, places};

/// Hold the place so a resize waits until this move is stored.
pub(super) async fn facts(change: &mut Change<'_>, code: &str) -> sqlx::Result<Option<PlaceFacts>> {
    let (sql, args) = Query::select()
        .columns(["id", "kind", "column_count", "row_count", "position_count"])
        .from("places")
        .and_where(Expr::col("code").eq(places::normal(code)))
        .lock(LockType::Share)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **change)
        .await
}

/// The place and the spot or position as a person reads them.
pub(crate) async fn spot_text(
    change: &mut Change<'_>,
    place: Uuid,
    spot: Option<Spot>,
    position: Option<i32>,
) -> sqlx::Result<Option<String>> {
    let caption = Func::cust("spot_text").args(
        ["name", "column_count", "row_count"]
            .map(Expr::col)
            .into_iter()
            .chain([
                Expr::val(spot.map(|spot| spot.column)),
                Expr::val(spot.map(|spot| spot.row)),
                Expr::val(position),
            ]),
    );
    let (sql, args) = Query::select()
        .expr(caption)
        .from("filament_places")
        .and_where(Expr::col("id").eq(place))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **change)
        .await
}

pub(super) async fn current_spot(change: &mut Change<'_>, spool: Uuid) -> sqlx::Result<Where> {
    let (sql, args) = Query::select()
        .columns(["place_id", "spot_column", "spot_row", "position"])
        .from("spools")
        .and_where(Expr::col("id").eq(spool))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **change)
        .await
}

pub(super) async fn seen(
    change: &mut Change<'_>,
    spool: Uuid,
    place: Option<Uuid>,
    position: Option<i32>,
    seen_at: DateTime<Utc>,
) -> sqlx::Result<()> {
    let (sql, args) = Query::update()
        .table("spools")
        .value("place_id", place)
        .value("spot_column", Expr::null())
        .value("spot_row", Expr::null())
        .value("position", position)
        .value("placed_at", seen_at)
        .and_where(Expr::col("id").eq(spool))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **change)
        .await?;
    Ok(())
}

pub(super) async fn place_kind(
    change: &mut Change<'_>,
    code: &str,
) -> sqlx::Result<Option<String>> {
    let (sql, args) = Query::select()
        .column("kind")
        .from("places")
        .and_where(Expr::col("code").eq(places::normal(code)))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **change)
        .await
}

pub(super) async fn land(
    change: &mut Change<'_>,
    spool: Uuid,
    landing: &Landing,
) -> sqlx::Result<()> {
    let storage = landing
        .place
        .as_ref()
        .is_some_and(|place| place.grid().is_some());
    let home = |value: Expr, column| {
        CaseStatement::new()
            .case(Expr::val(storage), value)
            .finally(Expr::col(column))
    };
    let column = landing.spot.map(|spot| spot.column);
    let row = landing.spot.map(|spot| spot.row);
    let (sql, args) = Query::update()
        .table("spools")
        .value("place_id", landing.target)
        .value("spot_column", column)
        .value("spot_row", row)
        .value("position", landing.position)
        .value("placed_at", Func::cust("clock_timestamp"))
        .value(
            "home_place_id",
            home(Expr::val(landing.target), "home_place_id"),
        )
        .value("home_column", home(Expr::val(column), "home_column"))
        .value("home_row", home(Expr::val(row), "home_row"))
        .and_where(Expr::col("id").eq(spool))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **change)
        .await?;
    Ok(())
}

pub(super) async fn spool_home(change: &mut Change<'_>, spool: Uuid) -> sqlx::Result<Home> {
    let (sql, args) = Query::select()
        .expr_as(Expr::col(("h", "code")), "home_code")
        .columns([("s", "home_column"), ("s", "home_row")])
        .from_as("spools", "s")
        .join_as(
            JoinType::LeftJoin,
            "places",
            "h",
            Expr::col(("h", "id")).equals(("s", "home_place_id")),
        )
        .and_where(Expr::col(("s", "id")).eq(spool))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **change)
        .await
}
