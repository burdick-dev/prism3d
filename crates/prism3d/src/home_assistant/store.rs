//! Persist the printer service's connection without returning its credential to clients.

use sqlx::PgPool;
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
}

pub(super) async fn url(pool: &PgPool) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("select url from home_assistant_connection")
        .fetch_optional(pool)
        .await
}

pub(super) async fn load(pool: &PgPool) -> Result<Option<SavedConnection>, sqlx::Error> {
    sqlx::query_as("select url, access_token, source_id from home_assistant_connection")
        .fetch_optional(pool)
        .await
}

pub(super) async fn revision(pool: &PgPool) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("select revision from home_assistant_connection")
        .fetch_optional(pool)
        .await
}

pub(super) enum SaveError {
    ConnectionChanged,
    PowerBound,
    Database(sqlx::Error),
}

pub(super) async fn is_current(
    pool: &PgPool,
    saved: &SavedConnection,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "select exists (
            select 1 from home_assistant_connection
            where source_id = $1 and url = $2 and access_token = $3
        )",
    )
    .bind(saved.source_id)
    .bind(&saved.credentials.url)
    .bind(&saved.credentials.access_token)
    .fetch_one(pool)
    .await
}

pub(super) async fn save(
    pool: &PgPool,
    connection: &Connection,
    expected_revision: Option<Uuid>,
) -> Result<(), SaveError> {
    let result = if let Some(revision) = expected_revision {
        sqlx::query(
            "update home_assistant_connection
             set url = $1,
                 access_token = $2,
                 revision = default,
                 source_id = case when url <> $1 then gen_random_uuid() else source_id end
             where revision = $3",
        )
        .bind(&connection.url)
        .bind(&connection.access_token)
        .bind(revision)
        .execute(pool)
        .await
    } else {
        sqlx::query(
            "insert into home_assistant_connection (url, access_token) values ($1, $2)
             on conflict (singleton) do nothing",
        )
        .bind(&connection.url)
        .bind(&connection.access_token)
        .execute(pool)
        .await
    };
    let saved = result.map_err(|error| {
        if is_power_source_violation(&error) {
            SaveError::PowerBound
        } else {
            SaveError::Database(error)
        }
    })?;
    if saved.rows_affected() == 0 {
        Err(SaveError::ConnectionChanged)
    } else {
        Ok(())
    }
}

pub(super) fn is_power_source_violation(error: &sqlx::Error) -> bool {
    error.as_database_error().and_then(|db| db.constraint())
        == Some("printer_power_bindings_source_fk")
}
