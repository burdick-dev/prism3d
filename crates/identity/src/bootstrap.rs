//! The deployment nominates an existing identity. Only a successful fresh
//! authentication of that identity can finish an upgrade, never a session.
use sea_query::{Expr, ExprTrait, Order, PostgresQueryBuilder, Query, SelectStatement};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use sqlx::{AssertSqlSafe, PgConnection, PgPool, PgTransaction};
use uuid::Uuid;

use crate::PermissionError as Error;
use crate::profiles::{code_hash, lock_join_codes, new_code};

const BOOTSTRAP: &str = "workshop_admin_bootstrap";

#[derive(Serialize, sqlx::FromRow)]
pub struct Profile {
    id: Uuid,
    name: String,
    workshop_role: String,
    suspended: bool,
    printer_ids: Option<Vec<Uuid>>,
    nominated: bool,
}

/// Deployment-local review only. Never expose the roster to an open workshop.
pub async fn roster(pool: &PgPool) -> Result<Vec<Profile>, Error> {
    let (sql, args) = Query::select()
        .columns(["id", "name", "workshop_role", "suspended", "printer_ids"])
        .expr_as(nominated(Expr::col(("p", "id"))), "nominated")
        .from_as("profiles", "p")
        .order_by("id", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    Ok(sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?)
}

/// Explicit one-time upgrade nomination. A membership change invalidates the
/// choice rather than silently electing a different profile.
pub async fn nominate(pool: &PgPool, profile: Uuid) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    freeze_roster(&mut tx).await?;
    let (sql, args) = Query::update()
        .table(BOOTSTRAP)
        .value("nominee", profile)
        .value("roster", roster_snapshot())
        .and_where(eligible_nominee(profile))
        .and_where(no_admin())
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    if result.rows_affected() != 1 {
        return Err(Error::Conflict);
    }
    tx.commit().await?;
    Ok(())
}

async fn freeze_roster(db: &mut PgConnection) -> Result<(), sqlx::Error> {
    // PostgreSQL table lock: serialize nominations with inserts and grant changes.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query("lock table profiles in share row exclusive mode")
        .execute(db)
        .await?;
    Ok(())
}

/// Called only inside the transaction verifying an existing provider link
/// or passkey. A changed roster leaves the workshop pending for fresh review.
pub async fn confirm(tx: &mut PgTransaction<'_>, profile: Uuid) -> Result<(), sqlx::Error> {
    let db = &mut **tx;
    let (sql, args) = Query::select()
        .expr(nominated(Expr::val(profile)))
        .build_sqlx(PostgresQueryBuilder);
    let nominated: bool = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut *db)
        .await?;
    if !nominated {
        return Ok(());
    }
    freeze_roster(db).await?;
    let (sql, args) = Query::delete()
        .from_table(BOOTSTRAP)
        .and_where(Expr::col("nominee").eq(profile))
        .and_where(Expr::col("roster").eq(roster_snapshot()))
        .and_where(eligible_nominee(profile))
        .and_where(no_admin())
        .build_sqlx(PostgresQueryBuilder);
    let confirmed = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *db)
        .await?;
    if confirmed.rows_affected() == 1 {
        let (sql, args) = Query::update()
            .table("profiles")
            .value("workshop_role", "admin")
            .value("printer_ids", Option::<Vec<Uuid>>::None)
            .value("access_version", Expr::col("access_version").add(1))
            .and_where(Expr::col("id").eq(profile))
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut *db)
            .await?;
        let (sql, args) = Query::delete()
            .from_table("join_codes")
            .and_where(
                Expr::col("for_profile")
                    .eq(profile)
                    .or(Expr::col("kind").eq("admin_recovery")),
            )
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(db)
            .await?;
    }
    Ok(())
}

/// Explicit deployment recovery creates a NEW Admin. No existing profile,
/// private connection or project membership changes hands.
pub async fn recovery_code(pool: &PgPool) -> Result<String, Error> {
    let mut tx = pool.begin().await?;
    lock_join_codes(&mut tx).await?;
    if !crate::profiles::any_profiles(&mut *tx).await? {
        return Err(Error::Conflict);
    }
    let (sql, args) = Query::delete()
        .from_table("join_codes")
        .and_where(Expr::col("kind").eq("admin_recovery"))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    let code = new_code();
    let (sql, args) = Query::insert()
        .into_table("join_codes")
        .columns(["id", "code_hash", "kind", "expires_at"])
        .values_panic([
            Expr::cust("gen_random_uuid()"),
            Expr::val(code_hash(&code)),
            Expr::val("admin_recovery"),
            super::device_codes::ten_minutes_from_now(),
        ])
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(code)
}

fn roster_snapshot() -> Expr {
    // The database compares one ordered UUID array under the same table lock.
    Expr::cust_with_expr(
        "ARRAY $1",
        Query::select()
            .column("id")
            .from("profiles")
            .order_by("id", Order::Asc)
            .take(),
    )
}

fn nominated(profile: Expr) -> Expr {
    Expr::exists(
        row_in(BOOTSTRAP)
            .and_where(Expr::col("nominee").eq(profile))
            .take(),
    )
}

fn eligible_nominee(profile: Uuid) -> Expr {
    Expr::exists(
        row_in("profiles")
            .and_where(Expr::col("id").eq(profile))
            .and_where(Expr::col("suspended").not())
            .take(),
    )
}

fn no_admin() -> Expr {
    Expr::exists(
        row_in("profiles")
            .and_where(Expr::col("workshop_role").eq("admin"))
            .take(),
    )
    .not()
}

fn row_in(table: &'static str) -> SelectStatement {
    Query::select().expr(Expr::val(1)).from(table).take()
}
