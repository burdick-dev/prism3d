use prism3d_contracts::host::configuration_v1::SourceVersion;
use prism3d_host_db::{Engine, Pool, Transaction, query_pool, query_tx};
use sea_query::{Expr, ExprTrait, LockType, Query, SelectStatement};
use uuid::Uuid;

use super::Selection;

const CONNECTION: &str = "home_assistant_connection";

pub(super) async fn read(pool: &Pool) -> sqlx::Result<Option<SourceVersion>> {
    let current = query_pool!(pool, version_query(), query_as_with, fetch_optional)?;
    Ok(current.map(version))
}

pub(super) async fn read_held(tx: &mut Transaction<'_>) -> sqlx::Result<Option<SourceVersion>> {
    let query = share_lock(tx, version_query());
    let current = query_tx!(tx, query, query_as_with, fetch_optional)?;
    Ok(current.map(version))
}

fn version_query() -> SelectStatement {
    Query::select()
        .columns(["source_id", "revision"])
        .from(CONNECTION)
        .take()
}

fn version((source, revision): (Uuid, Uuid)) -> SourceVersion {
    SourceVersion {
        source: source.into(),
        revision: revision.into(),
    }
}

pub(super) async fn acquire(
    pool: &Pool,
    selection: Selection<'_>,
) -> sqlx::Result<Option<Transaction<'static>>> {
    let mut tx = pool.begin_fence().await?;
    Ok(matches(&mut tx, selection).await?.then_some(tx))
}

pub(super) async fn matches(
    tx: &mut Transaction<'_>,
    selection: Selection<'_>,
) -> sqlx::Result<bool> {
    let (source, expected) = match selection {
        Selection::Revision(expected) => (
            expected.source,
            Expr::col("revision").eq(Uuid::from(expected.revision)),
        ),
        Selection::Place(source, url) => (source, Expr::col("url").eq(url)),
    };
    let mut query = Query::select();
    query
        .expr(Expr::val(true))
        .from(CONNECTION)
        .and_where(Expr::col("source_id").eq(Uuid::from(source)))
        .and_where(expected);
    let query = share_lock(tx, query);
    let matched: Option<bool> = query_tx!(tx, query, query_scalar_with, fetch_optional)?;
    Ok(matched.is_some())
}

fn share_lock(tx: &Transaction<'_>, mut query: SelectStatement) -> SelectStatement {
    // Postgres rechecks after a conflicting row lock; SQLite acquires the
    // writer reservation before it reads, so both see the preceding commit.
    if tx.engine() == Engine::Postgres {
        query.lock(LockType::Share);
    }
    query
}
