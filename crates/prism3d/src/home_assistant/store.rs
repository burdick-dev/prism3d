//! Persist the printer service's connection without returning its credential to clients.

use sqlx::PgPool;

#[derive(sqlx::FromRow)]
pub(super) struct Connection {
    pub url: String,
    pub access_token: String,
}

pub(super) async fn url(pool: &PgPool) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("select url from home_assistant_connection")
        .fetch_optional(pool)
        .await
}

pub(super) async fn load(pool: &PgPool) -> Result<Option<Connection>, sqlx::Error> {
    sqlx::query_as("select url, access_token from home_assistant_connection")
        .fetch_optional(pool)
        .await
}

pub(super) enum SaveError {
    ConnectionChanged,
    PowerBound,
    Database(sqlx::Error),
}

pub(super) async fn ensure_current(
    pool: &PgPool,
    connection: &Connection,
) -> Result<(), SaveError> {
    // Reusing the saved connection changes nothing; only confirm the pair we authenticated.
    let current: bool = sqlx::query_scalar(
        "select exists (select 1 from home_assistant_connection where url = $1 and access_token = $2)",
    )
    .bind(&connection.url)
    .bind(&connection.access_token)
    .fetch_one(pool)
    .await
    .map_err(SaveError::Database)?;
    if !current {
        return Err(SaveError::ConnectionChanged);
    }
    Ok(())
}

pub(super) async fn save(pool: &PgPool, connection: &Connection) -> Result<(), SaveError> {
    sqlx::query(
        "insert into home_assistant_connection (url, access_token) values ($1, $2)
         on conflict (singleton) do update set url = $1, access_token = $2",
    )
    .bind(&connection.url)
    .bind(&connection.access_token)
    .execute(pool)
    .await
    .map_err(|error| {
        if is_power_source_violation(&error) {
            SaveError::PowerBound
        } else {
            SaveError::Database(error)
        }
    })?;
    Ok(())
}

pub(super) fn is_power_source_violation(error: &sqlx::Error) -> bool {
    error.as_database_error().and_then(|db| db.constraint())
        == Some("printer_power_bindings_source_fk")
}
