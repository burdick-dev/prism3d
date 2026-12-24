use crate::database::{clock, expressions, query_tx};
use chrono::{DateTime, Utc};
use filament::place::Spot;
use sea_query::{CaseStatement, Expr, ExprTrait, JoinType, LockType, Query};
use uuid::Uuid;

use super::{Home, Landing, PlaceFacts, Where};
use crate::{history::Change, places};

/// Hold the place so a resize waits until this move is stored.
pub(super) async fn facts(change: &mut Change<'_>, code: &str) -> sqlx::Result<Option<PlaceFacts>> {
    query_tx!(
        &mut *change,
        Query::select()
            .columns(["id", "kind", "column_count", "row_count", "position_count"])
            .from("places")
            .and_where(Expr::col("code").eq(places::normal(code)))
            .lock(LockType::Share),
        query_as_with,
        fetch_optional
    )
}

/// The place and the spot or position as a person reads them.
pub(crate) async fn spot_text(
    change: &mut Change<'_>,
    place: Uuid,
    spot: Option<Spot>,
    position: Option<i32>,
) -> sqlx::Result<Option<String>> {
    let caption = expressions::spot_text(
        change.engine(),
        [
            Expr::col("name"),
            Expr::col("column_count"),
            Expr::col("row_count"),
            Expr::val(spot.map(|spot| spot.column)),
            Expr::val(spot.map(|spot| spot.row)),
            Expr::val(position),
        ],
    );
    query_tx!(
        &mut *change,
        Query::select()
            .expr(caption)
            .from("filament_places")
            .and_where(Expr::col("id").eq(place)),
        query_scalar_with,
        fetch_optional
    )
}

pub(super) async fn current_spot(change: &mut Change<'_>, spool: Uuid) -> sqlx::Result<Where> {
    query_tx!(
        &mut *change,
        Query::select()
            .columns(["place_id", "spot_column", "spot_row", "position"])
            .from("spools")
            .and_where(Expr::col("id").eq(spool)),
        query_as_with,
        fetch_one
    )
}

pub(super) async fn seen(
    change: &mut Change<'_>,
    spool: Uuid,
    place: Option<Uuid>,
    position: Option<i32>,
    seen_at: DateTime<Utc>,
) -> sqlx::Result<()> {
    query_tx!(
        &mut *change,
        Query::update()
            .table("spools")
            .value("place_id", place)
            .value("spot_column", Expr::null())
            .value("spot_row", Expr::null())
            .value("position", position)
            .value("placed_at", seen_at)
            .and_where(Expr::col("id").eq(spool)),
        query_with,
        execute
    )?;
    Ok(())
}

pub(super) async fn place_kind(
    change: &mut Change<'_>,
    code: &str,
) -> sqlx::Result<Option<String>> {
    query_tx!(
        &mut *change,
        Query::select()
            .column("kind")
            .from("places")
            .and_where(Expr::col("code").eq(places::normal(code))),
        query_scalar_with,
        fetch_optional
    )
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
    query_tx!(
        &mut *change,
        Query::update()
            .table("spools")
            .value("place_id", landing.target)
            .value("spot_column", column)
            .value("spot_row", row)
            .value("position", landing.position)
            .value("placed_at", clock(change.engine()))
            .value(
                "home_place_id",
                home(Expr::val(landing.target), "home_place_id"),
            )
            .value("home_column", home(Expr::val(column), "home_column"))
            .value("home_row", home(Expr::val(row), "home_row"))
            .and_where(Expr::col("id").eq(spool)),
        query_with,
        execute
    )?;
    Ok(())
}

pub(super) async fn spool_home(change: &mut Change<'_>, spool: Uuid) -> sqlx::Result<Home> {
    query_tx!(
        &mut *change,
        Query::select()
            .expr_as(Expr::col(("h", "code")), "home_code")
            .columns([("s", "home_column"), ("s", "home_row")])
            .from_as("spools", "s")
            .join_as(
                JoinType::LeftJoin,
                "places",
                "h",
                Expr::col(("h", "id")).equals(("s", "home_place_id")),
            )
            .and_where(Expr::col(("s", "id")).eq(spool)),
        query_as_with,
        fetch_one
    )
}
