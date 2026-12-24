//! Queries for the Host's database validation, Supervisor setup and grants.

use prism3d_contracts::host::identity_v1::ProfileId;
use sea_query::{Expr, ExprTrait, Func, LockType, OnConflict, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use super::MIGRATOR;

const CONNECTION: &str = "home_assistant_connection";
const PROFILES: &str = "profiles";
const SUPERVISOR: &str = "supervisor";

/// Check that an operator CLI is pointed at an initialized local Host, not
/// an inventory database, an unknown migration history, or a Supervisor Host.
/// This check never creates or changes records.
///
/// # Errors
/// Returns the database error if Host state cannot be read.
pub async fn validate_local_database(pool: &PgPool) -> sqlx::Result<bool> {
    // PostgreSQL's to_regclass returns NULL if the SQLx history is absent.
    let (sql, args) = Query::select()
        .expr(
            Func::cust("to_regclass")
                .arg("public._sqlx_migrations")
                .is_not_null(),
        )
        .build_sqlx(PostgresQueryBuilder);
    let installed: bool = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await?;
    if !installed {
        return Ok(false);
    }
    let (sql, args) = Query::select()
        .columns(["version", "checksum", "success"])
        .from(("public", "_sqlx_migrations"))
        .order_by("version", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let history: Vec<(i64, Vec<u8>, bool)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    if history.len() != MIGRATOR.iter().count()
        || !MIGRATOR
            .iter()
            .zip(history)
            .all(|(expected, (version, checksum, success))| {
                success && version == expected.version && checksum == expected.checksum.as_ref()
            })
    {
        return Ok(false);
    }
    let supervisor = Query::select()
        .expr(Expr::val(true))
        .from(("public", CONNECTION))
        .and_where(Expr::col("url").eq(SUPERVISOR))
        .take();
    let (sql, args) = Query::select()
        .expr(Expr::not_exists(supervisor))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
}

pub(super) async fn record_supervisor_profile(
    pool: &PgPool,
    profile: ProfileId,
) -> sqlx::Result<()> {
    let (sql, args) = Query::insert()
        .into_table(PROFILES)
        .columns(["id", "name", "suspended", "printer_ids"])
        .values([
            Expr::val(Uuid::from(profile)),
            Expr::val("Home Assistant user"),
            Expr::val(true),
            Expr::val(Vec::<Uuid>::new()),
        ])
        .expect("the profile supplies all four required insert fields")
        .on_conflict(OnConflict::column("id").do_nothing().to_owned())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(())
}

/// Reserve the tokenless Supervisor source on first mount. Never overwrite
/// a manual source, adopt a local identity store, or rotate it on restart.
pub(super) async fn register_supervisor(pool: &PgPool) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    let profiles = Query::select().expr(Expr::val(true)).from(PROFILES).take();
    let join_codes = Query::select()
        .expr(Expr::val(true))
        .from("join_codes")
        .take();
    let initial = Query::select()
        .expr(Expr::val(SUPERVISOR))
        .and_where(Expr::not_exists(profiles))
        .and_where(Expr::not_exists(join_codes))
        .take();
    let (sql, args) = Query::insert()
        .into_table(CONNECTION)
        .columns(["url"])
        .select_from(initial)
        .expect("the initial source provides the one insert column")
        .on_conflict(OnConflict::column("singleton").do_nothing().to_owned())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    let (sql, args) = Query::select()
        .expr(Expr::val(true))
        .from(CONNECTION)
        .and_where(Expr::col("url").eq(SUPERVISOR))
        .lock(LockType::Share)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with::<_, bool, _>(AssertSqlSafe(sql), args)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await
}

pub(super) async fn hold_sign_in_required(db: &mut PgConnection) -> sqlx::Result<bool> {
    let (sql, args) = Query::select()
        .column("required")
        .from("sign_in_policy")
        .lock(LockType::Share)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(db)
        .await
}

pub(super) async fn active_access_version(
    pool: &PgPool,
    profile: ProfileId,
) -> sqlx::Result<Option<i64>> {
    let (sql, args) = Query::select()
        .column("access_version")
        .from(PROFILES)
        .and_where(Expr::col("id").eq(Uuid::from(profile)))
        .and_where(Expr::col("suspended").not())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

#[cfg(test)]
mod tests;
