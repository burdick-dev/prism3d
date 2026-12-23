//! Host v1 view of the installed Home Assistant source. No query loads credentials.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use prism3d_contracts::host::configuration_v1::{
    SourceAccess, SourceConfiguration, SourceError, SourceGrant, SourceHold, SourceId,
    SourceVersion,
};
use prism3d_home_assistant::place_sensors::PlaceSourceConfiguration;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::time::timeout;
use uuid::Uuid;

const SOURCE_WAIT: Duration = Duration::from_secs(5);

/// Reserve the HA App's tokenless source on first mount, never overwriting a
/// manual source, adopting a local identity store, or rotating an existing
/// Supervisor source on restart.
pub(crate) async fn register_supervisor(pool: &PgPool) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "insert into home_assistant_connection (url)
         select 'supervisor'
         where not exists (select from profiles) and not exists (select from join_codes)
         on conflict (singleton) do nothing",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query_scalar::<_, bool>(
        "select true from home_assistant_connection where url = 'supervisor' for share",
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await
}

/// Non-secret Home Assistant source reads for one release-registered consumer.
pub struct PostgresSourceConfiguration {
    pool: PgPool,
    access: SourceAccess,
}

enum Selection<'a> {
    Revision(SourceVersion),
    Place(SourceId, &'a str),
}

impl PostgresSourceConfiguration {
    /// Bind to the release's migrated database and the verifier for this consumer.
    #[must_use]
    pub fn new(pool: PgPool, access: SourceAccess) -> Self {
        Self { pool, access }
    }

    async fn read(&self) -> sqlx::Result<Option<SourceVersion>> {
        let current: Option<(Uuid, Uuid)> =
            sqlx::query_as("select source_id, revision from home_assistant_connection")
                .fetch_optional(&self.pool)
                .await?;
        Ok(current.map(|(source, revision)| SourceVersion {
            source: source.into(),
            revision: revision.into(),
        }))
    }

    async fn acquire(
        &self,
        selection: Selection<'_>,
    ) -> sqlx::Result<Option<Transaction<'static, Postgres>>> {
        let mut tx = self
            .pool
            .begin_with("begin isolation level read committed")
            .await?;
        // Bound server-side waits as well: dropping the future queues rollback.
        sqlx::query("set local statement_timeout = '5s'")
            .execute(&mut *tx)
            .await?;
        // Existing settings updates/deletes already take a conflicting lock on
        // this row. Postgres rechecks the predicate if a writer got there first.
        let matched: Option<bool> = match selection {
            Selection::Revision(expected) => {
                sqlx::query_scalar(
                    "select true from home_assistant_connection
                 where source_id = $1 and revision = $2 for share",
                )
                .bind(Uuid::from(expected.source))
                .bind(Uuid::from(expected.revision))
                .fetch_optional(&mut *tx)
                .await?
            }
            Selection::Place(source, url) => {
                sqlx::query_scalar(
                    "select true from home_assistant_connection
                 where source_id = $1 and url = $2 for share",
                )
                .bind(Uuid::from(source))
                .bind(url)
                .fetch_optional(&mut *tx)
                .await?
            }
        };
        Ok(matched.map(|_| tx))
    }

    async fn hold(
        &self,
        grant: &SourceGrant,
        selection: Selection<'_>,
    ) -> Result<SourceHold, SourceError> {
        self.access.authorize(grant)?;
        bounded(self.acquire(selection))
            .await?
            .map(SourceHold::from_guard)
            .ok_or(SourceError::Changed)
    }
}

impl SourceConfiguration for PostgresSourceConfiguration {
    fn current_source<'a>(
        &'a self,
        grant: &'a SourceGrant,
    ) -> Pin<Box<dyn Future<Output = Result<Option<SourceVersion>, SourceError>> + Send + 'a>> {
        Box::pin(async {
            self.access.authorize(grant)?;
            bounded(self.read()).await
        })
    }

    fn hold_source<'a>(
        &'a self,
        grant: &'a SourceGrant,
        expected: SourceVersion,
    ) -> Pin<Box<dyn Future<Output = Result<SourceHold, SourceError>> + Send + 'a>> {
        Box::pin(self.hold(grant, Selection::Revision(expected)))
    }
}

impl PlaceSourceConfiguration for PostgresSourceConfiguration {
    fn hold_selection<'a>(
        &'a self,
        grant: &'a SourceGrant,
        source: SourceId,
        address: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<SourceHold, SourceError>> + Send + 'a>> {
        Box::pin(self.hold(grant, Selection::Place(source, address)))
    }
}

async fn bounded<T>(operation: impl Future<Output = sqlx::Result<T>>) -> Result<T, SourceError> {
    match timeout(SOURCE_WAIT, operation).await {
        Ok(Ok(outcome)) => Ok(outcome),
        Ok(Err(error)) => {
            tracing::error!(%error, "Home Assistant source configuration could not be proved");
            Err(SourceError::Unavailable)
        }
        Err(elapsed) => {
            tracing::error!(%elapsed, "Home Assistant source configuration timed out");
            Err(SourceError::Unavailable)
        }
    }
}

#[cfg(test)]
mod tests {
    use prism3d_contracts::host::configuration_v1::bind_source_configuration;
    use prism3d_home_assistant::place_sensors::PlaceSourceConfiguration;

    use super::{
        PgPool, PostgresSourceConfiguration, SourceConfiguration, SourceError, SourceVersion, Uuid,
    };

    const CURRENT: (Uuid, Uuid) = (Uuid::from_u128(1), Uuid::from_u128(2));
    const ROTATED: Uuid = Uuid::from_u128(3);

    fn version(source: Uuid, revision: Uuid) -> SourceVersion {
        SourceVersion {
            source: source.into(),
            revision: revision.into(),
        }
    }

    async fn configured(pool: &PgPool) {
        sqlx::query(
            "insert into home_assistant_connection (url, access_token, source_id, revision)
             values ('http://fixture.invalid', 'fixture-only', $1, $2)",
        )
        .bind(CURRENT.0)
        .bind(CURRENT.1)
        .execute(pool)
        .await
        .expect("insert fixture source");
    }

    async fn host_database() -> test_support::Postgres {
        let database = test_support::postgres().await;
        crate::migrate(&database.pool).await.expect("migrate Host");
        database
    }

    #[tokio::test]
    async fn foreign_grants_are_refused_even_when_the_database_is_unavailable() {
        let pool = PgPool::connect_lazy("postgres://localhost/fixture").expect("valid fixture URL");
        pool.close().await;
        let (grant, access) = bind_source_configuration();
        let (foreign, _) = bind_source_configuration();
        let adapter = PostgresSourceConfiguration::new(pool, access);
        assert_eq!(
            adapter.current_source(&foreign).await,
            Err(SourceError::Forbidden)
        );
        assert!(matches!(
            adapter
                .hold_source(&foreign, version(CURRENT.0, CURRENT.1))
                .await,
            Err(SourceError::Forbidden)
        ));
        assert_eq!(
            adapter.current_source(&grant).await,
            Err(SourceError::Unavailable)
        );
        assert!(matches!(
            adapter
                .hold_source(&grant, version(CURRENT.0, CURRENT.1))
                .await,
            Err(SourceError::Unavailable)
        ));
    }

    #[tokio::test]
    async fn reads_empty_and_configured_sources_without_caching() {
        let fixture = host_database().await;
        let (grant, access) = bind_source_configuration();
        let adapter = PostgresSourceConfiguration::new(fixture.pool.clone(), access);
        assert_eq!(adapter.current_source(&grant).await, Ok(None));
        configured(&fixture.pool).await;
        assert_eq!(
            adapter.current_source(&grant).await,
            Ok(Some(version(CURRENT.0, CURRENT.1)))
        );
        sqlx::query("delete from home_assistant_connection")
            .execute(&fixture.pool)
            .await
            .expect("remove fixture source");
        assert!(matches!(
            adapter
                .hold_source(&grant, version(CURRENT.0, CURRENT.1))
                .await,
            Err(SourceError::Changed)
        ));
        assert_eq!(adapter.current_source(&grant).await, Ok(None));
    }

    #[tokio::test]
    async fn a_picker_hold_rejects_a_different_address_even_with_the_current_id() {
        let fixture = host_database().await;
        configured(&fixture.pool).await;
        let (grant, access) = bind_source_configuration();
        let adapter = PostgresSourceConfiguration::new(fixture.pool.clone(), access);
        let source = CURRENT.0.into();
        let mismatched = adapter
            .hold_selection(&grant, source, "https://elsewhere.invalid")
            .await;
        assert!(matches!(mismatched, Err(SourceError::Changed)));
        let _hold = adapter
            .hold_selection(&grant, source, "http://fixture.invalid")
            .await
            .expect("hold the exact discovery selection");
    }

    #[tokio::test]
    async fn an_exhausted_source_pool_times_out_and_the_same_picker_can_recover() {
        let fixture = host_database().await;
        configured(&fixture.pool).await;
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(std::time::Duration::from_secs(60))
            .connect(&fixture.url)
            .await
            .unwrap();
        let occupied = pool.acquire().await.unwrap();
        let (grant, access) = bind_source_configuration();
        let adapter = PostgresSourceConfiguration::new(pool, access);
        let selection =
            || adapter.hold_selection(&grant, CURRENT.0.into(), "http://fixture.invalid");

        // No connection can answer until the test releases it. Let the adapter's
        // deadline pass before the pool's own acquisition deadline.
        tokio::time::pause();
        let start = tokio::time::Instant::now();
        assert!(matches!(selection().await, Err(SourceError::Unavailable)));
        assert!((5_000..5_010).contains(&start.elapsed().as_millis()));
        tokio::time::resume();
        drop(occupied);

        let _hold = selection()
            .await
            .expect("the same picker selection can be held again");
    }

    #[tokio::test]
    async fn the_supervisor_source_is_tokenless_and_keeps_its_version_on_restart() {
        let fixture = host_database().await;
        super::register_supervisor(&fixture.pool).await.unwrap();
        let (source, revision, token): (_, _, Option<String>) = sqlx::query_as(
            "select source_id, revision, access_token from home_assistant_connection",
        )
        .fetch_one(&fixture.pool)
        .await
        .expect("Supervisor seeds one source version");
        assert_eq!(token, None);
        assert!(!crate::validate_local_database(&fixture.pool).await.unwrap());
        super::register_supervisor(&fixture.pool).await.unwrap();
        let (grant, access) = bind_source_configuration();
        let adapter = PostgresSourceConfiguration::new(fixture.pool.clone(), access);
        assert_eq!(
            adapter.current_source(&grant).await,
            Ok(Some(version(source, revision)))
        );
        let _hold = adapter
            .hold_source(&grant, version(source, revision))
            .await
            .expect("hold the seeded source");
    }

    #[tokio::test]
    async fn supervisor_startup_does_not_replace_a_saved_manual_source() {
        let fixture = host_database().await;
        configured(&fixture.pool).await;
        assert!(matches!(
            super::register_supervisor(&fixture.pool).await,
            Err(sqlx::Error::RowNotFound)
        ));
        let (grant, access) = bind_source_configuration();
        let adapter = PostgresSourceConfiguration::new(fixture.pool.clone(), access);
        assert_eq!(
            adapter.current_source(&grant).await,
            Ok(Some(version(CURRENT.0, CURRENT.1)))
        );
    }

    #[tokio::test]
    async fn supervisor_startup_does_not_adopt_an_initialized_local_host() {
        let fixture = host_database().await;
        sqlx::query("insert into profiles (id, name) values (gen_random_uuid(), 'Local user')")
            .execute(&fixture.pool)
            .await
            .unwrap();
        assert!(matches!(
            super::register_supervisor(&fixture.pool).await,
            Err(sqlx::Error::RowNotFound)
        ));
        assert!(crate::validate_local_database(&fixture.pool).await.unwrap());
    }

    #[tokio::test]
    async fn a_held_version_blocks_rotation_until_drop_and_rejects_stale_versions() {
        let fixture = host_database().await;
        configured(&fixture.pool).await;
        let (grant, access) = bind_source_configuration();
        let adapter = PostgresSourceConfiguration::new(fixture.pool.clone(), access);
        let expected = version(CURRENT.0, CURRENT.1);
        let hold = adapter
            .hold_source(&grant, expected)
            .await
            .expect("hold current version");
        let mut writer = fixture.pool.begin().await.expect("begin competing write");
        sqlx::query("set local lock_timeout = '50ms'")
            .execute(&mut *writer)
            .await
            .expect("bound fixture lock wait");
        let rotate = "update home_assistant_connection set access_token = 'rotated', revision = $1";
        let blocked = sqlx::query(rotate)
            .bind(ROTATED)
            .execute(&mut *writer)
            .await
            .expect_err("a held source excludes rotation");
        assert_eq!(
            blocked
                .as_database_error()
                .and_then(|db| db.code())
                .as_deref(),
            Some("55P03")
        );
        writer.rollback().await.expect("discard blocked write");
        drop(hold);

        sqlx::query(rotate)
            .bind(ROTATED)
            .execute(&fixture.pool)
            .await
            .expect("rotation proceeds after release");
        assert_eq!(
            adapter.current_source(&grant).await,
            Ok(Some(version(CURRENT.0, ROTATED)))
        );
        for stale in [expected, version(Uuid::from_u128(4), ROTATED)] {
            assert!(matches!(
                adapter.hold_source(&grant, stale).await,
                Err(SourceError::Changed)
            ));
        }
    }
}
