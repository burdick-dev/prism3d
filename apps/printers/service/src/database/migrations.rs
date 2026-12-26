//! Verify the database belongs to Machines before applying its migration.

use sqlx::migrate::{MigrateError, Migrator};

use super::Pool;

static POSTGRES: Migrator = sqlx::migrate!("./migrations/postgres");
static SQLITE: Migrator = sqlx::migrate!("./migrations/sqlite");

// Catalog checks read no peer rows. Keep this in step with the paired history;
// an already initialized peer (or an old shared schema) is not a fresh install.
const RELATIONS: &[&str] = &[
    "_sqlx_migrations",
    "ai_settings_key_check",
    "ams_drying_runs",
    "ams_drying_spots",
    "job_events",
    "job_usage",
    "job_usage_evidence",
    "jobs",
    "machine_material_changes",
    "machine_material_stream",
    "machine_profile_preferences",
    "machines_print_stream",
    "machines_usage_changes",
    "machines_usage_stream",
    "overlay_tokens",
    "plate_references",
    "print_recording_policy",
    "printer_change_outbox",
    "printer_positions",
    "printer_power_bindings",
    "printers",
    "prusa_accounts",
    "prusa_clients",
    "prusa_fallback_due",
    "prusa_local_matches",
    "prusa_poll_due",
    "prusa_printers",
    "prusa_sign_ins",
    "readings",
    "recorded_prints",
    "timelapse_frames",
    "timelapse_media",
    "timelapse_renders",
    "timelapse_storage",
    "timelapses",
];

#[derive(Debug, thiserror::Error)]
pub enum MigrationError {
    #[error("could not inspect the Machines database")]
    Inspect(#[from] sqlx::Error),
    #[error("Machines requires a dedicated database")]
    SharedDatabase,
    #[error("the Machines SQLite database did not enter WAL mode")]
    JournalMode,
    #[error("could not apply the Machines migration history")]
    Apply(#[from] MigrateError),
}

impl Pool {
    /// Apply the selected history only after verifying owner isolation.
    pub async fn migrate(&self) -> Result<(), MigrationError> {
        match self {
            Self::Postgres(pool) => {
                let mut connection = pool.acquire().await?;
                // Never return a failed SQLx migration's advisory lock.
                connection.close_on_drop();
                // ast-grep-ignore: owner-handwritten-query
                let public: bool = sqlx::query_scalar("select current_schema() = 'public'")
                    .fetch_one(&mut *connection)
                    .await?;
                // ast-grep-ignore: owner-handwritten-query
                let names: Vec<(String, String)> = sqlx::query_as(
                    "select n.nspname::text, c.relname::text
                     from pg_catalog.pg_class c
                     join pg_catalog.pg_namespace n on n.oid = c.relnamespace
                     where c.relkind in ('r', 'p', 'v', 'm', 'f', 'S')
                       and n.nspname not in ('pg_catalog', 'information_schema')
                       and not starts_with(n.nspname, 'pg_temp_')",
                )
                .fetch_all(&mut *connection)
                .await?;
                if !public
                    || names.iter().any(|(schema, name)| {
                        schema != "public"
                            || (name != "printer_change_tail"
                                && !RELATIONS.contains(&name.as_str()))
                    })
                {
                    return Err(MigrationError::SharedDatabase);
                }
                POSTGRES.run(&mut *connection).await?;
            }
            Self::Sqlite(pool) => {
                let mut connection = pool.acquire().await?;
                // Inspect before changing the journal mode on an existing file.
                // ast-grep-ignore: owner-handwritten-query
                let names: Vec<String> = sqlx::query_scalar(
                    "select name from sqlite_schema where type in ('table', 'view')
                     and name not in ('sqlite_sequence', 'sqlite_stat1', 'sqlite_stat4')",
                )
                .fetch_all(&mut *connection)
                .await?;
                if names.iter().any(|name| {
                    !matches!(
                        name.as_str(),
                        "jobs_print_qualification" | "printers_normalizing"
                    ) && !RELATIONS.contains(&name.as_str())
                }) {
                    return Err(MigrationError::SharedDatabase);
                }
                // ast-grep-ignore: owner-handwritten-query
                let mode: String = sqlx::query_scalar("pragma journal_mode = wal")
                    .fetch_one(&mut *connection)
                    .await?;
                if mode != "wal" {
                    return Err(MigrationError::JournalMode);
                }
                SQLITE.run(&mut *connection).await?;
            }
        }
        Ok(())
    }
}
