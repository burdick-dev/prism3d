use crate::database::{Pool, query_pool, query_tx};
use filament::place::{CheckedPlace, Grid};
use sea_query::{Asterisk, Expr, ExprTrait, Func, Order, Query, SelectStatement};
use sqlx::types::Json;
use uuid::Uuid;

use crate::{
    details::Stored,
    history::Change,
    printer_places::{attached, current_holder},
};

pub(super) async fn locked(
    change: &mut Change<'_>,
    code: &str,
) -> sqlx::Result<Option<(Uuid, String)>> {
    query_tx!(
        &mut *change,
        Query::select()
            .columns(["id", "kind"])
            .from("places")
            .and_where(Expr::col("code").eq(code))
            .lock_exclusive(),
        query_as_with,
        fetch_optional
    )
}

pub(super) async fn add(pool: &Pool, place: &CheckedPlace) -> sqlx::Result<String> {
    let last = Func::coalesce([Func::max(Expr::col("position")).into(), Expr::val(0_i32)]);
    let next = Query::select().expr(last.add(1_i32)).from("places").take();
    query_pool!(
        pool,
        Query::insert()
            .into_table("places")
            .columns([
                "id",
                "code",
                "kind",
                "name",
                "column_count",
                "row_count",
                "dehumidifier",
                "position",
            ])
            .values([
                Expr::val(Uuid::new_v4()),
                crate::database::place_code(pool.engine()),
                Expr::val(place.kind.as_str()),
                Expr::val(place.name.as_str()),
                Expr::val(place.grid.map(|grid| grid.columns)),
                Expr::val(place.grid.map(|grid| grid.rows)),
                Expr::val(place.dehumidifier),
                next.into(),
            ])
            .expect("the new place supplies a value for each column")
            .returning_col("code"),
        query_scalar_with,
        fetch_one
    )
}

pub(super) async fn rename(change: &mut Change<'_>, id: Uuid, name: String) -> sqlx::Result<()> {
    query_tx!(
        &mut *change,
        Query::update()
            .table("places")
            .value("name", name)
            .and_where(Expr::col("id").eq(id)),
        query_with,
        execute
    )?;
    Ok(())
}

pub(super) async fn reported(change: &mut Change<'_>, id: Uuid) -> sqlx::Result<bool> {
    query_tx!(
        &mut *change,
        Query::select()
            .expr(Expr::cust(attached!()).or(Expr::cust(current_holder!())))
            .from_as("places", "p")
            .and_where(Expr::col(("p", "id")).eq(id)),
        query_scalar_with,
        fetch_one
    )
}

pub(super) async fn spools_losing_space(
    change: &mut Change<'_>,
    id: Uuid,
    grid: Grid,
) -> sqlx::Result<Vec<(String, Json<Stored>)>> {
    let loses = |place, column, row| {
        Expr::col(("s", place)).eq(id).and(
            Expr::col(("s", column))
                .gt(grid.columns)
                .or(Expr::col(("s", row)).gt(grid.rows)),
        )
    };
    query_tx!(
        &mut *change,
        Query::select()
            .column(("s", "code"))
            .expr(crate::database::expressions::stored_spool(change.engine()))
            .from_as("spools", "s")
            .and_where(Expr::col(("s", "archived_at")).is_null())
            .and_where(loses("place_id", "spot_column", "spot_row").or(loses(
                "home_place_id",
                "home_column",
                "home_row",
            )))
            .order_by(("s", "number"), Order::Asc),
        query_as_with,
        fetch_all
    )
}

pub(super) async fn edit(
    change: &mut Change<'_>,
    id: Uuid,
    place: &CheckedPlace,
) -> sqlx::Result<()> {
    query_tx!(
        &mut *change,
        Query::update()
            .table("places")
            .value("name", place.name.as_str())
            .value("column_count", place.grid.map(|grid| grid.columns))
            .value("row_count", place.grid.map(|grid| grid.rows))
            .value("dehumidifier", place.dehumidifier)
            .and_where(Expr::col("id").eq(id)),
        query_with,
        execute
    )?;
    Ok(())
}

pub(super) async fn is_machine_place(pool: &Pool, code: &str) -> sqlx::Result<bool> {
    let probe = Query::select()
        .expr(Expr::val(1_i32))
        .from("places")
        .and_where(Expr::col("code").eq(code))
        .and_where(Expr::col("kind").is_in(["ams", "external"]))
        .take();
    query_pool!(
        pool,
        Query::select().expr(Expr::exists(probe)),
        query_scalar_with,
        fetch_one
    )
}

pub(super) async fn remaining_spools(change: &mut Change<'_>, id: Uuid) -> sqlx::Result<i64> {
    query_tx!(
        &mut *change,
        Query::select()
            .expr(Func::count(Expr::col(Asterisk)))
            .from("spools")
            .and_where(Expr::col("place_id").eq(id))
            .and_where(Expr::col("archived_at").is_null()),
        query_scalar_with,
        fetch_one
    )
}

pub(super) async fn remove(change: &mut Change<'_>, id: Uuid) -> sqlx::Result<()> {
    for columns in [
        ["place_id", "spot_column", "spot_row"],
        ["home_place_id", "home_column", "home_row"],
    ] {
        query_tx!(
            &mut *change,
            Query::update()
                .table("spools")
                .values(columns.map(|column| (column, Expr::null())))
                .and_where(Expr::col(columns[0]).eq(id)),
            query_with,
            execute
        )?;
    }
    query_tx!(
        &mut *change,
        Query::delete()
            .from_table("places")
            .and_where(Expr::col("id").eq(id)),
        query_with,
        execute
    )?;
    Ok(())
}

fn dryer_records(table: &'static str, id: Uuid) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1_i32))
        .from(table)
        .and_where(Expr::col("place_id").eq(id))
        .take()
}

pub(super) async fn dryer_in_use(change: &mut Change<'_>, id: Uuid) -> sqlx::Result<bool> {
    let settings = dryer_records("dryer_settings", id)
        .and_where(Expr::col("tracking"))
        .take();
    let used = Expr::exists(settings)
        .or(Expr::exists(dryer_records("dryer_sessions", id)))
        .or(Expr::exists(dryer_records("drying_entries", id)));
    query_tx!(
        &mut *change,
        Query::select().expr(used),
        query_scalar_with,
        fetch_one
    )
}

pub(super) async fn shift_places(change: &mut Change<'_>, count: i32) -> sqlx::Result<()> {
    query_tx!(
        &mut *change,
        Query::update()
            .table("places")
            .value("position", Expr::col("position").add(count)),
        query_with,
        execute
    )?;
    Ok(())
}

pub(super) async fn set_order(
    change: &mut Change<'_>,
    code: &str,
    position: i32,
) -> sqlx::Result<()> {
    query_tx!(
        &mut *change,
        Query::update()
            .table("places")
            .value("position", position)
            .and_where(Expr::col("code").eq(code)),
        query_with,
        execute
    )?;
    Ok(())
}
