use sea_query::{
    BinOper, Expr, ExprTrait, Func, JoinType, LockType, Order, PostgresQueryBuilder, Query,
};
use sea_query_sqlx::SqlxBinder;
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use crate::{history::Change, printer_places::current_holder};

/// A position may be empty, so locking just the occupant would not serialize assignments.
pub(crate) async fn lock(change: &mut Change<'_>, place: Uuid) -> sqlx::Result<()> {
    let key = Func::cust("hashtextextended")
        .arg(Func::cast_as(Expr::val(place), "text"))
        .arg(0_i64);
    let (sql, args) = Query::select()
        .expr(Func::cust("pg_advisory_xact_lock").arg(key))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **change)
        .await?;
    Ok(())
}

pub(super) async fn occupants(
    change: &mut Change<'_>,
    place: Uuid,
    position: Option<i32>,
) -> sqlx::Result<Vec<String>> {
    let (sql, args) = Query::select()
        .column("code")
        .from("spools")
        .and_where(Expr::col("place_id").eq(place))
        .and_where(Expr::col("position").binary(BinOper::Custom("IS NOT DISTINCT FROM"), position))
        .and_where(Expr::col("archived_at").is_null())
        .order_by("number", Order::Asc)
        .lock(LockType::Update)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **change)
        .await
}

pub(super) async fn is_machine_target(
    pool: &PgPool,
    code: &str,
    position: Option<i32>,
) -> sqlx::Result<bool> {
    let target = Query::select()
        .expr(Expr::val(1_i32))
        .from("places")
        .and_where(Expr::col("code").eq(code))
        .and_where(
            Expr::col("kind").eq("external").or(Expr::col("kind")
                .eq("ams")
                .and(Expr::val(position.is_some()))),
        )
        .take();
    let (sql, args) = Query::select()
        .expr(Expr::exists(target))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
}

pub(super) async fn transfer_candidate(
    change: &mut Change<'_>,
    target: Uuid,
    code: &str,
    source: &str,
) -> sqlx::Result<Option<Uuid>> {
    let (sql, args) = Query::select()
        .column(("s", "id"))
        .from_as("spools", "s")
        .join_as(
            JoinType::InnerJoin,
            "places",
            "source",
            Expr::col(("source", "id")).equals(("s", "place_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            "places",
            "target",
            Expr::col(("target", "id"))
                .eq(target)
                .and(Expr::col(("target", "kind")).eq("external")),
        )
        .and_where(Expr::col(("s", "code")).eq(code))
        .and_where(Expr::col(("source", "code")).eq(source))
        .lock_with_tables(LockType::Update, ["s"])
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **change)
        .await
}

pub(super) async fn current_external_holder(
    change: &mut Change<'_>,
    place: Uuid,
) -> sqlx::Result<Option<Uuid>> {
    let (sql, args) = Query::select()
        .column(("p", "id"))
        .from_as("places", "p")
        .and_where(Expr::col(("p", "id")).eq(place))
        .and_where(Expr::cust(current_holder!()))
        .lock_with_tables(LockType::KeyShare, ["p"])
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **change)
        .await
}

/// PostgreSQL's data-modifying CTE records history from exactly the spools it moved.
pub(super) async fn move_occupants_to_holding(
    change: &mut Change<'_>,
    place: Uuid,
    position: Option<i32>,
    keep: Uuid,
    detail: Value,
) -> sqlx::Result<()> {
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "with gone as (update spools set place_id = null, spot_column = null, spot_row = null, \
         position = null, placed_at = clock_timestamp() \
         where place_id = $1 and position is not distinct from $2 and id <> $3 \
         and archived_at is null returning id) \
         insert into spool_events (id, spool_id, kind, detail) \
         select gen_random_uuid(), id, 'moved', $4 from gone",
    )
    .bind(place)
    .bind(position)
    .bind(keep)
    .bind(detail)
    .execute(&mut **change)
    .await?;
    Ok(())
}
