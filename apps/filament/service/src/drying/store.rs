use chrono::{DateTime, Utc};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, SelectStatement,
    extension::postgres::PgFunc,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use super::{RunRow, Timing};
use crate::{Mode, details::stored};

pub(super) async fn insert(
    db: &mut PgConnection,
    place: Option<Uuid>,
    timing: &Timing,
    seconds: i64,
    notes: Option<&str>,
) -> sqlx::Result<Uuid> {
    let (sql, args) = Query::insert()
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
            Func::cust("gen_random_uuid").into(),
            place.into(),
            timing.started_at.into(),
            timing.temperature_celsius.into(),
            seconds.into(),
            notes.into(),
        ])
        .returning_col("id")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(db)
        .await
}

pub(super) async fn link_spools(
    db: &mut PgConnection,
    id: Uuid,
    spools: Vec<Uuid>,
) -> sqlx::Result<()> {
    let links = Query::select()
        .expr(Expr::val(id))
        .expr(Func::cust("unnest").arg(Expr::val(spools).cast_as("uuid[]")))
        .take();
    let (sql, args) = Query::insert()
        .into_table("drying_entry_spools")
        .columns(["drying_entry_id", "spool_id"])
        .select_from(links)
        .expect("the entry and spool selections match the link columns")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn correct(
    db: &mut PgConnection,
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
        .value("updated_at", Func::cust("clock_timestamp"))
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("ams_spot_id").is_null())
        .and_where(Expr::col("automatic_session_id").is_null());
    if let Some(notes) = notes {
        query.value("notes", notes);
    }
    let (sql, args) = query.build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(result.rows_affected() > 0)
}

pub(super) async fn from_ams(db: &mut PgConnection, id: Uuid) -> sqlx::Result<Option<bool>> {
    let (sql, args) = Query::select()
        .expr(Expr::col("ams_spot_id").is_not_null())
        .from("drying_entries")
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await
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
    db: &mut PgConnection,
    spools: &[Uuid],
    mode: Mode,
) -> sqlx::Result<Vec<RunRow>> {
    let requested = PgFunc::any(spools.to_vec());
    let matching = Query::select()
        .column("drying_entry_id")
        .from("drying_entry_spools")
        .and_where(Expr::col("spool_id").eq(requested.clone()))
        .take();
    // Only bundled Filament exposes the AMS unit name.
    let unit = match mode {
        Mode::Standalone | Mode::HomeAssistant => Expr::cust("NULL::text"),
        Mode::Bundled => Expr::col(("e", "ams_unit_name")),
    };
    let (sql, args) = entries_with_session()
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
                .cast_as("float8")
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
        .expr_as(
            Expr::cust_with_expr(
                "array_agg(des.spool_id) FILTER (WHERE $1)",
                Expr::col(("des", "spool_id")).eq(requested),
            ),
            "requested_spools",
        )
        .expr_as(ordered_spools(Expr::col(("s", "code"))), "codes")
        .expr_as(ordered_spools(Expr::cust(stored!())), "details")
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
        .order_by(("e", "id"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(db)
        .await
}

fn ordered_spools(expr: Expr) -> Expr {
    Expr::cust_with_expr("array_agg($1 ORDER BY s.number)", expr)
}

pub(super) async fn last_dried(pool: &PgPool) -> sqlx::Result<Vec<(Uuid, DateTime<Utc>)>> {
    let (sql, args) = entries_with_session()
        .column(("e", "place_id"))
        .expr(Func::max(Func::coalesce([
            Expr::col(("d", "started_at")),
            Expr::col(("e", "started_at")),
        ])))
        .and_where(Expr::col(("e", "place_id")).is_not_null())
        .group_by_col(("e", "place_id"))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}
