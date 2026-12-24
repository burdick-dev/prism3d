use futures::StreamExt;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgListener};
use tokio::{
    net::TcpListener,
    sync::{Notify, watch},
    time::timeout,
};
use uuid::Uuid;

use crate::observations::{
    Error, current_readings, invalidate, run, session, snapshots,
    storage::{Binding, Source},
};
use crate::place_sensors::{Places, tests::Owner};

use super::postgres::{bind_meter, shared_database};
use super::{
    ADDRESS, BINDING, LIMIT, PLACE, REVISION, accept_subscription, configure, event, manual,
    sample, send, snapshot,
};

async fn shared_source(address: &str) -> super::postgres::SharedDatabase {
    let database = shared_database().await;
    configure(&database.pool, address).await;
    bind_meter(database.postgres(), address).await;
    database
}

fn registry() -> Value {
    json!({"entities":[{"ei":"sensor.watts","di":"meter"}]})
}

fn states(watts: &str) -> Value {
    json!([{"entity_id":"sensor.watts","state":watts,"attributes":{
        "device_class":"power","unit_of_measurement":"W"
    }}])
}

async fn assert_watts(pool: &PgPool, expected: f64, revision: Uuid) {
    let readings = current_readings(pool, PLACE).await.unwrap();
    assert_eq!(readings.len(), 1);
    let reading = &readings[0];
    assert_eq!(reading.role, "power");
    assert_eq!(reading.unit, "W");
    assert_eq!(reading.value, expected);
    assert_eq!(reading.revision, revision);
}

async fn projection_changes(pool: &PgPool) -> PgListener {
    sqlx::raw_sql(
        "create function fixture_observation_changed() returns trigger language plpgsql as $$
         begin
             perform pg_notify('fixture_observation', '');
             return null;
         end $$;
         create trigger fixture_observation_changed after insert or update
         on place_sensor_observations for each row execute function fixture_observation_changed()",
    )
    .execute(pool)
    .await
    .unwrap();
    let mut listener = PgListener::connect_with(pool).await.unwrap();
    listener.listen("fixture_observation").await.unwrap();
    listener
}

#[tokio::test]
async fn a_provider_disconnect_marks_the_projection_unavailable_until_a_fresh_snapshot() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let connection = manual(&listener);
    let database = shared_source(&connection.url).await;
    let pool = database.postgres();
    let mut changes = projection_changes(pool).await;

    for (state, watts) in [("0", 0.0), ("42", 42.0)] {
        let serve = async {
            let mut subscription = accept_subscription(&listener, true).await;
            snapshot(&listener, registry(), states(state)).await;
            timeout(LIMIT, changes.recv()).await.unwrap().unwrap();
            assert_watts(pool, watts, BINDING).await;
            subscription.close(None).await.unwrap();
        };
        let (result, ()) = timeout(LIMIT, async {
            tokio::join!(
                session(&database.pool, &Places::Shared, &connection, REVISION),
                serve
            )
        })
        .await
        .unwrap();
        assert!(matches!(
            result,
            Err(Error::Provider(crate::ProviderError::Unreachable))
        ));
        assert!(current_readings(pool, PLACE).await.unwrap().is_empty());
        let retained: (Option<f64>, Option<String>) =
            sqlx::query_as("select value, unit from place_sensor_observations where place_id=$1")
                .bind(PLACE)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(retained, (None, None));
        timeout(LIMIT, changes.recv()).await.unwrap().unwrap();
    }
}

#[tokio::test]
async fn a_snapshot_cannot_follow_an_edited_binding_or_a_rotated_credential() {
    let database = shared_source(ADDRESS).await;
    let pool = database.postgres();
    let (source, original) = Source::reset(&database.pool, &Places::Shared, REVISION)
        .await
        .unwrap()
        .unwrap();
    let readings = sample(registry(), states("31")).await;
    let edited = Uuid::from_u128(5);
    sqlx::query("update place_climate_bindings set revision=$1")
        .bind(edited)
        .execute(pool)
        .await
        .unwrap();
    let current = source.publish(&original, &readings).await.unwrap();
    assert!(current != original);
    assert!(current_readings(pool, PLACE).await.unwrap().is_empty());
    let current = source.publish(&current, &readings).await.unwrap();
    assert_watts(pool, 31.0, edited).await;

    sqlx::raw_sql(
        "update home_assistant_connection set revision=gen_random_uuid();
                  delete from place_sensor_observations;",
    )
    .execute(pool)
    .await
    .unwrap();
    assert!(
        source
            .publish(&current, &readings)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(current_readings(pool, PLACE).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_crashed_publisher_leaves_no_current_reading_after_the_freshness_window() {
    let database = shared_source(ADDRESS).await;
    let pool = database.postgres();
    let (source, bindings) = Source::reset(&database.pool, &Places::Shared, REVISION)
        .await
        .unwrap()
        .unwrap();
    let readings = sample(registry(), states("42")).await;
    source.publish(&bindings, &readings).await.unwrap();
    assert_watts(pool, 42.0, BINDING).await;
    sqlx::query(
        "update place_sensor_observations set observed_at=clock_timestamp()-interval '91 seconds'",
    )
    .execute(pool)
    .await
    .unwrap();
    assert!(current_readings(pool, PLACE).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_shared_projection_read_requires_the_binding_address_to_match_host() {
    let database = shared_source(ADDRESS).await;
    let pool = database.postgres();
    let (source, bindings) = Source::reset(&database.pool, &Places::Shared, REVISION)
        .await
        .unwrap()
        .unwrap();
    let readings = sample(registry(), states("42")).await;
    source.publish(&bindings, &readings).await.unwrap();
    assert_watts(pool, 42.0, BINDING).await;

    sqlx::query("update place_climate_bindings set source='http://previous.invalid'")
        .execute(pool)
        .await
        .unwrap();
    assert!(current_readings(pool, PLACE).await.unwrap().is_empty());
}

#[tokio::test]
async fn another_address_does_not_supply_bindings_for_the_active_source_id() {
    let database = shared_database().await;
    let pool = &database.pool;
    configure(pool, ADDRESS).await;
    bind_meter(database.postgres(), "http://previous.invalid").await;
    assert!(
        Source::reset(pool, &Places::Shared, REVISION)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn an_in_flight_snapshot_cannot_publish_to_a_binding_moved_to_another_address() {
    let database = shared_source(ADDRESS).await;
    let pool = database.postgres();
    let (source, bindings) = Source::reset(&database.pool, &Places::Shared, REVISION)
        .await
        .unwrap()
        .unwrap();
    let readings = sample(registry(), states("42")).await;
    sqlx::query("update place_climate_bindings set source='http://previous.invalid'")
        .execute(pool)
        .await
        .unwrap();
    assert!(
        source
            .publish(&bindings, &readings)
            .await
            .unwrap()
            .is_empty()
    );
    let projected: i64 = sqlx::query_scalar("select count(*) from place_sensor_observations")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(projected, 0);
}

#[tokio::test]
async fn a_shared_host_without_the_place_schema_does_not_start_a_subscription() {
    let database = test_support::HostDatabase::start_postgres().await;
    configure(&database.pool, ADDRESS).await;
    let unreachable = crate::store::Connection::manual("not an address".into(), "fixture".into());
    session(&database.pool, &Places::Shared, &unreachable, REVISION)
        .await
        .expect("no provider connection is needed before the owner installs bindings");
}

#[tokio::test]
async fn a_stale_invalidation_does_not_clear_a_new_revisions_reading() {
    let database = shared_source(ADDRESS).await;
    let pool = database.postgres();
    let (source, bindings) = Source::reset(&database.pool, &Places::Shared, REVISION)
        .await
        .unwrap()
        .unwrap();
    let readings = sample(registry(), states("42")).await;
    source.publish(&bindings, &readings).await.unwrap();
    invalidate(&database.pool, &Places::Shared, Uuid::from_u128(80)).await;
    assert_watts(pool, 42.0, BINDING).await;
    invalidate(&database.pool, &Places::Shared, REVISION).await;
    assert!(current_readings(pool, PLACE).await.unwrap().is_empty());
}

#[tokio::test]
async fn an_installed_owner_recovers_after_its_projection_store_returns() {
    let host = test_support::HostDatabase::start().await;
    let pool = &host.pool;
    configure(pool, ADDRESS).await;
    let (owner, places) = Owner::registered();
    {
        let mut state = owner.state.lock().unwrap();
        state.bindings.insert(Binding::fixture_meter());
        state.projection_outage = true;
    }
    assert!(matches!(
        Source::reset(pool, &places, REVISION).await,
        Err(sqlx::Error::PoolClosed)
    ));
    // Monitor-driven invalidation is best-effort. It must also tolerate an
    // unreachable owner without treating its saved assignment as unbound.
    invalidate(pool, &places, REVISION).await;

    owner.state.lock().unwrap().projection_outage = false;
    let (source, bindings) = Source::reset(pool, &places, REVISION)
        .await
        .unwrap()
        .unwrap();
    let readings = sample(registry(), states("17")).await;
    let current = source.publish(&bindings, &readings).await.unwrap();
    assert_eq!(current.len(), 1);
    let actual = serde_json::to_value(&owner.state.lock().unwrap().projection).unwrap();
    assert_eq!(
        actual,
        json!([{
            "place_id": PLACE, "revision": BINDING, "role": "power",
            "entity_id": "sensor.watts", "value": 17.0, "unit": "W"
        }])
    );

    invalidate(pool, &places, REVISION).await;
    assert!(owner.state.lock().unwrap().projection.is_empty());
}

#[tokio::test]
async fn a_snapshot_from_before_rotation_cannot_repopulate_the_separate_projection() {
    let host = test_support::HostDatabase::start().await;
    let pool = &host.pool;
    configure(pool, ADDRESS).await;
    let (owner, places) = Owner::registered();
    owner
        .state
        .lock()
        .unwrap()
        .bindings
        .insert(Binding::fixture_meter());
    let (source, bindings) = Source::reset(pool, &places, REVISION)
        .await
        .unwrap()
        .unwrap();
    let readings = sample(registry(), states("17")).await;
    source.publish(&bindings, &readings).await.unwrap();
    assert_eq!(owner.state.lock().unwrap().projection.len(), 1);

    let replacement = crate::store::Connection::manual(ADDRESS.into(), "rotated-fixture".into());
    crate::store::save(
        pool.begin().await.unwrap(),
        &places,
        None,
        &replacement,
        Some(REVISION),
    )
    .await
    .unwrap();

    assert!(
        source
            .publish(&bindings, &readings)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(owner.state.lock().unwrap().projection.is_empty());
}

#[tokio::test]
async fn the_observation_worker_retries_a_refused_subscription_and_publishes_again() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let connection = manual(&listener);
    let database = shared_source(&connection.url).await;
    let pool = database.postgres();
    let mut changes = projection_changes(pool).await;

    let serve = async {
        let refused = accept_subscription(&listener, false).await;
        assert!(current_readings(pool, PLACE).await.unwrap().is_empty());
        drop(refused);
        let _subscription = accept_subscription(&listener, true).await;
        snapshot(&listener, registry(), states("51")).await;
        changes.recv().await.unwrap();
        assert_watts(pool, 51.0, BINDING).await;
    };
    timeout(std::time::Duration::from_secs(12), async {
        tokio::select! {
            () = run(database.pool.clone(), Places::Shared, connection, REVISION) => panic!("worker stopped"),
            () = serve => (),
        }
    })
    .await
    .expect("subscription retry should publish the recovered measurement");
}

async fn replace_meter(pool: &PgPool, revision: Uuid) {
    sqlx::query("update place_climate_bindings set revision=$1, power='sensor.replacement'")
        .bind(revision)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn snapshots_switch_to_a_reassigned_meter_and_stop_after_it_is_unlinked() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let connection = manual(&listener);
    let database = shared_source(&connection.url).await;
    let pool = database.postgres();
    let (source, previous) = Source::reset(&database.pool, &Places::Shared, REVISION)
        .await
        .unwrap()
        .unwrap();
    let (filter, mut bound) = watch::channel(super::super::storage::entities(&previous));
    let changed = Notify::new();
    let mut changes = projection_changes(pool).await;
    let revision = Uuid::from_u128(6);
    let serve = async {
        replace_meter(pool, revision).await;
        snapshot(&listener, registry(), states("125")).await;
        bound.changed().await.unwrap();
        assert_eq!(
            *bound.borrow(),
            std::collections::HashSet::from(["sensor.replacement".into()])
        );
        assert!(current_readings(pool, PLACE).await.unwrap().is_empty());

        let mut replacement = states("17");
        replacement[0]["entity_id"] = json!("sensor.replacement");
        let registry = json!({"entities":[{"ei":"sensor.replacement","di":"meter"}]});
        snapshot(&listener, registry.clone(), replacement.clone()).await;
        changes.recv().await.unwrap();
        assert_watts(pool, 17.0, revision).await;

        sqlx::query("delete from place_climate_bindings")
            .execute(pool)
            .await
            .unwrap();
        changed.notify_one();
        snapshot(&listener, registry, replacement).await;
    };
    let (result, ()) = timeout(std::time::Duration::from_secs(6), async {
        tokio::join!(
            snapshots(&connection, &source, previous, filter, &changed),
            serve
        )
    })
    .await
    .expect("the snapshot loop should stop when no assignments remain");
    result.unwrap();
    assert!(current_readings(pool, PLACE).await.unwrap().is_empty());
}

#[tokio::test]
async fn the_worker_reopens_a_subscription_when_an_idle_place_gets_a_new_meter() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let connection = manual(&listener);
    let database = shared_source(&connection.url).await;
    let pool = database.postgres();
    let mut changes = projection_changes(pool).await;

    let serve = async {
        let mut original = accept_subscription(&listener, true).await;
        snapshot(&listener, registry(), states("17")).await;
        changes.recv().await.unwrap();
        assert_watts(pool, 17.0, BINDING).await;

        sqlx::query("delete from places where id=$1")
            .bind(PLACE)
            .execute(pool)
            .await
            .unwrap();
        send(&mut original, event(1, "sensor.watts")).await;
        snapshot(&listener, registry(), states("18")).await;
        // The worker releases the old subscription when no assignments remain.
        assert!(matches!(
            original.next().await,
            None | Some(Err(tokio_tungstenite::tungstenite::Error::Protocol(
                tokio_tungstenite::tungstenite::error::ProtocolError::ResetWithoutClosingHandshake
            )))
        ));
        assert!(current_readings(pool, PLACE).await.unwrap().is_empty());

        bind_meter(pool, &connection.url).await;
        let _reopened = accept_subscription(&listener, true).await;
        snapshot(&listener, registry(), states("23")).await;
        changes.recv().await.unwrap();
        assert_watts(pool, 23.0, BINDING).await;
    };
    timeout(std::time::Duration::from_secs(12), async {
        tokio::select! {
            () = run(database.pool.clone(), Places::Shared, connection.clone(), REVISION) => panic!("worker stopped"),
            () = serve => (),
        }
    })
    .await
    .expect("worker should discover newly linked devices after going idle");
}
