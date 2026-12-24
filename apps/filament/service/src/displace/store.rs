use sea_query::{
    BinOper, Expr, ExprTrait, Func, JoinType, LockType, Order, PostgresQueryBuilder, Query,
};
use sea_query_sqlx::SqlxBinder;
use serde_json::Value;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use crate::{
    database::{Engine, Pool, Transaction, now, query_pool, query_tx},
    history::{self, Change},
};

/// A position may be empty, so locking just the occupant would not serialize assignments.
pub(crate) async fn lock(change: &mut Change<'_>, place: Uuid) -> sqlx::Result<()> {
    // BEGIN IMMEDIATE already fences an empty SQLite position.
    let Transaction::Postgres(change) = change else {
        return Ok(());
    };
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
    let mut statement = Query::select();
    statement
        .column("code")
        .from("spools")
        .and_where(in_position(place, position))
        .order_by("number", Order::Asc);
    if change.engine() == Engine::Postgres {
        statement.lock(LockType::Update);
    }
    query_tx!(change, statement, query_scalar_with, fetch_all)
}

fn in_position(place: Uuid, position: Option<i32>) -> Expr {
    Expr::col("place_id")
        .eq(place)
        .and(Expr::col("position").binary(BinOper::Custom("IS NOT DISTINCT FROM"), position))
        .and(Expr::col("archived_at").is_null())
}

pub(super) async fn is_machine_target(
    pool: &Pool,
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
    let statement = Query::select().expr(Expr::exists(target)).take();
    query_pool!(pool, statement, query_scalar_with, fetch_one)
}

pub(super) async fn transfer_candidate(
    change: &mut Change<'_>,
    target: Uuid,
    code: &str,
    source: &str,
) -> sqlx::Result<Option<Uuid>> {
    let mut statement = Query::select();
    statement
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
        .and_where(Expr::col(("source", "code")).eq(source));
    if change.engine() == Engine::Postgres {
        statement.lock_with_tables(LockType::Update, ["s"]);
    }
    query_tx!(change, statement, query_scalar_with, fetch_optional)
}

pub(super) async fn current_external_holder(
    change: &mut Change<'_>,
    place: Uuid,
) -> sqlx::Result<Option<Uuid>> {
    let displayed = Query::select()
        .expr(Expr::val(1_i32))
        .from_as("filament_slot_display", "d")
        .and_where(Expr::col(("d", "place_id")).equals(("p", "id")))
        .take();
    let mut statement = Query::select();
    statement
        .column(("p", "id"))
        .from_as("places", "p")
        .and_where(Expr::col(("p", "id")).eq(place))
        .and_where(Expr::col(("p", "kind")).eq("external"))
        .and_where(Expr::exists(displayed));
    if change.engine() == Engine::Postgres {
        statement.lock_with_tables(LockType::KeyShare, ["p"]);
    }
    query_tx!(change, statement, query_scalar_with, fetch_optional)
}

/// PostgreSQL's data-modifying CTE records history from exactly the spools it moved.
pub(super) async fn move_occupants_to_holding(
    change: &mut Change<'_>,
    place: Uuid,
    position: Option<i32>,
    keep: Uuid,
    detail: Value,
) -> sqlx::Result<()> {
    let Transaction::Postgres(pg) = change else {
        let statement = Query::update()
            .table("spools")
            .value("place_id", None::<Uuid>)
            .value("spot_column", None::<i32>)
            .value("spot_row", None::<i32>)
            .value("position", None::<i32>)
            .value("placed_at", now(Engine::Sqlite))
            .and_where(in_position(place, position))
            .and_where(Expr::col("id").ne(keep))
            .returning_col("id")
            .take();
        let moved: Vec<Uuid> = query_tx!(change, statement, query_scalar_with, fetch_all)?;
        for spool in moved {
            history::record(change, spool, "moved", detail.clone()).await?;
        }
        return Ok(());
    };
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
    .execute(&mut **pg)
    .await?;
    Ok(())
}
