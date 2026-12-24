use chrono::{DateTime, Utc};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement, extension::postgres::PgFunc,
};
use uuid::Uuid;

use super::{RunRow, Timing, selection};
use crate::Mode;
use crate::database::expressions::stored_spool;
use crate::database::{Engine, Pool, Transaction, clock, query_pool, query_tx};

pub(super) async fn insert(
    db: &mut Transaction<'_>,
    place: Option<Uuid>,
    timing: &Timing,
    seconds: i64,
    notes: Option<&str>,
) -> sqlx::Result<Uuid> {
    let id = Uuid::new_v4();
    query_tx!(
        db,
        Query::insert()
            .into_table("drying_entries")
            .columns([
                "id",
                "place_id",
                "started_at",
                "temperature_celsius",
                "duration_seconds",
                "notes",
            ])
            .values_panic([
                id.into(),
                place.into(),
                timing.started_at.into(),
                timing.temperature_celsius.into(),
                seconds.into(),
                notes.into(),
            ])
            .returning_col("id"),
        query_scalar_with,
        fetch_one
    )
}

pub(super) async fn link_spools(
    db: &mut Transaction<'_>,
    id: Uuid,
    spools: Vec<Uuid>,
) -> sqlx::Result<()> {
    let mut links = Query::select();
    links.expr(Expr::val(id));
    match db.engine() {
        Engine::Postgres => {
            links.expr(Func::cust("unnest").arg(Expr::val(spools).cast_as("uuid[]")));
        }
        Engine::Sqlite => {
            links
                .column("spool_id")
                .from_subquery(selection::sqlite_spools(&spools), "selected");
        }
    }
    query_tx!(
        db,
        Query::insert()
            .into_table("drying_entry_spools")
            .columns(["drying_entry_id", "spool_id"])
            .select_from(links)
            .expect("the entry and spool selections match the link columns"),
        query_with,
        execute
    )?;
    Ok(())
}

pub(super) async fn correct(
    db: &mut Transaction<'_>,
    id: Uuid,
    timing: &Timing,
    seconds: i64,
    notes: Option<Option<&str>>,
) -> sqlx::Result<bool> {
    let mut query = Query::update();
    query
        .table("drying_entries")
        .value("temperature_celsius", timing.temperature_celsius)
        .value("duration_seconds", seconds)
        .value("started_at", timing.started_at)
        .value("updated_at", clock(db.engine()))
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("ams_spot_id").is_null())
        .and_where(Expr::col("automatic_session_id").is_null());
    if let Some(notes) = notes {
        query.value("notes", notes);
    }
    let result = query_tx!(db, query, query_with, execute)?;
    Ok(result.rows_affected() > 0)
}

pub(super) async fn from_ams(db: &mut Transaction<'_>, id: Uuid) -> sqlx::Result<Option<bool>> {
    query_tx!(
        db,
        Query::select()
            .expr(Expr::col("ams_spot_id").is_not_null())
            .from("drying_entries")
            .and_where(Expr::col("id").eq(id)),
        query_scalar_with,
        fetch_optional
    )
}

fn entries_with_session() -> SelectStatement {
    Query::select()
        .from_as("drying_entries", "e")
        .join_as(
            JoinType::LeftJoin,
            "dryer_sessions",
            "d",
            Expr::col(("d", "id")).equals(("e", "automatic_session_id")),
        )
        .take()
}

/// The filtered IDs identify runs, but the ordered aggregates name every participant.
pub(super) async fn runs(
    db: &mut Transaction<'_>,
    spools: &[Uuid],
    mode: Mode,
) -> sqlx::Result<Vec<RunRow>> {
    let engine = db.engine();
    let requested = |column: Expr| match engine {
        Engine::Postgres => column.eq(PgFunc::any(spools.to_vec())),
        Engine::Sqlite => column.in_subquery(selection::sqlite_spools(spools)),
    };
    let matching = Query::select()
        .column("drying_entry_id")
        .from("drying_entry_spools")
        .and_where(requested(Expr::col("spool_id")))
        .take();
    // Only bundled Filament exposes the AMS unit name.
    let unit = match mode {
        Mode::Standalone | Mode::HomeAssistant => Expr::cust("CAST(NULL AS TEXT)"),
        Mode::Bundled => Expr::col(("e", "ams_unit_name")),
    };
    let requested_spools = Expr::cust_with_expr(
        match engine {
            Engine::Postgres => "to_jsonb(array_agg(des.spool_id) FILTER (WHERE $1))",
            Engine::Sqlite => "json_group_array(hex(des.spool_id)) FILTER (WHERE ?)",
        },
        requested(Expr::col(("des", "spool_id"))),
    );
    query_tx!(
        db,
        run_projection(engine, unit, requested_spools)
            .join_as(
                JoinType::InnerJoin,
                "drying_entry_spools",
                "des",
                Expr::col(("des", "drying_entry_id")).equals(("e", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                "spools",
                "s",
                Expr::col(("s", "id")).equals(("des", "spool_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                "places",
                "p",
                Expr::col(("p", "id")).equals(("e", "place_id")),
            )
            .and_where(Expr::col(("e", "id")).in_subquery(matching))
            .group_by_columns([("e", "id"), ("p", "code"), ("p", "name"), ("d", "id")])
            .order_by(("e", "started_at"), Order::Desc)
            .order_by(("e", "id"), Order::Asc),
        query_as_with,
        fetch_all
    )
}

fn run_projection(engine: Engine, unit: Expr, requested_spools: Expr) -> SelectStatement {
    entries_with_session()
        .columns([
            ("e", "id"),
            ("e", "started_at"),
            ("e", "temperature_celsius"),
            ("e", "notes"),
            ("e", "updated_at"),
            ("e", "automatic_session_id"),
            ("d", "target_temperature_celsius"),
            ("d", "target_seconds"),
            ("d", "peak_temperature_celsius"),
        ])
        .expr_as(Expr::col(("p", "code")), "place_code")
        .expr_as(Expr::col(("p", "name")), "place_name")
        .expr_as(
            Expr::col(("e", "duration_seconds"))
                .cast_as("double precision")
                .div(3600),
            "hours",
        )
        .expr_as(
            Func::coalesce([Expr::col(("d", "corrected")), false.into()]),
            "corrected",
        )
        .expr_as(
            Expr::col(("d", "detected_end")).is_not_null(),
            "detected_finish",
        )
        .expr_as(Expr::col(("d", "peak_watts")), "session_peak_watts")
        .expr_as(Expr::col(("d", "energy_kwh")), "session_energy_kwh")
        .expr_as(Expr::col(("e", "ams_spot_id")).is_not_null(), "from_ams")
        .expr_as(unit, "unit")
        .expr_as(requested_spools, "requested_spools")
        .expr_as(ordered_spools(engine, Expr::col(("s", "code"))), "codes")
        .expr_as(ordered_spools(engine, stored_spool(engine)), "details")
        .take()
}

fn ordered_spools(engine: Engine, expr: Expr) -> Expr {
    Expr::cust_with_expr(
        match engine {
            Engine::Postgres => "to_jsonb(array_agg($1 ORDER BY s.number))",
            Engine::Sqlite => "json_group_array(? ORDER BY s.number)",
        },
        expr,
    )
}

pub(super) async fn last_dried(pool: &Pool) -> sqlx::Result<Vec<(Uuid, DateTime<Utc>)>> {
    query_pool!(
        pool,
        entries_with_session()
            .column(("e", "place_id"))
            .expr(Func::max(Func::coalesce([
                Expr::col(("d", "started_at")),
                Expr::col(("e", "started_at")),
            ])))
            .and_where(Expr::col(("e", "place_id")).is_not_null())
            .group_by_col(("e", "place_id")),
        query_as_with,
        fetch_all
    )
}
