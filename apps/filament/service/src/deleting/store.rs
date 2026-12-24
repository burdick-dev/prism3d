use rust_decimal::Decimal;
use sea_query::{Asterisk, Expr, ExprTrait, Func, OnConflict, Query, SelectStatement};
use uuid::Uuid;

use super::Moving;
use crate::database::{Engine, now, query_tx};
use crate::history::{Change, Current};

pub(super) async fn code_for(change: &mut Change<'_>, spool: Uuid) -> sqlx::Result<Option<String>> {
    query_tx!(
        &mut *change,
        Query::select()
            .column("code")
            .from("spools")
            .and_where(Expr::col("id").eq(spool)),
        query_scalar_with,
        fetch_optional
    )
}

pub(super) async fn participating(change: &mut Change<'_>, spool: Uuid) -> sqlx::Result<bool> {
    let visits = Query::select()
        .expr(Expr::Constant(1.into()))
        .from("assisted_visits")
        .and_where(Expr::col("spool_id").eq(spool))
        .take();
    query_tx!(
        &mut *change,
        Query::select().expr(Expr::exists(visits)),
        query_scalar_with,
        fetch_one
    )
}

pub(super) async fn delete_record(change: &mut Change<'_>, spool: Uuid) -> sqlx::Result<()> {
    query_tx!(
        &mut *change,
        Query::delete()
            .from_table("spools")
            .and_where(Expr::col("id").eq(spool)),
        query_with,
        execute
    )?;
    Ok(())
}

/// What the spool has recorded. Each print subtotal is cast before adding them.
pub(super) async fn recorded(change: &mut Change<'_>, id: Uuid) -> sqlx::Result<Moving> {
    let count = |table| spool_count(table, id).take();
    let engine = change.engine();
    let real = match engine {
        Engine::Postgres => "float8",
        Engine::Sqlite => "real",
    };
    let grams = |table| -> Expr {
        Query::select()
            .expr(Func::cast_as(super::prints::sum_taken(), real))
            .from(table)
            .and_where(Expr::col("spool_id").eq(id))
            .take()
            .into()
    };
    let tags = spool_count("spool_tags", id)
        .and_where(Expr::col("released_at").is_null())
        .take();
    query_tx!(
        &mut *change,
        Query::select()
            .expr_as(
                Expr::from(count("spool_prints")).add(count("client_prints")),
                "prints",
            )
            .expr_as(
                grams_at_scale(engine, grams("spool_prints").add(grams("client_prints"))),
                "grams"
            )
            .expr_as(count("drying_entry_spools"), "drying_runs")
            .expr_as(tags, "tags")
            .expr_as(count("client_usage_reports"), "job_records"),
        query_as_with,
        fetch_one
    )
}

fn spool_count(table: &'static str, id: Uuid) -> SelectStatement {
    Query::select()
        .expr(Func::count(Expr::col(Asterisk)))
        .from(table)
        .and_where(Expr::col("spool_id").eq(id))
        .take()
}

pub(super) async fn deduct(
    change: &mut Change<'_>,
    spool: Uuid,
    taken: Decimal,
) -> sqlx::Result<()> {
    let remaining = grams_at_scale(
        change.engine(),
        Expr::col("remaining_weight_grams").sub(taken),
    );
    query_tx!(
        &mut *change,
        Query::update()
            .table("spools")
            .value("remaining_weight_grams", remaining)
            .and_where(Expr::col("id").eq(spool)),
        query_with,
        execute
    )?;
    Ok(())
}

pub(super) fn grams_at_scale(engine: Engine, grams: Expr) -> Expr {
    match engine {
        Engine::Postgres => grams,
        Engine::Sqlite => Func::round_with_precision(grams, Expr::Constant(3.into())).into(),
    }
}

pub(super) async fn move_drying_runs(
    change: &mut Change<'_>,
    from: Uuid,
    to: Uuid,
) -> sqlx::Result<()> {
    let runs = Query::select()
        .column("drying_entry_id")
        .expr(to)
        .from("drying_entry_spools")
        .and_where(Expr::col("spool_id").eq(from))
        .take();
    query_tx!(
        &mut *change,
        Query::insert()
            .into_table("drying_entry_spools")
            .columns(["drying_entry_id", "spool_id"])
            .select_from(runs)
            .expect("the drying link keeps its run and receives a replacement spool")
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
        query_with,
        execute
    )?;
    query_tx!(
        &mut *change,
        Query::delete()
            .from_table("drying_entry_spools")
            .and_where(Expr::col("spool_id").eq(from)),
        query_with,
        execute
    )?;
    Ok(())
}

pub(super) async fn move_usage_reports(
    change: &mut Change<'_>,
    from: Uuid,
    to: Uuid,
) -> sqlx::Result<()> {
    query_tx!(
        &mut *change,
        Query::update()
            .table("client_usage_reports")
            .value("spool_id", to)
            .and_where(Expr::col("spool_id").eq(from)),
        query_with,
        execute
    )?;
    Ok(())
}

pub(super) async fn move_tags(
    change: &mut Change<'_>,
    from: Uuid,
    to: &Current,
) -> sqlx::Result<()> {
    // A used-up replacement holds no active tag, but an already released tag keeps its timestamp.
    let released = Expr::col("released_at");
    let released_now = match change.engine() {
        Engine::Postgres => Func::cust("now").into(),
        Engine::Sqlite => now(Engine::Sqlite),
    };
    let set_released = Expr::case(
        Expr::val(to.archived),
        Func::coalesce([released.clone(), released_now]),
    )
    .finally(released);
    query_tx!(
        &mut *change,
        Query::update()
            .table("spool_tags")
            .value("spool_id", to.id)
            .value("released_at", set_released)
            .and_where(Expr::col("spool_id").eq(from)),
        query_with,
        execute
    )?;
    Ok(())
}
