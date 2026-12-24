use prism3d_contracts::host::configuration_v1::SourceVersion;
use sea_query::{Expr, ExprTrait, LockType, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::Selection;

const CONNECTION: &str = "home_assistant_connection";

pub(super) async fn read(pool: &PgPool) -> sqlx::Result<Option<SourceVersion>> {
    let (sql, args) = Query::select()
        .columns(["source_id", "revision"])
        .from(CONNECTION)
        .build_sqlx(PostgresQueryBuilder);
    let current: Option<(Uuid, Uuid)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await?;
    Ok(current.map(|(source, revision)| SourceVersion {
        source: source.into(),
        revision: revision.into(),
    }))
}

pub(super) async fn acquire(
    pool: &PgPool,
    selection: Selection<'_>,
) -> sqlx::Result<Option<Transaction<'static, Postgres>>> {
    let mut tx = pool
        .begin_with("begin isolation level read committed")
        .await?;
    // Bound server-side waits as well: dropping the future queues rollback.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query("set local statement_timeout = '5s'")
        .execute(&mut *tx)
        .await?;
    let (source, expected) = match selection {
        Selection::Revision(expected) => (
            expected.source,
            Expr::col("revision").eq(Uuid::from(expected.revision)),
        ),
        Selection::Place(source, url) => (source, Expr::col("url").eq(url)),
    };
    // Updates/deletes take a conflicting row lock; Postgres rechecks the predicate
    // against the committed row if a writer got there first.
    let (sql, args) = Query::select()
        .expr(Expr::val(true))
        .from(CONNECTION)
        .and_where(Expr::col("source_id").eq(Uuid::from(source)))
        .and_where(expected)
        .lock(LockType::Share)
        .build_sqlx(PostgresQueryBuilder);
    let matched: Option<bool> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *tx)
        .await?;
    Ok(matched.map(|_| tx))
}
