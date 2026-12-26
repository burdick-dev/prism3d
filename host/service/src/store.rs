//! Queries for the Host's database validation, Supervisor setup and grants.

use prism3d_contracts::host::identity_v1::ProfileId;
use prism3d_host_db::{Engine, Pool, query_pool, query_tx};
use sea_query::{Expr, ExprTrait, Func, LockType, OnConflict, Order, Query};
use uuid::Uuid;

use super::{POSTGRES_MIGRATOR, SQLITE_MIGRATOR};

const CONNECTION: &str = "home_assistant_connection";
const PROFILES: &str = "profiles";
const SUPERVISOR: &str = "supervisor";

/// Check that an operator CLI is pointed at an initialized local Host, not
/// an inventory database, an unknown migration history, or a Supervisor Host.
/// This check never creates or changes records.
///
/// # Errors
/// Returns the database error if Host state cannot be read.
pub async fn validate_local_database(pool: &Pool) -> sqlx::Result<bool> {
    if !valid_history(pool).await? {
        return Ok(false);
    }
    let schema = match pool.engine() {
        Engine::Postgres => "public",
        Engine::Sqlite => "main",
    };
    let supervisor = Query::select()
        .expr(Expr::val(true))
        .from((schema, CONNECTION))
        .and_where(Expr::col("url").eq(SUPERVISOR))
        .take();
    let statement = Query::select().expr(Expr::not_exists(supervisor)).take();
    query_pool!(pool, statement, query_scalar_with, fetch_one)
}

pub(super) async fn valid_history(pool: &Pool) -> sqlx::Result<bool> {
    let (schema, migrator, history_exists) = match pool.engine() {
        Engine::Postgres => (
            "public",
            &POSTGRES_MIGRATOR,
            Func::cust("to_regclass")
                .arg("public._sqlx_migrations")
                .is_not_null(),
        ),
        Engine::Sqlite => (
            "main",
            &SQLITE_MIGRATOR,
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("main", "sqlite_schema"))
                    .and_where(Expr::col("type").eq("table"))
                    .and_where(Expr::col("name").eq("_sqlx_migrations"))
                    .take(),
            ),
        ),
    };
    let statement = Query::select().expr(history_exists).take();
    let installed: bool = query_pool!(pool, statement, query_scalar_with, fetch_one)?;
    if !installed {
        return Ok(false);
    }
    let statement = Query::select()
        .columns(["version", "checksum", "success"])
        .from((schema, "_sqlx_migrations"))
        .order_by("version", Order::Asc)
        .take();
    let history: Vec<(i64, Vec<u8>, bool)> =
        query_pool!(pool, statement, query_as_with, fetch_all)?;
    Ok(history.len() == migrator.iter().count()
        && migrator
            .iter()
            .zip(history)
            .all(|(expected, (version, checksum, success))| {
                success && version == expected.version && checksum == expected.checksum.as_ref()
            }))
}

pub(super) async fn record_supervisor_profile(pool: &Pool, profile: ProfileId) -> sqlx::Result<()> {
    let printer_ids = match pool.engine() {
        Engine::Postgres => Expr::val(Vec::<Uuid>::new()),
        Engine::Sqlite => Expr::val("[]"),
    };
    let statement = Query::insert()
        .into_table(PROFILES)
        .columns(["id", "name", "suspended", "printer_ids"])
        .values([
            Expr::val(Uuid::from(profile)),
            Expr::val("Home Assistant user"),
            Expr::val(true),
            printer_ids,
        ])
        .expect("the profile supplies all four required insert fields")
        .on_conflict(OnConflict::column("id").do_nothing().to_owned())
        .take();
    query_pool!(pool, statement, query_with, execute)?;
    Ok(())
}

/// Reserve the tokenless Supervisor source on first mount. Never overwrite
/// a manual source, adopt a local identity store, or rotate it on restart.
pub(super) async fn register_supervisor(pool: &Pool) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    let profiles = Query::select().expr(Expr::val(true)).from(PROFILES).take();
    let join_codes = Query::select()
        .expr(Expr::val(true))
        .from("join_codes")
        .take();
    let mut initial = Query::select()
        .expr(Expr::val(SUPERVISOR))
        .and_where(Expr::not_exists(profiles))
        .and_where(Expr::not_exists(join_codes))
        .take();
    let mut columns = vec!["url"];
    if tx.engine() == Engine::Sqlite {
        columns.extend(["source_id", "revision"]);
        initial.expr(Uuid::new_v4()).expr(Uuid::new_v4());
    }
    let statement = Query::insert()
        .into_table(CONNECTION)
        .columns(columns)
        .select_from(initial)
        .expect("the initial source provides its insert columns")
        .on_conflict(OnConflict::column("singleton").do_nothing().to_owned())
        .take();
    query_tx!(&mut tx, statement, query_with, execute)?;
    let statement = Query::select()
        .expr(Expr::val(true))
        .from(CONNECTION)
        .and_where(Expr::col("url").eq(SUPERVISOR))
        .lock(LockType::Share)
        .take();
    let _: bool = query_tx!(&mut tx, statement, query_scalar_with, fetch_one)?;
    tx.commit().await
}

#[cfg(test)]
mod tests;
