//! Persist the printer service's connection without returning its credential to clients.

use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
pub(super) struct Connection {
    pub url: String,
    pub access_token: String,
}

#[derive(sqlx::FromRow)]
pub(super) struct SavedConnection {
    #[sqlx(flatten)]
    pub credentials: Connection,
    pub source_id: Uuid,
    pub revision: Uuid,
}

pub(super) async fn load(pool: &PgPool) -> Result<Option<SavedConnection>, sqlx::Error> {
    sqlx::query_as("select url, access_token, source_id, revision from home_assistant_connection")
        .fetch_optional(pool)
        .await
}

pub(super) async fn summary(pool: &PgPool) -> Result<Option<(String, Uuid)>, sqlx::Error> {
    sqlx::query_as("select url, revision from home_assistant_connection")
        .fetch_optional(pool)
        .await
}

pub(super) async fn revision(db: impl sqlx::PgExecutor<'_>) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("select revision from home_assistant_connection")
        .fetch_optional(db)
        .await
}

pub(super) enum WriteError {
    ConnectionChanged,
    PowerBound,
    ClimateBound,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for WriteError {
    fn from(error: sqlx::Error) -> Self {
        if is_power_source_violation(&error) {
            Self::PowerBound
        } else {
            Self::Database(error)
        }
    }
}

pub(super) async fn save(
    mut tx: sqlx::PgTransaction<'_>,
    connection: &Connection,
    expected_revision: Option<Uuid>,
) -> Result<Uuid, WriteError> {
    let result = if let Some(revision) = expected_revision {
        sqlx::query_scalar(
            "update home_assistant_connection
             set url = $1,
                 access_token = $2,
                 revision = default,
                 source_id = case when url <> $1 then gen_random_uuid() else source_id end
             where revision = $3
             returning revision",
        )
        .bind(&connection.url)
        .bind(&connection.access_token)
        .bind(revision)
        .fetch_optional(&mut *tx)
        .await
    } else {
        sqlx::query_scalar(
            "insert into home_assistant_connection (url, access_token) values ($1, $2)
             on conflict do nothing returning revision",
        )
        .bind(&connection.url)
        .bind(&connection.access_token)
        .fetch_optional(&mut *tx)
        .await
    };
    let revision = result?.ok_or(WriteError::ConnectionChanged)?;
    tx.commit().await?;
    Ok(revision)
}

pub(super) async fn remove(
    mut tx: sqlx::PgTransaction<'_>,
    expected_revision: Uuid,
) -> Result<(), WriteError> {
    // The filament service holds a share lock on this same row while writing a
    // climate binding. Acquire the exclusive lock before reading its bindings.
    let (source_id, revision): (Uuid, Uuid) =
        sqlx::query_as("select source_id, revision from home_assistant_connection for update")
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(WriteError::ConnectionChanged)?;
    if revision != expected_revision {
        return Err(WriteError::ConnectionChanged);
    }
    if climate_bound(&mut tx, source_id).await? {
        return Err(WriteError::ClimateBound);
    }
    sqlx::query("delete from home_assistant_connection where source_id = $1")
        .bind(source_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

async fn climate_bound(tx: &mut PgConnection, source_id: Uuid) -> sqlx::Result<bool> {
    // A printer-service-only database may not have run the filament migrations.
    let installed: bool =
        sqlx::query_scalar("select to_regclass('place_climate_bindings') is not null")
            .fetch_one(&mut *tx)
            .await?;
    if !installed {
        return Ok(false);
    }
    sqlx::query_scalar("select exists (select 1 from place_climate_bindings where source_id = $1)")
        .bind(source_id)
        .fetch_one(tx)
        .await
}

pub(super) fn is_power_source_violation(error: &sqlx::Error) -> bool {
    error.as_database_error().and_then(|db| db.constraint())
        == Some("printer_power_bindings_source_fk")
}
