//! Climate bindings through the filament API, with a disposable database and no Home Assistant.

use crate::support;

use std::time::Duration;

use filament_service::Database;
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;
use support::Service;
use support::service;
use uuid::Uuid;

mod meters;

const CLIMATE: &str = "/api/filament/place-climate";
const SOURCE: &str = "http://home-assistant.example:8123/workshop";
const LOCAL_SOURCE: &str = "http://127.0.0.1:1";
const OTHER_SOURCE: &str = "https://other-home-assistant.example";
const SOURCE_ID: Uuid = Uuid::from_u128(1);
const OTHER_SOURCE_ID: Uuid = Uuid::from_u128(2);
const RETURN_SOURCE_ID: Uuid = Uuid::from_u128(3);

// Set the values published by the host; its settings tests exercise source rotation.
async fn set_source<'e>(executor: impl sqlx::PgExecutor<'e>, source: &str, source_id: Uuid) {
    sqlx::query(
        "insert into home_assistant_connection (url, source_id, access_token) values ($1, $2, 'fixture-only') \
         on conflict (singleton) do update set url = excluded.url, source_id = excluded.source_id,
             revision = default",
    )
    .bind(source)
    .bind(source_id)
    .execute(executor)
    .await
    .expect("save the workshop's Home Assistant address");
}

async fn connected_service() -> Service {
    connected_service_on(support::OwnerDatabase::fresh().await).await
}

async fn connected_service_on(database: support::OwnerDatabase) -> Service {
    let service = support::service_on(database).await;
    set_source(&service.host_pool, SOURCE, SOURCE_ID).await;
    service
}

async fn place(service: &Service, kind: &str) -> String {
    let (status, body) = service
        .post(
            "/api/filament/places",
            json!({ "kind": kind, "name": format!("Test {kind}") }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    body["code"].as_str().expect("code").to_string()
}

fn device() -> Value {
    json!({
        "device_id": "device-1",
        "device_name": "Workshop hygrometer",
        "source": SOURCE,
        "source_id": SOURCE_ID,
        "entities": { "humidity": "sensor.workshop_humidity", "temperature": "sensor.workshop_temperature" }
    })
}

async fn put(service: &Service, id: &str, body: Value) -> (u16, Value) {
    service
        .send(Method::PUT, &format!("{CLIMATE}/{id}"), Some(body))
        .await
}

async fn detach(service: &Service, id: &str, binding: &Value) -> (u16, Value) {
    let revision = binding["revision"].as_str().expect("binding revision");
    service
        .send(
            Method::DELETE,
            &format!("{CLIMATE}/{id}?revision={revision}"),
            None,
        )
        .await
}

#[tokio::test]
async fn standalone_only_allows_a_local_admin_to_change_bindings() {
    let (service, member) = support::local::with_member().await;
    let shelf = place(&service, "shelf").await;
    let mut sensor = device();
    sensor["source"] = json!("supervisor");
    assert_eq!(put(&service, &shelf, sensor.clone()).await.0, 422);
    sensor["source"] = json!(LOCAL_SOURCE);
    assert_stale_source(put(&service, &shelf, sensor.clone()).await);
    set_source(&service.host_pool, LOCAL_SOURCE, SOURCE_ID).await;
    let (status, saved) = put(&service, &shelf, sensor.clone()).await;
    assert_eq!(status, 200, "{saved}");
    let revision = saved["revision"].as_str().unwrap();
    let url = service.url(&format!("{CLIMATE}/{shelf}?revision={revision}"));
    for client in [member.client(0), support::workshop_client("admin")] {
        for edit in [client.put(&url).json(&sensor), client.delete(&url)] {
            assert_eq!(edit.send().await.unwrap().status(), 403);
        }
        let response = client.get(service.url(CLIMATE)).send().await.unwrap();
        let body = response.json::<Value>().await.unwrap();
        let binding = &body["bindings"][0];
        assert_eq!(binding["entities"], sensor["entities"]);
        for key in ["device_id", "device_name", "source"] {
            assert_eq!(binding[key], "");
        }
    }
    assert_eq!(service.get(CLIMATE).await, json!({"bindings": [saved]}));
    assert_eq!(detach(&service, &shelf, &saved).await.0, 204);
}

#[tokio::test]
async fn standalone_withholds_active_bindings_until_the_host_can_prove_the_current_source() {
    let (service, member) = support::local::with_member().await;
    let shelf = place(&service, "shelf").await;
    set_source(&service.host_pool, LOCAL_SOURCE, SOURCE_ID).await;
    let mut sensor = device();
    sensor["source"] = json!(LOCAL_SOURCE);
    let (status, saved) = put(&service, &shelf, sensor).await;
    assert_eq!(status, 200);

    sqlx::query("alter table home_assistant_connection rename to offline_source")
        .execute(&service.host_pool)
        .await
        .expect("make Host lookup unavailable");
    let client = member.client(0);
    let read = || client.get(service.url(CLIMATE)).send();
    let response = read().await.expect("request a member's bindings");
    assert_eq!(response.status(), 503);
    let response: Value = response.json().await.expect("source error");
    assert_eq!(response["code"], "home_assistant_source_unavailable");

    // Admins can still see bindings in order to unlink them during an outage.
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [saved] }));

    sqlx::query("alter table offline_source rename to home_assistant_connection")
        .execute(&service.host_pool)
        .await
        .expect("restore the Host lookup");
    let response = read().await.expect("request after recovery");
    assert_eq!(response.status(), 200);
    let current: Value = response.json().await.expect("recovered bindings");
    assert_eq!(current["bindings"][0]["revision"], saved["revision"]);
}

#[tokio::test]
async fn a_local_edit_or_unlink_cannot_outlive_the_admin_passkey() -> sqlx::Result<()> {
    for method in [Method::PUT, Method::DELETE] {
        let service = support::standalone().await;
        let shelf = place(&service, "shelf").await;
        let mut sensor = device();
        sensor["source"] = json!(LOCAL_SOURCE);
        set_source(&service.host_pool, LOCAL_SOURCE, SOURCE_ID).await;
        let (status, saved) = put(&service, &shelf, sensor.clone()).await;
        assert_eq!(status, 200, "{saved}");
        let revision = saved["revision"].as_str().unwrap();
        let url = format!("{CLIMATE}/{shelf}?revision={revision}");
        // Admission still sees the passkey, but a verified write must wait for this delete.
        let mut revoke = service.host_pool.begin().await?;
        let blocker: i32 = sqlx::query_scalar(
            "delete from passkeys where profile_id in
             (select id from profiles where workshop_role = 'admin') returning pg_backend_pid()",
        )
        .fetch_one(&mut *revoke)
        .await?;
        let body = (method == Method::PUT).then_some(sensor);
        let request = service.send(method, &url, body);
        tokio::pin!(request);
        tokio::select! {
            response = &mut request => panic!("did not wait for revocation: {response:?}"),
            _ = wait_until_blocked_by(&service.host_pool, blocker) => (),
        }
        revoke.commit().await?;
        assert_eq!(request.await.0, 403);
        let current = service.get(CLIMATE).await;
        assert_eq!(current["bindings"][0]["revision"], revision);
    }
    Ok(())
}

#[tokio::test]
async fn monitoring_links_readings_without_exposing_device_configuration() {
    let service = connected_service().await;
    let shelf = place(&service, "shelf").await;
    assert_eq!(put(&service, &shelf, device()).await.0, 200);
    let response = support::workshop_client("guest")
        .get(service.url(CLIMATE))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let binding = &response["bindings"][0];
    assert_eq!(binding["source_id"], json!(SOURCE_ID));
    assert_eq!(binding["entities"], device()["entities"]);
    for field in ["source", "device_id", "device_name"] {
        assert_eq!(binding[field], "");
    }
}

#[tokio::test]
async fn updates_to_the_same_device_replace_both_entity_slots() {
    let service = connected_service().await;
    let shelf = place(&service, "shelf").await;
    assert_eq!(
        service.send(Method::GET, CLIMATE, None).await,
        (200, json!({ "bindings": [] }))
    );
    let (status, saved) = put(&service, &shelf, device()).await;
    assert_eq!(status, 200, "{saved}");
    let revision = saved["revision"].as_str().expect("binding revision");
    assert_eq!(
        saved,
        json!({
            "place": shelf,
            "revision": revision,
            "device_id": "device-1",
            "device_name": "Workshop hygrometer",
            "source": SOURCE,
            "source_id": SOURCE_ID,
            "entities": { "humidity": "sensor.workshop_humidity", "temperature": "sensor.workshop_temperature" }
        })
    );
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [saved] }));

    let (status, saved) = put(
        &service,
        &shelf,
        json!({
            "device_id": "device-1",
            "device_name": "Shelf thermometer",
            "source": SOURCE,
            "source_id": SOURCE_ID,
            "entities": { "temperature": "sensor.shelf_temperature" }
        }),
    )
    .await;
    assert_eq!(status, 200, "{saved}");
    let revision = saved["revision"].as_str().expect("binding revision");
    let expected = json!({
        "place": shelf,
        "revision": revision,
        "device_id": "device-1",
        "device_name": "Shelf thermometer",
        "source": SOURCE,
        "source_id": SOURCE_ID,
        "entities": { "temperature": "sensor.shelf_temperature" }
    });
    assert_eq!(saved, expected);
    assert_eq!(
        service.get(CLIMATE).await,
        json!({ "bindings": [expected] })
    );
}

#[tokio::test]
async fn guarded_climate_edit_only_updates_the_matching_binding_revision() {
    let service = connected_service().await;
    let shelf = place(&service, "shelf").await;
    let (status, original) = put(&service, &shelf, device()).await;
    assert_eq!(status, 200, "{original}");
    let revision = original["revision"].as_str().unwrap();
    let url = format!("{CLIMATE}/{shelf}?revision={revision}");
    let mut other = device();
    other["device_id"] = json!("different-device");
    assert_eq!(service.send(Method::PUT, &url, Some(other)).await.0, 409);

    let mut changed = device();
    changed["entities"] = json!({"temperature": "sensor.shelf_temperature"});
    let save = || service.send(Method::PUT, &url, Some(changed.clone()));
    let (first, second) = tokio::join!(save(), save());
    let (saved, stale) = if first.0 == 200 {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(saved.0, 200, "{saved:?}");
    assert_eq!(stale.0, 409, "{stale:?}");
    let saved = saved.1;
    assert_ne!(saved["revision"], original["revision"]);
    assert_eq!(saved["entities"], changed["entities"]);
    assert_eq!(service.get(CLIMATE).await, json!({"bindings": [saved]}));
    assert_eq!(detach(&service, &shelf, &saved).await.0, 204);
    assert_eq!(save().await.0, 409);
    assert_eq!(service.get(CLIMATE).await, json!({"bindings": []}));
}

#[tokio::test]
async fn competing_devices_cannot_both_bind_the_same_roles_at_one_place() {
    let service = connected_service().await;
    let cabinet = place(&service, "cabinet").await;
    let mut other = device();
    other["device_id"] = json!("device-2");
    other["entities"] = json!({"temperature":"sensor.other_temperature"});
    let (first, second) = tokio::join!(
        put(&service, &cabinet, device()),
        put(&service, &cabinet, other),
    );
    let (saved, refused) = if first.0 == 200 {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(saved.0, 200, "a device must win: {saved:?}");
    assert_eq!(
        refused.0, 409,
        "the other device must be refused: {refused:?}"
    );

    let mut other_source = device();
    other_source["device_id"] = saved.1["device_id"].clone();
    other_source["source"] = json!(OTHER_SOURCE);
    other_source["source_id"] = json!(OTHER_SOURCE_ID);
    set_source(&service.host_pool, OTHER_SOURCE, OTHER_SOURCE_ID).await;
    let (status, body) = put(&service, &cabinet, other_source.clone()).await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["code"], Value::Null, "{body}");
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [saved.1] }));

    for _ in 0..2 {
        assert_eq!(
            detach(&service, &cabinet, &saved.1).await,
            (204, Value::Null)
        );
    }
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [] }));
    let (status, saved) = put(&service, &cabinet, other_source).await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["source"], OTHER_SOURCE);
}

fn assert_stale_source(response: (u16, Value)) {
    assert_eq!(
        response,
        (
            409,
            json!({
                "error": "The Home Assistant connection changed. Choose a device again.",
                "code": "home_assistant_source_changed"
            })
        )
    );
}

#[tokio::test]
async fn a_switch_preserves_existing_bindings_but_refuses_old_source_saves() {
    let service = connected_service().await;
    let shelf = place(&service, "shelf").await;
    let cabinet = place(&service, "cabinet").await;
    let (status, saved) = put(&service, &shelf, device()).await;
    assert_eq!(status, 200, "{saved}");

    set_source(&service.host_pool, OTHER_SOURCE, OTHER_SOURCE_ID).await;
    assert_stale_source(put(&service, &shelf, device()).await);
    assert_stale_source(put(&service, &cabinet, device()).await);
    let mut wrong_address = device();
    wrong_address["source_id"] = json!(OTHER_SOURCE_ID);
    assert_stale_source(put(&service, &cabinet, wrong_address).await);
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [saved] }));
    let guest = support::workshop_client("guest").get(service.url(CLIMATE));
    let body: Value = guest.send().await.unwrap().json().await.unwrap();
    assert_eq!(body, json!({ "bindings": [] }));
}

#[tokio::test]
async fn returning_to_an_address_requires_removing_and_relinking_its_old_binding() {
    let service = connected_service().await;
    let shelf = place(&service, "shelf").await;
    let (status, old) = put(&service, &shelf, device()).await;
    assert_eq!(status, 200, "{old}");

    set_source(&service.host_pool, OTHER_SOURCE, OTHER_SOURCE_ID).await;
    set_source(&service.host_pool, SOURCE, RETURN_SOURCE_ID).await;
    assert_stale_source(put(&service, &shelf, device()).await);

    // Fresh discovery can report an identical URL and device ID from a different HA.
    let mut fresh = device();
    fresh["source_id"] = json!(RETURN_SOURCE_ID);
    let (status, body) = put(&service, &shelf, fresh.clone()).await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["code"], Value::Null, "{body}");
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [old] }));

    assert_eq!(detach(&service, &shelf, &old).await, (204, Value::Null));
    let (status, saved) = put(&service, &shelf, fresh).await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["source_id"], json!(RETURN_SOURCE_ID));
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [saved] }));
}

#[tokio::test]
async fn an_unconfigured_workshop_cannot_bind_a_sensor() {
    let service = service().await;
    let shelf = place(&service, "shelf").await;
    assert_stale_source(put(&service, &shelf, device()).await);
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [] }));
}

#[tokio::test]
async fn a_binding_waits_for_an_in_flight_connection_switch() {
    let service = connected_service().await;
    let shelf = place(&service, "shelf").await;
    let mut switch = service
        .host_pool
        .begin()
        .await
        .expect("connection transaction");
    let switch_pid: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *switch)
        .await
        .expect("connection pid");
    set_source(&mut *switch, OTHER_SOURCE, OTHER_SOURCE_ID).await;

    let save = put(&service, &shelf, device());
    tokio::pin!(save);
    tokio::select! {
        response = &mut save => panic!("binding finished before the switch committed: {response:?}"),
        _ = wait_until_blocked_by(&service.host_pool, switch_pid) => (),
    }
    switch.commit().await.expect("commit connection switch");
    assert_stale_source(save.await);
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [] }));
}

#[tokio::test]
async fn postgres_connection_switch_waits_for_a_binding_row_lock_to_be_released() {
    // The test observes an existing binding's row lock via pg_blocking_pids.
    // SQLite serializes owner writes with its database-wide writer lock instead.
    let database = support::OwnerDatabase::fresh().await;
    let Database::Postgres(pool) = &database.pool else {
        eprintln!("Postgres-only: observing a binding row-lock wait with pg_blocking_pids");
        return;
    };
    let pool = pool.clone();
    let service = connected_service_on(database).await;
    let shelf = place(&service, "shelf").await;
    assert_eq!(put(&service, &shelf, device()).await.0, 200);

    // Delay the upsert after it has checked the source.
    let mut hold_binding = pool.begin().await.expect("binding transaction");
    let blocker: i32 = sqlx::query_scalar(
        "select pg_backend_pid() from place_climate_bindings \
         where place_id = (select id from places where code = $1) for update",
    )
    .bind(&shelf)
    .fetch_one(&mut *hold_binding)
    .await
    .expect("lock existing binding");

    let save = put(&service, &shelf, device());
    tokio::pin!(save);
    tokio::select! {
        response = &mut save => panic!("save finished despite locked binding: {response:?}"),
        _ = wait_until_blocked_by(&pool, blocker) => (),
    }
    let mut source_tx = service
        .host_pool
        .begin()
        .await
        .expect("connection transaction");
    let switch_pid: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *source_tx)
        .await
        .expect("connection pid");
    let switch = async {
        set_source(&mut *source_tx, OTHER_SOURCE, OTHER_SOURCE_ID).await;
        source_tx.commit().await.expect("commit connection switch");
    };
    tokio::pin!(switch);
    tokio::select! {
        () = &mut switch => panic!("switch finished before the binding committed"),
        _ = wait_until_blocked(&service.host_pool, switch_pid) => (),
    }

    hold_binding.commit().await.expect("release binding lock");
    let ((status, saved), ()) = tokio::join!(save, switch);
    assert_eq!(status, 200, "{saved}");
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [saved] }));
}

async fn wait_until_blocked_by(pool: &PgPool, blocker: i32) -> i32 {
    // Wait for Postgres to observe the lock wait, not for an assumed request duration.
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let blocked: Option<i32> = sqlx::query_scalar(
                "select pid from pg_stat_activity \
                 where datname = current_database() and wait_event_type = 'Lock' \
                 and $1 = any(pg_blocking_pids(pid))",
            )
            .bind(blocker)
            .fetch_optional(pool)
            .await
            .expect("inspect lock wait");
            if let Some(pid) = blocked {
                return pid;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("transactions should serialize")
}

async fn wait_until_blocked(pool: &PgPool, waiter: i32) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let blocked: bool = sqlx::query_scalar("select cardinality(pg_blocking_pids($1)) > 0")
                .bind(waiter)
                .fetch_one(pool)
                .await
                .expect("inspect source lock wait");
            if blocked {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("source change waits for the binding's source hold");
}

#[tokio::test]
async fn stale_climate_confirmation_cannot_remove_edited_readings() {
    let service = connected_service().await;
    let shelf = place(&service, "shelf").await;
    let (status, old) = put(&service, &shelf, device()).await;
    assert_eq!(status, 200, "{old}");
    let mut changed = device();
    changed["entities"] = json!({ "temperature": "sensor.shelf_temperature" });
    let (status, edited) = put(&service, &shelf, changed).await;
    assert_eq!(status, 200, "{edited}");

    assert_eq!(detach(&service, &shelf, &old).await.0, 409);
    assert_ne!(old["revision"], edited["revision"]);
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [edited] }));
}

#[tokio::test]
async fn stale_climate_confirmation_cannot_remove_an_identical_relink() {
    let service = connected_service().await;
    let shelf = place(&service, "shelf").await;
    let (status, old) = put(&service, &shelf, device()).await;
    assert_eq!(status, 200, "{old}");
    assert_eq!(detach(&service, &shelf, &old).await, (204, Value::Null));
    let (status, current) = put(&service, &shelf, device()).await;
    assert_eq!(status, 200, "{current}");

    assert_eq!(detach(&service, &shelf, &old).await.0, 409);
    assert_ne!(old["revision"], current["revision"]);
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [current] }));
    for _ in 0..2 {
        assert_eq!(detach(&service, &shelf, &current).await, (204, Value::Null));
    }
}

#[tokio::test]
async fn climate_detach_requires_a_valid_revision() {
    let service = connected_service().await;
    let shelf = place(&service, "shelf").await;
    let (status, current) = put(&service, &shelf, device()).await;
    assert_eq!(status, 200, "{current}");
    for query in ["", "?revision=not-a-revision"] {
        let target = format!("{CLIMATE}/{shelf}{query}");
        assert_eq!(service.send(Method::DELETE, &target, None).await.0, 400);
        assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [current] }));
    }
}

#[tokio::test]
async fn deleting_a_place_removes_only_its_binding() {
    let service = connected_service().await;
    let shelf = place(&service, "shelf").await;
    let cabinet = place(&service, "cabinet").await;
    let first = put(&service, &shelf, device()).await;
    let other = put(&service, &cabinet, device()).await;
    assert_eq!(first.0, 200, "{first:?}");
    assert_eq!(other.0, 200, "{other:?}");
    assert_eq!(
        service
            .send(
                Method::DELETE,
                &format!("/api/filament/places/{shelf}"),
                None
            )
            .await
            .0,
        204
    );
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [other.1] }));
}

#[tokio::test]
async fn a_missing_place_and_used_up_cannot_bind_sensors() {
    let service = connected_service().await;
    assert_eq!(put(&service, "OOO", device()).await.0, 404);
    let used: String = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar(
            "insert into places (id, code, kind, name) values ($1, 'UZD', 'used', 'Used up') \
             returning code",
        )
        .bind(Uuid::new_v4()),
        fetch_one
    )
    .expect("used up");
    assert_eq!(put(&service, &used, device()).await.0, 422);
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [] }));
}

#[tokio::test]
async fn an_ams_and_an_external_holder_can_each_bind_external_climate() {
    let service = connected_service().await;
    let printer = Uuid::new_v4();
    let ams = Uuid::new_v4();
    sqlx::query("insert into printers (id, name) values ($1, 'Workshop printer')")
        .bind(printer)
        .execute(&service.machines_pool)
        .await
        .unwrap();
    let ams: String = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar(
            "insert into places (id, code, kind, name, printer_id, unit_id, position_count) \
             values ($1, 'AMS', 'ams', 'AMS A', $2, 0, 4) returning code",
        )
        .bind(ams)
        .bind(printer),
        fetch_one
    )
    .unwrap();
    // The service's own sync may add the printer's external holder first.
    let holder: String = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar(
            "insert into places (id, code, kind, name, printer_id, holder, label) \
             values ($1, 'EXT', 'external', 'External', $2, 'external', 'External') \
             on conflict (printer_id, holder) where kind = 'external' \
             do update set label = excluded.label returning code",
        )
        .bind(Uuid::new_v4())
        .bind(printer),
        fetch_one
    )
    .unwrap();
    for code in [ams, holder] {
        let (status, binding) = put(&service, &code, device()).await;
        assert_eq!(status, 200, "{binding}");
        assert_eq!(binding["place"], code);
        assert!(binding.get("place_id").is_none(), "{binding}");
    }
}

#[tokio::test]
async fn only_device_metadata_with_valid_sensor_ids_is_stored() {
    let service = connected_service().await;
    let shelf = place(&service, "shelf").await;
    for (field, invalid) in [
        ("device_id", json!("")),
        ("device_id", json!("device\0")),
        ("device_name", json!(" \t")),
        ("device_name", json!("Sensor\0")),
        ("entities", json!({})),
        ("entities", json!({ "humidity": "binary_sensor.humid" })),
        ("entities", json!({ "temperature": "sensor." })),
        (
            "entities",
            json!({ "temperature": "sensor.temperature", "humidity": "sensor.bad.id" }),
        ),
        ("source", json!("not a URL")),
        ("source", json!("supervisor")),
        ("source", json!("ftp://home-assistant.example")),
        ("source", json!("https://user@home-assistant.example")),
        (
            "source",
            json!("https://home-assistant.example/?token=example"),
        ),
        ("source", json!("https://home-assistant.example/#example")),
        ("source", json!("https://HOME-ASSISTANT.example/")),
        ("source_id", json!(null)),
        ("source_id", json!("not a UUID")),
        ("token", json!("not part of this form")),
    ] {
        let mut body = device();
        body[field] = invalid;
        let (status, error) = put(&service, &shelf, body).await;
        assert_eq!(status, 422, "{field}: {error}");
        assert!(error["error"].is_string(), "{error}");
    }
    let mut missing_source_id = device();
    missing_source_id
        .as_object_mut()
        .unwrap()
        .remove("source_id");
    assert_eq!(put(&service, &shelf, missing_source_id).await.0, 422);
    assert_eq!(service.get(CLIMATE).await, json!({ "bindings": [] }));
}
