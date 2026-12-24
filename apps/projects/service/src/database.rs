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
    // SQLx uses the same history table name for every owner. Check the whole
    // database first, allowing only Projects relations (including future
    // relations added by its migrations) and its default history table.
    // ast-grep-ignore: owner-handwritten-query
    let dedicated: bool = sqlx::query_scalar(
        "select (current_schema() = 'public' and not exists (
            select from pg_catalog.pg_class c
            join pg_catalog.pg_namespace n on n.oid = c.relnamespace
            where c.relkind in ('r', 'p', 'v', 'm', 'f', 'S')
              and n.nspname not in ('pg_catalog', 'information_schema')
              and not starts_with(n.nspname, 'pg_temp_')
              and not (
                  n.nspname = 'public' and (
                      (c.relkind = 'r' and c.relname in (
                          '_sqlx_migrations', 'community_accounts', 'discover_credentials',
                          'discover_searxng', 'discover_settings', 'projects',
                          'project_artifacts', 'project_derivations', 'project_design_queues',
                          'project_design_receipts', 'project_designs', 'project_file_revisions',
                          'project_files', 'project_grouped_imports', 'project_imports',
                          'project_managed_objects', 'project_managed_releases', 'project_managed_storage',
                          'project_members', 'project_models', 'project_production_references',
                          'project_revision_credits', 'project_revision_inputs',
                          'project_revision_presentations', 'project_snapshot_entries',
                          'project_snapshot_models', 'project_snapshot_restores', 'project_snapshots',
                          'project_storage_cleanup', 'project_storage_locations',
                          'project_storage_settings', 'project_usage_reviews',
                          'project_working_directories', 'project_working_paths'
                      ))
                      or (c.relkind = 'v' and c.relname in (
                          'project_artifact_retention', 'project_design_list', 'project_library',
                          'project_location_references', 'project_revision_attribution',
                          'project_revision_edges', 'project_revision_lineage', 'project_snapshot_summaries'
                      ))
                      or (c.relkind = 'S' and c.relname = 'discover_check_attempt')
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

    sqlx::migrate!()
        .run(&mut *connection)
        .await
        .map_err(StartError::Migrate)
}
