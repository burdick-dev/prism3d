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
use prism3d_host_db::{Engine, Pool, Read, Transaction, query_pool, query_read, query_tx};
use prism3d_identity::ingress::Ingress;
use sea_query::{Expr, ExprTrait, LockType, OnConflict, Query, SelectStatement};
use uuid::Uuid;

use crate::place_sensors::Places;

const CONNECTION: &str = "home_assistant_connection";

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
    pub async fn hold_credentials(&self, pool: &Pool) -> sqlx::Result<Option<Box<dyn Send>>> {
        let mut tx = pool.begin_fence().await?;
        let matched = self.credentials_match(&mut tx).await?;
        Ok(matched.then(|| Box::new(tx) as Box<dyn Send>))
    }

    /// Verify and fence the exact manual credential on this Host's existing
    /// Admin transaction. Keep it through outlet acknowledgement.
    ///
    /// # Errors
    /// Returns a database error when Host cannot verify or lock the credential.
    pub async fn matches_credentials(&self, tx: &mut Transaction<'_>) -> sqlx::Result<bool> {
        tx.limit_source_wait().await?;
        self.credentials_match(tx).await
    }

    async fn credentials_match(&self, tx: &mut Transaction<'_>) -> sqlx::Result<bool> {
        let query = Query::select()
            .expr(Expr::val(true))
            .from(CONNECTION)
            .and_where(Expr::col("source_id").eq(self.source_id))
            .and_where(Expr::col("url").eq(self.credentials.url.as_str()))
            .and_where(Expr::col("access_token").eq(self.credentials.token()))
            .take();
        let query = lock_source(query, tx.engine(), LockType::Share);
        let matched: Option<bool> = query_tx!(tx, query, query_scalar_with, fetch_optional)?;
        Ok(matched.is_some())
    }
}

fn select_connection<const N: usize>(columns: [&'static str; N]) -> SelectStatement {
    Query::select().columns(columns).from(CONNECTION).take()
}

fn lock_source(mut query: SelectStatement, engine: Engine, lock: LockType) -> SelectStatement {
    // SQLite holds the database's writer reservation from BEGIN IMMEDIATE.
    if engine == Engine::Postgres {
        query.lock(lock);
    }
    query
}

pub async fn load(pool: &Pool) -> sqlx::Result<Option<SavedConnection>> {
    let mut query = select_connection(["url", "access_token", "source_id", "revision"]);
    query.and_where(Expr::col("access_token").is_not_null());
    query_pool!(pool, query, query_as_with, fetch_optional)
}

pub(super) async fn load_managed(pool: &Pool) -> sqlx::Result<(String, Uuid, Uuid)> {
    let query = select_connection(["url", "source_id", "revision"]);
    query_pool!(pool, query, query_as_with, fetch_one)
}

pub(crate) async fn current_source(
    tx: &mut Transaction<'_>,
    revision: Uuid,
) -> sqlx::Result<Option<Uuid>> {
    let mut query = select_connection(["source_id"]);
    query.and_where(Expr::col("revision").eq(revision));
    let query = lock_source(query, tx.engine(), LockType::Share);
    query_tx!(tx, query, query_scalar_with, fetch_optional)
}

pub(super) async fn summary(pool: &Pool) -> sqlx::Result<Option<(String, Uuid)>> {
    let query = select_connection(["url", "revision"]);
    query_pool!(pool, query, query_as_with, fetch_optional)
}

pub(crate) async fn current_selection(
    tx: &mut Transaction<'_>,
    revision: Uuid,
) -> sqlx::Result<Option<(Uuid, String)>> {
    select_for_revision(tx, revision, LockType::Share).await
}

pub(super) async fn revision(db: Read<'_, '_>) -> sqlx::Result<Option<Uuid>> {
    let query = select_connection(["revision"]);
    query_read!(db, query, query_scalar_with, fetch_optional)
}

async fn select_for_revision(
    tx: &mut Transaction<'_>,
    revision: Uuid,
    lock: LockType,
) -> sqlx::Result<Option<(Uuid, String)>> {
    let mut query = select_connection(["source_id", "url"]);
    query.and_where(Expr::col("revision").eq(revision));
    let query = lock_source(query, tx.engine(), lock);
    query_tx!(tx, query, query_as_with, fetch_optional)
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
    mut tx: Transaction<'_>,
    places: &Places,
    power: Option<&PowerBindings>,
    connection: &Connection,
    expected_revision: Option<Uuid>,
) -> Result<Uuid, WriteError> {
    let url = connection.url.as_str();
    let revision = Uuid::new_v4();
    if let Some(expected) = expected_revision {
        let (old_source, old_url) = hold_source(&mut tx, expected).await?;
        let (source, change) = if old_url == url {
            (old_source, SourceChange::RotateCredentials)
        } else {
            (Uuid::new_v4(), SourceChange::Replace)
        };
        check_power(power, old_source.into(), change).await?;
        let query = Query::update()
            .table(CONNECTION)
            .value("url", url)
            .value("access_token", connection.token())
            .value("revision", revision)
            .value("source_id", source)
            .and_where(Expr::col("revision").eq(expected))
            .take();
        if query_tx!(&mut tx, query, query_with, execute)?.rows_affected() == 0 {
            return Err(WriteError::ConnectionChanged);
        }
        // A token rotation preserves identity, not prior access to readings.
        forget_readings(
            #[cfg(test)]
            &mut tx,
            places,
            old_source,
        )
        .await?;
    } else {
        let query = Query::insert()
            .into_table(CONNECTION)
            .columns(["url", "access_token", "source_id", "revision"])
            .values_panic([
                Expr::val(url),
                Expr::val(connection.token()),
                Expr::val(Uuid::new_v4()),
                Expr::val(revision),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .take();
        if query_tx!(&mut tx, query, query_with, execute)?.rows_affected() == 0 {
            return Err(WriteError::ConnectionChanged);
        }
    }
    tx.commit().await?;
    Ok(revision)
}

pub(super) async fn remove(
    mut tx: Transaction<'_>,
    places: &Places,
    power: Option<&PowerBindings>,
    expected_revision: Uuid,
) -> Result<(), WriteError> {
    let (source_id, _) = hold_source(&mut tx, expected_revision).await?;
    let is_bound = match places {
        Places::Absent => false,
        #[cfg(test)]
        Places::Shared => climate_bound(shared_transaction(&mut tx), source_id).await?,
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
    let query = Query::delete()
        .from_table(CONNECTION)
        .and_where(Expr::col("source_id").eq(source_id))
        .take();
    query_tx!(&mut tx, query, query_with, execute)?;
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

async fn hold_source(
    tx: &mut Transaction<'_>,
    revision: Uuid,
) -> Result<(Uuid, String), WriteError> {
    // Admin was verified in this transaction. Take Host's exclusive source
    // lock before reading committed state from owner-local probes.
    select_for_revision(tx, revision, LockType::Update)
        .await?
        .ok_or(WriteError::ConnectionChanged)
}

async fn forget_readings(
    #[cfg(test)] tx: &mut Transaction<'_>,
    places: &Places,
    source: Uuid,
) -> Result<(), WriteError> {
    match places {
        Places::Absent => {}
        #[cfg(test)]
        Places::Shared => forget_shared_readings(shared_transaction(tx)).await?,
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
pub(crate) fn shared_transaction<'a>(tx: &'a mut Transaction<'_>) -> &'a mut sqlx::PgConnection {
    let Transaction::Postgres(tx) = tx else {
        unreachable!("the shared-schema fixture uses PostgreSQL");
    };
    tx
}

#[cfg(test)]
async fn forget_shared_readings(tx: &mut sqlx::PgConnection) -> sqlx::Result<()> {
    let exists: bool =
        sqlx::query_scalar("select to_regclass('place_sensor_observations') is not null")
            .fetch_one(&mut *tx)
            .await?;
    if exists {
        sqlx::query("delete from place_sensor_observations")
            .execute(tx)
            .await?;
    }
    Ok(())
}

#[cfg(test)]
async fn climate_bound(tx: &mut sqlx::PgConnection, source_id: Uuid) -> sqlx::Result<bool> {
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
