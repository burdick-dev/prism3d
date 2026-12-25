use std::time::Duration;

use prism3d_contracts::host::configuration_v1::bind_source_configuration;
use prism3d_home_assistant::place_sensors::PlaceSourceConfiguration;
use prism3d_host_db::{Pool, Transaction, query_pool, query_tx};
use sea_query::{Expr, Query, UpdateStatement};
use sqlx::{postgres::PgPoolOptions, sqlite::SqlitePoolOptions};
use test_support::HostDatabase;
use uuid::Uuid;

use super::{HostSourceConfiguration, SourceConfiguration, SourceError, SourceVersion};

const CURRENT: (Uuid, Uuid) = (Uuid::from_u128(1), Uuid::from_u128(2));
const ROTATED: Uuid = Uuid::from_u128(3);

fn version(source: Uuid, revision: Uuid) -> SourceVersion {
    SourceVersion {
        source: source.into(),
        revision: revision.into(),
    }
}

async fn configured(pool: &Pool) {
    let query = Query::insert()
        .into_table("home_assistant_connection")
        .columns(["url", "access_token", "source_id", "revision"])
        .values_panic([
            Expr::val("http://fixture.invalid"),
            Expr::val("fixture-only"),
            Expr::val(CURRENT.0),
            Expr::val(CURRENT.1),
        ])
        .take();
    query_pool!(pool, query, query_with, execute).expect("insert fixture source");
}

fn rotate() -> UpdateStatement {
    Query::update()
        .table("home_assistant_connection")
        .value("access_token", "rotated")
        .value("revision", ROTATED)
        .take()
}

#[tokio::test]
async fn foreign_grants_are_refused_even_when_the_database_is_unavailable() {
    let fixture = HostDatabase::start().await;
    match &fixture.pool {
        Pool::Postgres(pool) => pool.close().await,
        Pool::Sqlite(pool) => pool.close().await,
    }
    let (grant, access) = bind_source_configuration();
    let (foreign, _) = bind_source_configuration();
    let adapter = HostSourceConfiguration::new(fixture.pool.clone(), access);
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
    let fixture = HostDatabase::start().await;
    let (grant, access) = bind_source_configuration();
    let adapter = HostSourceConfiguration::new(fixture.pool.clone(), access);
    assert_eq!(adapter.current_source(&grant).await, Ok(None));
    configured(&fixture.pool).await;
    assert_eq!(
        adapter.current_source(&grant).await,
        Ok(Some(version(CURRENT.0, CURRENT.1)))
    );
    let delete = Query::delete()
        .from_table("home_assistant_connection")
        .take();
    query_pool!(&fixture.pool, delete, query_with, execute).expect("remove fixture source");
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
    let fixture = HostDatabase::start().await;
    configured(&fixture.pool).await;
    let (grant, access) = bind_source_configuration();
    let adapter = HostSourceConfiguration::new(fixture.pool.clone(), access);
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
    let fixture = HostDatabase::start().await;
    configured(&fixture.pool).await;
    let (pool, occupied) = match &fixture.pool {
        Pool::Postgres(native) => {
            let pool = PgPoolOptions::new()
                .max_connections(1)
                .acquire_timeout(Duration::from_secs(60))
                .connect_with((*native.connect_options()).clone())
                .await
                .unwrap();
            let occupied = pool.acquire().await.unwrap();
            (Pool::Postgres(pool), Box::new(occupied) as Box<dyn Send>)
        }
        Pool::Sqlite(native) => {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .acquire_timeout(Duration::from_secs(60))
                .connect_with((*native.connect_options()).clone())
                .await
                .unwrap();
            let occupied = pool.acquire().await.unwrap();
            (Pool::Sqlite(pool), Box::new(occupied) as Box<dyn Send>)
        }
    };
    let (grant, access) = bind_source_configuration();
    let adapter = HostSourceConfiguration::new(pool, access);
    let selection = || adapter.hold_selection(&grant, CURRENT.0.into(), "http://fixture.invalid");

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
    let fixture = HostDatabase::start().await;
    crate::register_supervisor(&fixture.pool).await.unwrap();
    let query = Query::select()
        .columns(["source_id", "revision", "access_token"])
        .from("home_assistant_connection")
        .take();
    let (source, revision, token): (_, _, Option<String>) =
        query_pool!(&fixture.pool, query, query_as_with, fetch_one)
            .expect("Supervisor seeds one source version");
    assert_eq!(token, None);
    assert!(
        prism3d_home_assistant::load_manual_connection(&fixture.pool)
            .await
            .unwrap()
            .is_none()
    );
    assert!(!crate::validate_local_database(&fixture.pool).await.unwrap());
    crate::register_supervisor(&fixture.pool).await.unwrap();
    let (grant, access) = bind_source_configuration();
    let adapter = HostSourceConfiguration::new(fixture.pool.clone(), access);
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
    let fixture = HostDatabase::start().await;
    configured(&fixture.pool).await;
    assert!(matches!(
        crate::register_supervisor(&fixture.pool).await,
        Err(sqlx::Error::RowNotFound)
    ));
    let (grant, access) = bind_source_configuration();
    let adapter = HostSourceConfiguration::new(fixture.pool.clone(), access);
    assert_eq!(
        adapter.current_source(&grant).await,
        Ok(Some(version(CURRENT.0, CURRENT.1)))
    );
}

#[tokio::test]
async fn supervisor_startup_does_not_adopt_an_initialized_local_host() {
    let fixture = HostDatabase::start().await;
    let query = Query::insert()
        .into_table("profiles")
        .columns(["id", "name"])
        .values_panic([Expr::val(Uuid::from_u128(4)), Expr::val("Local user")])
        .take();
    query_pool!(&fixture.pool, query, query_with, execute).unwrap();
    assert!(matches!(
        crate::register_supervisor(&fixture.pool).await,
        Err(sqlx::Error::RowNotFound)
    ));
    assert!(crate::validate_local_database(&fixture.pool).await.unwrap());
}

#[tokio::test]
async fn a_held_version_blocks_rotation_until_drop_and_rejects_stale_versions() {
    let fixture = HostDatabase::start().await;
    configured(&fixture.pool).await;
    let (mut writer, error_code) = match &fixture.pool {
        Pool::Postgres(pool) => {
            let mut tx = pool.begin().await.unwrap();
            sqlx::query("set local lock_timeout = '50ms'")
                .execute(&mut *tx)
                .await
                .unwrap();
            (Transaction::Postgres(tx), "55P03")
        }
        Pool::Sqlite(pool) => {
            // A zero busy timeout survives rollback. Keep it off the Host pool,
            // where a stale-version check can race a preceding hold's rollback.
            let options = (*pool.connect_options())
                .clone()
                .busy_timeout(Duration::ZERO);
            let probe = SqlitePoolOptions::new()
                .max_connections(1)
                .connect_lazy_with(options);
            // Defer the reservation so the UPDATE itself reports SQLITE_BUSY.
            let tx = probe.begin().await.unwrap();
            (Transaction::Sqlite(tx, Default::default()), "5")
        }
    };
    let (grant, access) = bind_source_configuration();
    let adapter = HostSourceConfiguration::new(fixture.pool.clone(), access);
    let expected = version(CURRENT.0, CURRENT.1);
    let hold = adapter
        .hold_source(&grant, expected)
        .await
        .expect("hold current version");
    let blocked = query_tx!(&mut writer, rotate(), query_with, execute)
        .map(|result| result.rows_affected())
        .expect_err("a held source excludes rotation");
    assert_eq!(
        blocked
            .as_database_error()
            .and_then(|db| db.code())
            .as_deref(),
        Some(error_code)
    );
    writer.rollback().await.expect("discard blocked write");
    drop(hold);

    query_pool!(&fixture.pool, rotate(), query_with, execute)
        .expect("rotation proceeds after release");
    assert_eq!(
        adapter.current_source(&grant).await,
        Ok(Some(version(CURRENT.0, ROTATED)))
    );
    for stale in [expected, version(Uuid::from_u128(4), ROTATED)] {
        assert_eq!(
            adapter.hold_source(&grant, stale).await.map(drop),
            Err(SourceError::Changed)
        );
    }
}

#[tokio::test]
async fn a_hold_behind_a_writer_rechecks_the_version_after_commit() {
    let fixture = HostDatabase::start().await;
    configured(&fixture.pool).await;
    let mut writer = fixture.pool.begin().await.unwrap();
    query_tx!(&mut writer, rotate(), query_with, execute).unwrap();

    let (grant, access) = bind_source_configuration();
    let adapter = HostSourceConfiguration::new(fixture.pool.clone(), access);
    let mut acquire = adapter.hold_source(&grant, version(CURRENT.0, CURRENT.1));
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut acquire)
            .await
            .is_err(),
        "a pending rotation cannot validate the previous committed source for a peer write"
    );
    writer.commit().await.unwrap();
    assert!(matches!(acquire.await, Err(SourceError::Changed)));
}

#[tokio::test]
async fn source_checks_reuse_the_admin_transaction_without_accepting_stale_or_foreign_selections() {
    let fixture = HostDatabase::start().await;
    let (grant, access) = bind_source_configuration();
    let (foreign, _) = bind_source_configuration();
    let adapter = HostSourceConfiguration::new(fixture.pool.clone(), access);
    let mut tx = fixture.pool.begin().await.unwrap();
    assert_eq!(adapter.current_source_in(&grant, &mut tx).await, Ok(None));
    tx.rollback().await.unwrap();

    configured(&fixture.pool).await;
    let mut tx = fixture.pool.begin().await.unwrap();
    let expected = version(CURRENT.0, CURRENT.1);
    assert_eq!(
        adapter.current_source_in(&grant, &mut tx).await,
        Ok(Some(expected))
    );
    assert_eq!(
        adapter.current_source_in(&foreign, &mut tx).await,
        Err(SourceError::Forbidden)
    );
    assert_eq!(
        adapter
            .check_version(&grant, &mut tx, version(CURRENT.0, ROTATED))
            .await,
        Err(SourceError::Changed)
    );
    assert_eq!(
        adapter.check_version(&grant, &mut tx, expected).await,
        Ok(())
    );
    assert_eq!(
        adapter
            .check_selection_in(&foreign, &mut tx, expected.source, "http://fixture.invalid")
            .await,
        Err(SourceError::Forbidden)
    );
    assert_eq!(
        adapter
            .check_selection_in(&grant, &mut tx, expected.source, "https://other.invalid")
            .await,
        Err(SourceError::Changed)
    );
    assert_eq!(
        adapter
            .check_selection_in(&grant, &mut tx, expected.source, "http://fixture.invalid")
            .await,
        Ok(())
    );
    tx.rollback().await.unwrap();
}
