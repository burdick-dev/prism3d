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
use sea_query::{
    Expr, ExprTrait, Func, LockType, OnConflict, PostgresQueryBuilder, Query, SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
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
    pub async fn hold_credentials(&self, pool: &PgPool) -> sqlx::Result<Option<Box<dyn Send>>> {
        let mut tx = pool
            .begin_with("begin isolation level read committed")
            .await?;
        // Keep PostgreSQL's transaction-local timeout; SeaQuery has no SET LOCAL statement.
        // ast-grep-ignore: owner-handwritten-query
        sqlx::query("set local statement_timeout = '5s'")
            .execute(&mut *tx)
            .await?;
        let (sql, args) = Query::select()
            .expr(Expr::val(true))
            .from(CONNECTION)
            .and_where(Expr::col("source_id").eq(self.source_id))
            .and_where(Expr::col("url").eq(self.credentials.url.as_str()))
            .and_where(Expr::col("access_token").eq(self.credentials.token()))
            .lock(LockType::Share)
            .build_sqlx(PostgresQueryBuilder);
        let matched: Option<bool> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
            .fetch_optional(&mut *tx)
            .await?;
        Ok(matched.map(|_| Box::new(tx) as Box<dyn Send>))
    }
}

fn select_connection<const N: usize>(columns: [&'static str; N]) -> SelectStatement {
    Query::select().columns(columns).from(CONNECTION).take()
}

pub async fn load(pool: &PgPool) -> Result<Option<SavedConnection>, sqlx::Error> {
    let (sql, args) = select_connection(["url", "access_token", "source_id", "revision"])
        .and_where(Expr::col("access_token").is_not_null())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

pub(super) async fn load_managed(pool: &PgPool) -> sqlx::Result<(String, Uuid, Uuid)> {
    let (sql, args) =
        select_connection(["url", "source_id", "revision"]).build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
}

pub(crate) async fn current_source(
    db: impl sqlx::PgExecutor<'_>,
    revision: Uuid,
) -> sqlx::Result<Option<Uuid>> {
    let (sql, args) = select_connection(["source_id"])
        .and_where(Expr::col("revision").eq(revision))
        .lock(LockType::Share)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await
}

pub(super) async fn summary(pool: &PgPool) -> Result<Option<(String, Uuid)>, sqlx::Error> {
    let (sql, args) = select_connection(["url", "revision"]).build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

pub(crate) async fn current_selection(
    db: &mut PgConnection,
    revision: Uuid,
) -> sqlx::Result<Option<(Uuid, String)>> {
    select_for_revision(db, revision, LockType::Share).await
}

pub(super) async fn revision(db: impl sqlx::PgExecutor<'_>) -> Result<Option<Uuid>, sqlx::Error> {
    let (sql, args) = select_connection(["revision"]).build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(db)
        .await
}

async fn select_for_revision(
    db: &mut PgConnection,
    revision: Uuid,
    lock: LockType,
) -> sqlx::Result<Option<(Uuid, String)>> {
    let (sql, args) = select_connection(["source_id", "url"])
        .and_where(Expr::col("revision").eq(revision))
        .lock(lock)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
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
    let url = connection.url.as_str();
    let (sql, args) = if let Some(revision) = expected_revision {
        Query::update()
            .table(CONNECTION)
            .value("url", url)
            .value("access_token", connection.token())
            .value("revision", Expr::keyword_default())
            .value(
                "source_id",
                Expr::case(Expr::col("url").ne(url), Func::cust("gen_random_uuid"))
                    .finally(Expr::col("source_id")),
            )
            .and_where(Expr::col("revision").eq(revision))
            .returning_col("revision")
            .build_sqlx(PostgresQueryBuilder)
    } else {
        Query::insert()
            .into_table(CONNECTION)
            .columns(["url", "access_token"])
            .values([Expr::val(url), Expr::val(connection.token())])
            .expect("the new connection supplies both URL and token columns")
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning_col("revision")
            .build_sqlx(PostgresQueryBuilder)
    };
    let revision = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(WriteError::ConnectionChanged)?;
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
    let (sql, args) = Query::delete()
        .from_table(CONNECTION)
        .and_where(Expr::col("source_id").eq(source_id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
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
    select_for_revision(tx, revision, LockType::Update)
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
        Places::Shared => forget_shared_readings(tx).await?,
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
async fn forget_shared_readings(tx: &mut PgConnection) -> sqlx::Result<()> {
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
