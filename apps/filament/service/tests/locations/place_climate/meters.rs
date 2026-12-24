use super::*;

fn meter() -> Value {
    let mut body = device();
    body["device_id"] = json!("device-2");
    body["device_name"] = json!("Dryer meter");
    body["entities"] = json!({"power":"sensor.watts", "energy":"sensor.kwh"});
    body
}

#[tokio::test]
async fn dryer_accepts_four_independent_roles_but_no_double_claims() {
    let service = connected_service().await;
    let dryer = place(&service, "dryer").await;
    let mut all = meter();
    all["entities"]["temperature"] = json!("sensor.temp");
    all["entities"]["humidity"] = json!("sensor.rh");
    let (status, saved) = put(&service, &dryer, all.clone()).await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(saved["entities"], all["entities"]);
    for role in ["temperature", "humidity", "power", "energy"] {
        let mut other = device();
        other["entities"] = json!({role: "sensor.other"});
        let (status, body) = put(&service, &dryer, other).await;
        assert_eq!(status, 409, "{role}: {body}");
    }
    assert_eq!(service.get(CLIMATE).await, json!({"bindings":[saved]}));
    assert_eq!(detach(&service, &dryer, &saved).await.0, 204);
    for (role, id) in all["entities"].as_object().unwrap() {
        let mut single = device();
        single["device_id"] = json!(format!("device-{role}"));
        single["entities"] = json!({role: id});
        let (status, saved) = put(&service, &dryer, single.clone()).await;
        assert_eq!(status, 200, "{saved}");
        assert_eq!(saved["entities"], single["entities"]);
    }
    let response = support::workshop_client("member")
        .get(service.url(CLIMATE))
        .send()
        .await
        .unwrap();
    let body: Value = response.json().await.unwrap();
    let bindings = body["bindings"].as_array().unwrap();
    assert_eq!(bindings.len(), 4);
    let mut reported = serde_json::Map::new();
    for binding in bindings {
        let entities = binding["entities"].as_object().unwrap();
        assert_eq!(entities.len(), 1);
        reported.extend(entities.clone());
        for key in ["device_id", "device_name", "source"] {
            assert_eq!(binding[key], "");
        }
    }
    assert_eq!(Value::Object(reported), all["entities"]);
}

#[tokio::test]
async fn meters_are_read_only_sensors_for_dryers() {
    let service = connected_service().await;
    for kind in ["shelf", "cabinet"] {
        let place = place(&service, kind).await;
        for role in ["power", "energy"] {
            let mut body = device();
            body["entities"][role] = json!("sensor.meter");
            assert_eq!(put(&service, &place, body).await.0, 422);
        }
    }
    let dryer = place(&service, "dryer").await;
    for entities in [
        json!({"power":"switch.dryer"}),
        json!({"energy":"sensor.bad.id"}),
        json!({"power":"sensor.watts", "switch":"switch.dryer"}),
        json!({"power":"sensor.watts", "energy":"sensor.watts"}),
    ] {
        let mut body = meter();
        body["entities"] = entities;
        assert_eq!(put(&service, &dryer, body).await.0, 422);
    }
    assert_eq!(service.get(CLIMATE).await, json!({"bindings":[]}));
    assert_eq!(put(&service, &dryer, meter()).await.0, 200);
    let mut other = device();
    other["entities"] = json!({"temperature":"sensor.watts"});
    assert_eq!(put(&service, &dryer, other).await.0, 409);
}

async fn observations(service: &Service) -> Vec<String> {
    crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select role from place_sensor_observations order by role"),
        fetch_all
    )
    .unwrap()
}

#[tokio::test]
async fn edits_and_removal_clear_only_the_affected_observations() {
    let service = connected_service().await;
    let dryer = place(&service, "dryer").await;
    let (climate, power) = tokio::join!(
        put(&service, &dryer, device()),
        put(&service, &dryer, meter()),
    );
    assert_eq!(climate.0, 200, "{climate:?}");
    assert_eq!(power.0, 200, "{power:?}");
    let (climate, power) = (climate.1, power.1);
    let published = crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "with roles(role) as (values ('humidity'), ('temperature'), ('power'), ('energy')),
             bound as (
                 select place_id, revision, role, source_id,
                        case role when 'humidity' then humidity when 'temperature' then temperature
                                  when 'power' then power when 'energy' then energy end as entity_id
                 from place_climate_bindings cross join roles
             )
             insert into place_sensor_observations (place_id, revision, role, entity_id, source_id)
             select place_id, revision, role, entity_id, source_id
             from bound where entity_id is not null",
        ),
        execute
    )
    .unwrap();
    assert_eq!(published, 4);
    let revision = power["revision"].as_str().unwrap();
    let edit = format!("{dryer}?revision={revision}");
    let mut changed = meter();
    changed["entities"] = json!({"power":"sensor.new_watts", "humidity":"sensor.other"});
    assert_eq!(put(&service, &edit, changed.clone()).await.0, 409);
    assert_eq!(
        observations(&service).await,
        ["energy", "humidity", "power", "temperature"]
    );
    changed["entities"] = json!({"power":"sensor.new_watts"});
    let (status, edited) = put(&service, &edit, changed.clone()).await;
    assert_eq!(status, 200, "{edited}");
    assert_eq!(edited["entities"], changed["entities"]);
    assert_eq!(observations(&service).await, ["humidity", "temperature"]);
    assert_eq!(detach(&service, &dryer, &power).await.0, 409);
    assert_eq!(detach(&service, &dryer, &climate).await.0, 204);
    assert!(observations(&service).await.is_empty());
    assert_eq!(service.get(CLIMATE).await, json!({"bindings":[edited]}));
}
