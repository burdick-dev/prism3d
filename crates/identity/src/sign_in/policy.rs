use sea_query::{PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::AssertSqlSafe;

pub async fn required(db: impl sqlx::PgExecutor<'_>) -> Result<bool, sqlx::Error> {
    let (sql, args) = Query::select()
        .column("required")
        .from("sign_in_policy")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(db)
        .await
}

pub async fn set_required(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    required: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = Query::update()
        .table("sign_in_policy")
        .value("required", required)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
