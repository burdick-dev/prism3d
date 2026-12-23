//! Projects applies the same migrations in every deployment.

use sqlx::PgPool;

use crate::StartError;

pub(super) async fn open(url: &str) -> Result<PgPool, StartError> {
    let pool = PgPool::connect(url).await.map_err(StartError::Connect)?;
    migrate(&pool).await?;
    Ok(pool)
}

pub(super) async fn migrate(pool: &PgPool) -> Result<(), StartError> {
    let mut connection = pool.acquire().await.map_err(StartError::Connect)?;
    // Never return SQLx's session lock to the pool if a migration fails.
    connection.close_on_drop();
    let dedicated: bool = sqlx::query_scalar(
        "select (current_schema() = 'public' and not exists (
            select from pg_catalog.pg_class c
            join pg_catalog.pg_namespace n on n.oid = c.relnamespace
            where c.relkind in ('r', 'p', 'v', 'm', 'f')
              and n.nspname not in ('pg_catalog', 'information_schema')
              and not starts_with(n.nspname, 'pg_temp_')
              and not (
                  n.nspname = 'public' and c.relkind <> 'f' and (
                      c.relname in ('projects', '_project_migrations', 'community_accounts')
                      or starts_with(c.relname, 'project_')
                      or starts_with(c.relname, 'discover_')
                  )
              )
        )) is true",
    )
    .fetch_one(&mut *connection)
    .await
    .map_err(StartError::VerifyDatabase)?;
    if !dedicated {
        return Err(StartError::SharedDatabase);
    }

    let mut migrator = sqlx::migrate!();
    migrator.dangerous_set_table_name("_project_migrations");
    migrator
        .run(&mut *connection)
        .await
        .map_err(StartError::Migrate)
}
