//! One source per installation. Only manually configured hosts persist a token.

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use prism3d_contracts::host::{
    configuration_v1::SourceId,
    source_bindings_v1::{
        BindingCheck, BindingOwner, BindingPresence, SourceBindingChecks, SourceBindings,
        SourceBindingsGrant, SourceChange, SourceChangeError,
    },
};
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

    fn token(&self) -> Option<&str> {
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

impl SavedConnection {
    /// Hold this exact manual provider credential through outlet acknowledgement.
    /// An identical save can advance the revision without replacing the
    /// credential. A different credential or source cannot validate this socket.
    ///
    /// # Errors
    /// Returns a database error when Host cannot verify or lock the credential.
    pub async fn hold_credentials(&self, pool: &PgPool) -> sqlx::Result<Option<Box<dyn Send>>> {
        let mut tx = pool
            .begin_with("begin isolation level read committed")
            .await?;
        // Bound the server-side lock wait as well as the command's deadline.
        sqlx::query("set local statement_timeout = '5s'")
            .execute(&mut *tx)
            .await?;
        let matched: Option<bool> = sqlx::query_scalar(
            "select true from home_assistant_connection
             where source_id = $1 and url = $2 and access_token = $3 for share",
        )
        .bind(self.source_id)
        .bind(&self.credentials.url)
        .bind(self.credentials.token())
        .fetch_optional(&mut *tx)
        .await?;
        Ok(matched.map(|_| Box::new(tx) as Box<dyn Send>))
    }
}

pub async fn load(pool: &PgPool) -> Result<Option<SavedConnection>, sqlx::Error> {
    sqlx::query_as(
        "select url, access_token, source_id, revision from home_assistant_connection
         where access_token is not null",
    )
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
    UnverifiedPower,
    ClimateBound,
    UnverifiedClimate,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for WriteError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(Clone)]
pub(crate) struct PowerBindings {
    pub(crate) port: Arc<dyn SourceBindings>,
    pub(crate) grant: Arc<SourceBindingsGrant>,
}

// Host remains fail-closed even if the installed owner's implementation stalls.
const POWER_PROBE_WAIT: Duration = Duration::from_secs(6);

async fn check_power(
    power: Option<&PowerBindings>,
    source: SourceId,
    change: SourceChange,
) -> Result<(), WriteError> {
    let machines = power.map_or(BindingCheck::Omitted, |power| BindingCheck::Installed {
        port: power.port.as_ref(),
        grant: &power.grant,
    });
    // Filament retains its existing removal and projection handling below.
    let checks = SourceBindingChecks {
        machines,
        filament: BindingCheck::Omitted,
    };
    match tokio::time::timeout(POWER_PROBE_WAIT, checks.check(source, change)).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(SourceChangeError::Bound(BindingOwner::Machines))) => Err(WriteError::PowerBound),
        Ok(Err(SourceChangeError::Bound(BindingOwner::Filament))) => Err(WriteError::ClimateBound),
        Ok(Err(error @ SourceChangeError::Unverified { .. })) => {
            tracing::warn!(%error, "could not verify printer power bindings");
            Err(WriteError::UnverifiedPower)
        }
        Err(elapsed) => {
            tracing::warn!(%elapsed, "printer power binding check timed out");
            Err(WriteError::UnverifiedPower)
        }
    }
}

pub(super) async fn save(
    mut tx: sqlx::PgTransaction<'_>,
    places: &Places,
    power: Option<&PowerBindings>,
    connection: &Connection,
    expected_revision: Option<Uuid>,
) -> Result<Uuid, WriteError> {
    let old_source = match expected_revision {
        Some(revision) => {
            let (source, url) = hold_source(&mut tx, revision).await?;
            let change = if url == connection.url {
                SourceChange::RotateCredentials
            } else {
                SourceChange::Replace
            };
            check_power(power, source.into(), change).await?;
            Some(source)
        }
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
        forget_readings(
            #[cfg(test)]
            &mut tx,
            places,
            source,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(revision)
}

pub(super) async fn remove(
    mut tx: sqlx::PgTransaction<'_>,
    places: &Places,
    power: Option<&PowerBindings>,
    expected_revision: Uuid,
) -> Result<(), WriteError> {
    let (source_id, _) = hold_source(&mut tx, expected_revision).await?;
    let is_bound = match places {
        Places::Absent => false,
        #[cfg(test)]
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
    check_power(power, source_id.into(), SourceChange::Remove).await?;
    sqlx::query("delete from home_assistant_connection where source_id = $1")
        .bind(source_id)
        .execute(&mut *tx)
        .await?;
    if matches!(places, Places::Separate { .. }) {
        forget_readings(
            #[cfg(test)]
            &mut tx,
            places,
            source_id,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn hold_source(tx: &mut PgConnection, revision: Uuid) -> Result<(Uuid, String), WriteError> {
    // Admin was verified in this transaction. Take Host's exclusive source
    // lock before reading committed state from owner-local probes.
    sqlx::query_as(
        "select source_id, url from home_assistant_connection where revision = $1 for update",
    )
    .bind(revision)
    .fetch_optional(tx)
    .await?
    .ok_or(WriteError::ConnectionChanged)
}

async fn forget_readings(
    #[cfg(test)] tx: &mut PgConnection,
    places: &Places,
    source: Uuid,
) -> Result<(), WriteError> {
    match places {
        Places::Absent => {}
        #[cfg(test)]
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

#[cfg(test)]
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
