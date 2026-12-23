use sqlx::PgPool;

use crate::observations::tests::postgres::{
    ADDRESS, BINDING, PLACE, REVISION, SOURCE, bind_meter, configure, shared_database,
};
use crate::place_sensors::tests::Owner;

use super::*;

async fn saved(pool: &PgPool) -> SavedConnection {
    load(pool).await.unwrap().expect("saved source")
}

#[tokio::test]
async fn a_printer_only_host_can_rotate_credentials_and_remove_without_place_tables() {
    let database = test_support::migrated_by_prism3d().await;
    let pool = &database.pool;
    assert_eq!(summary(pool).await.unwrap(), None);
    let initial = Connection::manual(ADDRESS.into(), "fixture".into());
    let initial_revision = save(pool.begin().await.unwrap(), &Places::Shared, &initial, None)
        .await
        .unwrap();
    assert!(matches!(
        save(pool.begin().await.unwrap(), &Places::Shared, &initial, None).await,
        Err(WriteError::ConnectionChanged)
    ));
    let source = saved(pool).await.source_id;
    let rotated = Connection::manual(ADDRESS.into(), "rotated-fixture".into());
    let revision = save(
        pool.begin().await.unwrap(),
        &Places::Shared,
        &rotated,
        Some(initial_revision),
    )
    .await
    .unwrap();
    assert_ne!(revision, initial_revision);
    assert_eq!(super::revision(pool).await.unwrap(), Some(revision));
    let persisted = saved(pool).await;
    assert_eq!(
        (persisted.source_id, persisted.revision),
        (source, revision)
    );
    assert_eq!(persisted.credentials.token(), Some("rotated-fixture"));
    assert!(matches!(
        remove(
            pool.begin().await.unwrap(),
            &Places::Shared,
            initial_revision
        )
        .await,
        Err(WriteError::ConnectionChanged)
    ));
    remove(pool.begin().await.unwrap(), &Places::Shared, revision)
        .await
        .unwrap();
    assert_eq!(summary(pool).await.unwrap(), None);
}

#[tokio::test]
async fn an_owner_binding_outage_does_not_allow_disconnecting_a_source() {
    let database = shared_database().await;
    let pool = &database.pool;
    configure(pool, ADDRESS).await;
    bind_meter(pool, ADDRESS).await;
    let (owner, separate) = Owner::registered();
    let bindings = Places::Shared
        .bindings(pool, SOURCE.into(), ADDRESS)
        .await
        .unwrap();
    {
        let mut state = owner.state.lock().unwrap();
        state.bindings = bindings;
        state.binding_outage = true;
    }
    assert!(matches!(
        remove(pool.begin().await.unwrap(), &separate, REVISION).await,
        Err(WriteError::UnverifiedClimate)
    ));
    assert_eq!(saved(pool).await.revision, REVISION);

    owner.state.lock().unwrap().binding_outage = false;
    assert!(matches!(
        remove(pool.begin().await.unwrap(), &separate, REVISION).await,
        Err(WriteError::ClimateBound)
    ));
    assert_eq!(saved(pool).await.revision, REVISION);

    owner.state.lock().unwrap().bindings.clear();
    remove(pool.begin().await.unwrap(), &separate, REVISION)
        .await
        .unwrap();
    assert_eq!(summary(pool).await.unwrap(), None);
}

#[tokio::test]
async fn a_projection_outage_rolls_back_the_new_credential_and_leaves_rotation_retryable() {
    let database = test_support::migrated_by_prism3d().await;
    let pool = &database.pool;
    configure(pool, ADDRESS).await;
    let (owner, separate) = Owner::registered();
    owner.state.lock().unwrap().projection_outage = true;
    let update = Connection::manual(ADDRESS.into(), "rotated-fixture".into());
    assert!(matches!(
        save(
            pool.begin().await.unwrap(),
            &separate,
            &update,
            Some(REVISION)
        )
        .await,
        Err(WriteError::UnverifiedClimate)
    ));
    let unchanged = saved(pool).await;
    assert_eq!(unchanged.revision, REVISION);
    assert_eq!(unchanged.credentials.token(), Some("fixture"));

    owner.state.lock().unwrap().projection_outage = false;
    let revision = save(
        pool.begin().await.unwrap(),
        &separate,
        &update,
        Some(REVISION),
    )
    .await
    .unwrap();
    let rotated = saved(pool).await;
    assert_ne!(rotated.revision, REVISION);
    assert_eq!((rotated.source_id, rotated.revision), (SOURCE, revision));
    assert_eq!(rotated.credentials.token(), Some("rotated-fixture"));
}

#[tokio::test]
async fn shared_rotation_keeps_the_binding_but_drops_its_old_reading() {
    let database = shared_database().await;
    let pool = &database.pool;
    configure(pool, ADDRESS).await;
    bind_meter(pool, ADDRESS).await;
    sqlx::query(
        "insert into place_sensor_observations (place_id, revision, role, entity_id, source_id, value, unit)
         values ($1, $2, 'power', 'sensor.watts', $3, 31, 'W')",
    )
    .bind(PLACE)
    .bind(BINDING)
    .bind(SOURCE)
    .execute(pool)
    .await
    .unwrap();
    let connection = Connection::manual(ADDRESS.into(), "rotated-fixture".into());
    let revision = save(
        pool.begin().await.unwrap(),
        &Places::Shared,
        &connection,
        Some(REVISION),
    )
    .await
    .unwrap();
    assert_ne!(revision, REVISION);
    assert!(
        crate::current_readings(pool, PLACE)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        remove(pool.begin().await.unwrap(), &Places::Shared, revision).await,
        Err(WriteError::ClimateBound)
    ));
    assert_eq!(saved(pool).await.revision, revision);
}

#[tokio::test]
async fn a_printer_power_binding_blocks_source_removal_even_without_filament() {
    let database = test_support::migrated_by_prism3d().await;
    let pool = &database.pool;
    configure(pool, ADDRESS).await;
    sqlx::query(
        "with printer as (
             insert into printers (id, name) values (gen_random_uuid(), 'Fixture printer') returning id
         )
         insert into printer_power_bindings (printer_id, revision, connection_url, device_id, device_name, power)
         select id, gen_random_uuid(), $1, 'meter', 'Fixture meter', 'sensor.watts' from printer",
    )
    .bind(ADDRESS)
    .execute(pool)
    .await
    .unwrap();
    assert!(matches!(
        remove(pool.begin().await.unwrap(), &Places::Absent, REVISION).await,
        Err(WriteError::PowerBound)
    ));
    let update = Connection::manual(ADDRESS.into(), "rotated-fixture".into());
    let revision = save(
        pool.begin().await.unwrap(),
        &Places::Absent,
        &update,
        Some(REVISION),
    )
    .await
    .expect("the same address keeps its power binding");
    assert!(matches!(
        remove(pool.begin().await.unwrap(), &Places::Absent, revision).await,
        Err(WriteError::PowerBound)
    ));
    assert_eq!(saved(pool).await.revision, revision);
}

#[tokio::test]
async fn a_read_only_database_reports_the_write_failure_without_inventing_a_revision() {
    let database = test_support::migrated_by_prism3d().await;
    let pool = &database.pool;
    let tx = pool.begin_with("begin read only").await.unwrap();
    let update = Connection::manual(ADDRESS.into(), "fixture".into());
    let Err(WriteError::Database(error)) = save(tx, &Places::Absent, &update, None).await else {
        panic!("a read-only transaction cannot save a connection");
    };
    assert_eq!(
        error
            .as_database_error()
            .and_then(|db| db.code())
            .as_deref(),
        Some("25006")
    );
    assert_eq!(revision(pool).await.unwrap(), None);
}

#[tokio::test]
async fn a_managed_connection_reports_a_failed_supervisor_socket_without_a_manual_token() {
    let endpoint = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let managed = Connection {
        url: "supervisor".into(),
        auth: Auth::Supervisor(Ingress::fixture(endpoint.local_addr().unwrap().port())),
    };
    assert_eq!(managed.token(), None);
    let close = async { drop(endpoint.accept().await.unwrap().0) };
    let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(client::check(&managed), close)
    })
    .await
    .unwrap();
    assert!(matches!(result, Err(Error::Unreachable)));
}
