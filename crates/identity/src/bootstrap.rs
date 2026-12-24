//! The deployment nominates an existing identity. Only a successful fresh
//! authentication of that identity can finish an upgrade, never a session.
use prism3d_host_db::{Engine, Pool, Transaction, query_pool, query_tx};
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement};
use serde::Serialize;
use sqlx::types::Json;
use uuid::Uuid;

use crate::PermissionError as Error;
use crate::database::printer_ids;
use crate::profiles::{code_hash, lock_join_codes, new_code, ordered_roster};

const BOOTSTRAP: &str = "workshop_admin_bootstrap";

#[derive(Serialize, sqlx::FromRow)]
pub struct Profile {
    id: Uuid,
    name: String,
    workshop_role: String,
    suspended: bool,
    printer_ids: Option<Json<Vec<Uuid>>>,
    nominated: bool,
}

/// Deployment-local review only. Never expose the roster to an open workshop.
pub async fn roster(pool: &Pool) -> Result<Vec<Profile>, Error> {
    let select = Query::select()
        .columns(["id", "name", "workshop_role", "suspended"])
        .expr_as(
            printer_ids(pool.engine(), ("p", "printer_ids")),
            "printer_ids",
        )
        .expr_as(nominated(Expr::col(("p", "id"))), "nominated")
        .from_as("profiles", "p")
        .order_by("id", Order::Asc)
        .take();
    Ok(query_pool!(pool, select, query_as_with, fetch_all)?)
}

/// Explicit one-time upgrade nomination. A membership change invalidates the
/// choice rather than silently electing a different profile.
pub async fn nominate(pool: &Pool, profile: Uuid) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    freeze_roster(&mut tx).await?;
    let snapshot = roster_snapshot(&mut tx).await?;
    let update = Query::update()
        .table(BOOTSTRAP)
        .value("nominee", profile)
        .value("roster", snapshot)
        .and_where(eligible_nominee(profile))
        .and_where(no_admin())
        .take();
    let result = query_tx!(&mut tx, update, query_with, execute)?;
    if result.rows_affected() != 1 {
        return Err(Error::Conflict);
    }
    tx.commit().await?;
    Ok(())
}

async fn freeze_roster(tx: &mut Transaction<'_>) -> Result<(), sqlx::Error> {
    // PostgreSQL table lock: serialize nominations with inserts and grant changes.
    if let Transaction::Postgres(db) = tx {
        // ast-grep-ignore: owner-handwritten-query
        sqlx::query("lock table profiles in share row exclusive mode")
            .execute(&mut **db)
            .await?;
    }
    Ok(())
}

/// Called only inside the transaction verifying an existing provider link
/// or passkey. A changed roster leaves the workshop pending for fresh review.
pub async fn confirm(tx: &mut Transaction<'_>, profile: Uuid) -> Result<(), sqlx::Error> {
    let select = Query::select().expr(nominated(Expr::val(profile))).take();
    let nominated: bool = query_tx!(tx, select, query_scalar_with, fetch_one)?;
    if !nominated {
        return Ok(());
    }
    freeze_roster(tx).await?;
    let snapshot = roster_snapshot(tx).await?;
    let delete = Query::delete()
        .from_table(BOOTSTRAP)
        .and_where(Expr::col("nominee").eq(profile))
        .and_where(Expr::col("roster").eq(snapshot))
        .and_where(eligible_nominee(profile))
        .and_where(no_admin())
        .take();
    let confirmed = query_tx!(tx, delete, query_with, execute)?;
    if confirmed.rows_affected() == 1 {
        let update = Query::update()
            .table("profiles")
            .value("workshop_role", "admin")
            .value("printer_ids", Expr::cust("NULL"))
            .value("access_version", Expr::col("access_version").add(1))
            .and_where(Expr::col("id").eq(profile))
            .take();
        query_tx!(tx, update, query_with, execute)?;
        let delete = Query::delete()
            .from_table("join_codes")
            .and_where(
                Expr::col("for_profile")
                    .eq(profile)
                    .or(Expr::col("kind").eq("admin_recovery")),
            )
            .take();
        query_tx!(tx, delete, query_with, execute)?;
    }
    Ok(())
}

/// Explicit deployment recovery creates a NEW Admin. No existing profile,
/// private connection or project membership changes hands.
pub async fn recovery_code(pool: &Pool) -> Result<String, Error> {
    let mut tx = pool.begin().await?;
    lock_join_codes(&mut tx).await?;
    if !crate::profiles::any_profiles((&mut tx).into()).await? {
        return Err(Error::Conflict);
    }
    let delete = Query::delete()
        .from_table("join_codes")
        .and_where(Expr::col("kind").eq("admin_recovery"))
        .take();
    query_tx!(&mut tx, delete, query_with, execute)?;
    let code = new_code();
    let insert = Query::insert()
        .into_table("join_codes")
        .columns(["id", "code_hash", "kind", "expires_at"])
        .values_panic([
            Expr::val(Uuid::new_v4()),
            Expr::val(code_hash(&code)),
            Expr::val("admin_recovery"),
            super::device_codes::ten_minutes_from_now(tx.engine()),
        ])
        .take();
    query_tx!(&mut tx, insert, query_with, execute)?;
    tx.commit().await?;
    Ok(code)
}

async fn roster_snapshot(tx: &mut Transaction<'_>) -> sqlx::Result<Expr> {
    let roster = ordered_roster();
    match tx.engine() {
        Engine::Postgres => Ok(Expr::cust_with_expr("ARRAY $1", roster)),
        Engine::Sqlite => {
            // The writer reservation keeps the roster stable through the comparison.
            let ids: Vec<Uuid> = query_tx!(tx, roster, query_scalar_with, fetch_all)?;
            Ok(Expr::val(serde_json::json!(ids)))
        }
    }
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
