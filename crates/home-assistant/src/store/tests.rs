use std::{pin::Pin, sync::Mutex};

use prism3d_contracts::host::source_bindings_v1::{
    BindingReadError, SourceBindingsAccess, bind_source_bindings,
};
use test_support::HostDatabase;

use crate::observations::storage::Binding;
use crate::observations::tests::postgres::{bind_meter, shared_database};
use crate::observations::tests::{ADDRESS, BINDING, PLACE, REVISION, SOURCE, configure};
use crate::place_sensors::tests::Owner;

use super::*;

async fn saved(pool: &Pool) -> SavedConnection {
    load(pool).await.unwrap().expect("saved source")
}

#[tokio::test]
async fn a_printer_only_host_can_rotate_credentials_and_remove_without_place_tables() {
    let database = HostDatabase::start().await;
    let pool = &database.pool;
    assert_eq!(summary(pool).await.unwrap(), None);
    let initial = Connection::manual(ADDRESS.into(), "fixture".into());
    let initial_revision = save(
        pool.begin().await.unwrap(),
        &Places::Absent,
        None,
        &initial,
        None,
    )
    .await
    .unwrap();
    assert!(matches!(
        save(
            pool.begin().await.unwrap(),
            &Places::Absent,
            None,
            &initial,
            None
        )
        .await,
        Err(WriteError::ConnectionChanged)
    ));
    let source = saved(pool).await.source_id;
    let rotated = Connection::manual(ADDRESS.into(), "rotated-fixture".into());
    let revision = save(
        pool.begin().await.unwrap(),
        &Places::Absent,
        None,
        &rotated,
        Some(initial_revision),
    )
    .await
    .unwrap();
    assert_ne!(revision, initial_revision);
    assert_eq!(super::revision(pool.into()).await.unwrap(), Some(revision));
    let persisted = saved(pool).await;
    assert_eq!(
        (persisted.source_id, persisted.revision),
        (source, revision)
    );
    assert_eq!(persisted.credentials.token(), Some("rotated-fixture"));
    assert!(matches!(
        remove(
            pool.begin().await.unwrap(),
            &Places::Absent,
            None,
            initial_revision
        )
        .await,
        Err(WriteError::ConnectionChanged)
    ));
    remove(pool.begin().await.unwrap(), &Places::Absent, None, revision)
        .await
        .unwrap();
    assert_eq!(summary(pool).await.unwrap(), None);
}

#[tokio::test]
async fn an_owner_binding_outage_does_not_allow_disconnecting_a_source() {
    let database = HostDatabase::start().await;
    let pool = &database.pool;
    configure(pool, ADDRESS).await;
    let (owner, separate) = Owner::registered();
    {
        let mut state = owner.state.lock().unwrap();
        state.bindings.insert(Binding::fixture_meter());
        state.binding_outage = true;
    }
    assert!(matches!(
        remove(pool.begin().await.unwrap(), &separate, None, REVISION).await,
        Err(WriteError::UnverifiedClimate)
    ));
    assert_eq!(saved(pool).await.revision, REVISION);

    owner.state.lock().unwrap().binding_outage = false;
    assert!(matches!(
        remove(pool.begin().await.unwrap(), &separate, None, REVISION).await,
        Err(WriteError::ClimateBound)
    ));
    assert_eq!(saved(pool).await.revision, REVISION);

    owner.state.lock().unwrap().bindings.clear();
    remove(pool.begin().await.unwrap(), &separate, None, REVISION)
        .await
        .unwrap();
    assert_eq!(summary(pool).await.unwrap(), None);
}

#[tokio::test]
async fn a_projection_outage_rolls_back_the_new_credential_and_leaves_rotation_retryable() {
    let database = HostDatabase::start().await;
    let pool = &database.pool;
    configure(pool, ADDRESS).await;
    let (owner, separate) = Owner::registered();
    owner.state.lock().unwrap().projection_outage = true;
    let update = Connection::manual(ADDRESS.into(), "rotated-fixture".into());
    assert!(matches!(
        save(
            pool.begin().await.unwrap(),
            &separate,
            None,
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
        None,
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
    bind_meter(database.postgres(), ADDRESS).await;
    sqlx::query(
        "insert into place_sensor_observations (place_id, revision, role, entity_id, source_id, value, unit)
         values ($1, $2, 'power', 'sensor.watts', $3, 31, 'W')",
    )
    .bind(PLACE)
    .bind(BINDING)
    .bind(SOURCE)
    .execute(database.postgres())
    .await
    .unwrap();
    let connection = Connection::manual(ADDRESS.into(), "rotated-fixture".into());
    let revision = save(
        pool.begin().await.unwrap(),
        &Places::Shared,
        None,
        &connection,
        Some(REVISION),
    )
    .await
    .unwrap();
    assert_ne!(revision, REVISION);
    assert!(
        crate::current_readings(database.postgres(), PLACE)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        remove(pool.begin().await.unwrap(), &Places::Shared, None, revision).await,
        Err(WriteError::ClimateBound)
    ));
    assert_eq!(saved(pool).await.revision, revision);
}

#[tokio::test]
async fn an_unavailable_machines_owner_blocks_source_changes_but_not_rotation() {
    let database = HostDatabase::start().await;
    let pool = &database.pool;
    configure(pool, ADDRESS).await;
    let (grant, access) = bind_source_bindings();
    let owner = Arc::new(MachinesProbe {
        access,
        result: Mutex::new(Err(BindingReadError::Unavailable)),
    });
    let power = Some(PowerBindings {
        port: owner.clone(),
        grant: Arc::new(grant),
    });
    let replacement = Connection::manual("https://other.invalid".into(), "fixture".into());
    assert!(matches!(
        save(
            pool.begin().await.unwrap(),
            &Places::Absent,
            power.as_ref(),
            &replacement,
            Some(REVISION)
        )
        .await,
        Err(WriteError::UnverifiedPower)
    ));
    assert!(matches!(
        remove(
            pool.begin().await.unwrap(),
            &Places::Absent,
            power.as_ref(),
            REVISION
        )
        .await,
        Err(WriteError::UnverifiedPower)
    ));
    assert_eq!(saved(pool).await.revision, REVISION);

    let update = Connection::manual(ADDRESS.into(), "rotated-fixture".into());
    let revision = save(
        pool.begin().await.unwrap(),
        &Places::Absent,
        power.as_ref(),
        &update,
        Some(REVISION),
    )
    .await
    .expect("rotation never needs a Machines probe");
    assert_eq!(saved(pool).await.source_id, SOURCE);

    *owner.result.lock().unwrap() = Ok(BindingPresence::Clear);
    remove(
        pool.begin().await.unwrap(),
        &Places::Absent,
        power.as_ref(),
        revision,
    )
    .await
    .expect("a healthy clear check allows removal again");
    assert_eq!(summary(pool).await.unwrap(), None);
}

struct MachinesProbe {
    access: SourceBindingsAccess,
    result: Mutex<Result<BindingPresence, BindingReadError>>,
}

impl SourceBindings for MachinesProbe {
    fn binding_presence<'a>(
        &'a self,
        grant: &'a SourceBindingsGrant,
        source: SourceId,
    ) -> Pin<Box<dyn Future<Output = Result<BindingPresence, BindingReadError>> + Send + 'a>> {
        Box::pin(async move {
            self.access.authorize(grant)?;
            assert_eq!(source, SOURCE.into());
            *self.result.lock().unwrap()
        })
    }
}

#[tokio::test]
async fn a_refreshed_revision_only_invalidates_a_socket_if_the_credential_changed() {
    let database = HostDatabase::start().await;
    let pool = &database.pool;
    configure(pool, ADDRESS).await;
    let authenticated = saved(pool).await;
    let unchanged = Connection::manual(ADDRESS.into(), "fixture".into());
    let refreshed = save(
        pool.begin().await.unwrap(),
        &Places::Absent,
        None,
        &unchanged,
        Some(REVISION),
    )
    .await
    .unwrap();
    assert_ne!(refreshed, REVISION);
    let hold = authenticated.hold_credentials(pool).await.unwrap();
    assert!(hold.is_some());
    drop(hold);
    let mut tx = pool.begin().await.unwrap();
    assert!(authenticated.matches_credentials(&mut tx).await.unwrap());
    tx.rollback().await.unwrap();

    let updated = Connection::manual(ADDRESS.into(), "rotated-fixture".into());
    save(
        pool.begin().await.unwrap(),
        &Places::Absent,
        None,
        &updated,
        Some(refreshed),
    )
    .await
    .unwrap();
    assert!(
        authenticated
            .hold_credentials(pool)
            .await
            .unwrap()
            .is_none()
    );
    let mut tx = pool.begin().await.unwrap();
    assert!(!authenticated.matches_credentials(&mut tx).await.unwrap());
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn a_reopened_host_refuses_a_socket_from_the_replaced_source() {
    let fixture = HostDatabase::start().await;
    configure(&fixture.pool, ADDRESS).await;
    let authenticated = saved(&fixture.pool).await;
    let replacement_url = "https://replacement.invalid";
    let replacement = Connection::manual(replacement_url.into(), "fixture".into());
    let revision = save(
        fixture.pool.begin().await.unwrap(),
        &Places::Absent,
        None,
        &replacement,
        Some(REVISION),
    )
    .await
    .unwrap();
    match &fixture.pool {
        Pool::Postgres(pool) => pool.close().await,
        Pool::Sqlite(pool) => pool.close().await,
    }
    let reopened = Pool::connect_existing(
        fixture.postgres_url(),
        &fixture.sqlite_path().unwrap_or_default(),
    )
    .await
    .unwrap();

    let persisted = saved(&reopened).await;
    assert_ne!(persisted.source_id, SOURCE);
    assert_ne!(persisted.revision, REVISION);
    assert_eq!(persisted.revision, revision);
    assert_eq!(persisted.credentials.url, replacement_url);
    assert_eq!(persisted.credentials.token(), Some("fixture"));
    assert!(
        authenticated
            .hold_credentials(&reopened)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn a_read_only_database_reports_the_write_failure_without_inventing_a_revision() {
    let database = HostDatabase::start().await;
    let pool = &database.pool;
    let (tx, error_code) = match pool {
        Pool::Postgres(pool) => (
            Transaction::Postgres(pool.begin_with("begin read only").await.unwrap()),
            "25006",
        ),
        Pool::Sqlite(pool) => {
            let options = (*pool.connect_options())
                .clone()
                .read_only(true)
                .create_if_missing(false);
            let reader = sqlx::SqlitePool::connect_with(options).await.unwrap();
            // Use a deferred transaction so the write, not the reservation,
            // reports the read-only error that save must propagate.
            (
                Transaction::Sqlite(reader.begin().await.unwrap(), Default::default()),
                "8",
            )
        }
    };
    let update = Connection::manual(ADDRESS.into(), "fixture".into());
    let Err(WriteError::Database(error)) = save(tx, &Places::Absent, None, &update, None).await
    else {
        panic!("a read-only transaction cannot save a connection");
    };
    assert_eq!(
        error
            .as_database_error()
            .and_then(|db| db.code())
            .as_deref(),
        Some(error_code)
    );
    assert_eq!(revision(pool.into()).await.unwrap(), None);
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
