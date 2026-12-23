//! One source per installation. Only manually configured hosts persist a token.

#[cfg(test)]
mod tests;

use prism3d_contracts::host::source_bindings_v1::BindingPresence;
use prism3d_home_assistant_protocol::client::{self, Connect, Error, Socket};
use prism3d_identity::ingress::Ingress;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::place_sensors::Places;

#[derive(Clone, sqlx::FromRow)]
pub struct Connection {
    pub url: String,
    #[sqlx(rename = "access_token", try_from = "String")]
    pub(crate) auth: Auth,
}

#[derive(Clone)]
pub(crate) enum Auth {
    Manual(String),
    Supervisor(Ingress),
}

impl From<String> for Auth {
    fn from(token: String) -> Self {
        Self::Manual(token)
    }
}

impl Connection {
    pub(crate) fn manual(url: String, token: String) -> Self {
        Self {
            url,
            auth: Auth::Manual(token),
        }
    }

    pub fn token(&self) -> Option<&str> {
        match &self.auth {
            Auth::Manual(token) => Some(token),
            Auth::Supervisor(_) => None,
        }
    }
}

impl Connect for Connection {
    async fn socket(&self) -> Result<Socket, Error> {
        match &self.auth {
            Auth::Manual(token) => client::connect_manual(&self.url, token).await,
            Auth::Supervisor(ingress) => ingress
                .core_socket()
                .await
                .map_err(|_status| Error::Unreachable),
        }
    }
}

#[derive(Clone, sqlx::FromRow)]
pub struct SavedConnection {
    #[sqlx(flatten)]
    pub credentials: Connection,
    pub source_id: Uuid,
    pub revision: Uuid,
}

pub async fn load(pool: &PgPool) -> Result<Option<SavedConnection>, sqlx::Error> {
    sqlx::query_as("select url, access_token, source_id, revision from home_assistant_connection")
        .fetch_optional(pool)
        .await
}

pub(crate) async fn current_source(
    db: impl sqlx::PgExecutor<'_>,
    revision: Uuid,
) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar(
        "select source_id from home_assistant_connection where revision = $1 for share",
    )
    .bind(revision)
    .fetch_optional(db)
    .await
}

pub(super) async fn summary(pool: &PgPool) -> Result<Option<(String, Uuid)>, sqlx::Error> {
    sqlx::query_as("select url, revision from home_assistant_connection")
        .fetch_optional(pool)
        .await
}

pub(crate) async fn current_selection(
    db: &mut PgConnection,
    revision: Uuid,
) -> sqlx::Result<Option<(Uuid, String)>> {
    sqlx::query_as(
        "select source_id, url from home_assistant_connection where revision = $1 for share",
    )
    .bind(revision)
    .fetch_optional(db)
    .await
}

pub(super) async fn revision(db: impl sqlx::PgExecutor<'_>) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("select revision from home_assistant_connection")
        .fetch_optional(db)
        .await
}

#[derive(Debug)]
pub(super) enum WriteError {
    ConnectionChanged,
    PowerBound,
    ClimateBound,
    UnverifiedClimate,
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
    places: &Places,
    connection: &Connection,
    expected_revision: Option<Uuid>,
) -> Result<Uuid, WriteError> {
    let old_source = match expected_revision {
        Some(revision) => Some(hold_source(&mut tx, revision).await?),
        None => None,
    };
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
        .bind(connection.token())
        .bind(revision)
        .fetch_optional(&mut *tx)
        .await
    } else {
        sqlx::query_scalar(
            "insert into home_assistant_connection (url, access_token) values ($1, $2)
             on conflict do nothing returning revision",
        )
        .bind(&connection.url)
        .bind(connection.token())
        .fetch_optional(&mut *tx)
        .await
    };
    let revision = result?.ok_or(WriteError::ConnectionChanged)?;
    if let Some(source) = old_source {
        // A token rotation preserves identity, not prior access to readings.
        forget_readings(&mut tx, places, source).await?;
    }
    tx.commit().await?;
    Ok(revision)
}

pub(super) async fn remove(
    mut tx: sqlx::PgTransaction<'_>,
    places: &Places,
    expected_revision: Uuid,
) -> Result<(), WriteError> {
    let source_id = hold_source(&mut tx, expected_revision).await?;
    let is_bound = match places {
        Places::Absent => false,
        Places::Shared => climate_bound(&mut tx, source_id).await?,
        Places::Separate { sensors, grant } => sensors
            .binding_presence(grant, source_id.into())
            .await
            .map(|presence| presence == BindingPresence::Bound)
            .map_err(|error| {
                tracing::warn!(%error, "could not check Filament bindings during Home Assistant removal");
                WriteError::UnverifiedClimate
            })?,
    };
    if is_bound {
        return Err(WriteError::ClimateBound);
    }
    sqlx::query("delete from home_assistant_connection where source_id = $1")
        .bind(source_id)
        .execute(&mut *tx)
        .await?;
    if matches!(places, Places::Separate { .. }) {
        forget_readings(&mut tx, places, source_id).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn hold_source(tx: &mut PgConnection, revision: Uuid) -> Result<Uuid, WriteError> {
    // Source-aware writes and publication hold the same row in shared mode.
    sqlx::query_scalar(
        "select source_id from home_assistant_connection where revision = $1 for update",
    )
    .bind(revision)
    .fetch_optional(tx)
    .await?
    .ok_or(WriteError::ConnectionChanged)
}

async fn forget_readings(
    tx: &mut PgConnection,
    places: &Places,
    source: Uuid,
) -> Result<(), WriteError> {
    match places {
        Places::Absent => {}
        Places::Shared => {
            let exists = sqlx::query_scalar::<_, bool>(
                "select to_regclass('place_sensor_observations') is not null",
            )
            .fetch_one(&mut *tx)
            .await?;
            if exists {
                sqlx::query("delete from place_sensor_observations")
                    .execute(tx)
                    .await?;
            }
        }
        Places::Separate { sensors, .. } => {
            sensors.forget(source.into()).await.map_err(|error| {
                tracing::warn!(%error, "could not revoke Filament sensor readings");
                WriteError::UnverifiedClimate
            })?
        }
    }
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

pub fn is_power_source_violation(error: &sqlx::Error) -> bool {
    error.as_database_error().and_then(|db| db.constraint())
        == Some("printer_power_bindings_source_fk")
}
