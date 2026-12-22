use super::*;

fn sample(kind: Kind, value: &str, unit: &str) -> Option<(f64, String)> {
    let entity = Entity {
        id: "sensor.test".into(),
        name: "Test".into(),
        kind,
        state: value.into(),
        unit: Some(unit.into()),
    };
    let readings = DeviceReadings(HashMap::from([(
        entity.id.clone(),
        ("device".into(), entity),
    )]));
    assert_eq!(readings.measurement("another", "sensor.test", kind), None);
    readings.measurement("device", "sensor.test", kind)
}

#[test]
fn meters_use_distinct_dimensions_and_normalize_units_without_inventing_zero() {
    for (kind, state, unit, value, expected) in [
        (Kind::Power, "0", "W", 0.0, "W"),
        (Kind::Power, "0.25", "kW", 250.0, "W"),
        (Kind::Power, "50", "mW", 0.05, "W"),
        (Kind::Energy, "900", "Wh", 0.9, "kWh"),
        (Kind::Energy, "7", "kWh", 7.0, "kWh"),
        (Kind::Energy, "2", "MWh", 2000.0, "kWh"),
        (Kind::Humidity, "42", "%", 42.0, "%"),
        (Kind::Temperature, "-2", "°C", -2.0, "°C"),
    ] {
        assert_eq!(sample(kind, state, unit), Some((value, expected.into())));
    }
    for (kind, state, unit) in [
        (Kind::Power, "1", "kWh"),
        (Kind::Energy, "1", "W"),
        (Kind::Power, "unavailable", "W"),
        (Kind::Energy, "NaN", "kWh"),
        (Kind::Power, "1e308", "kW"),
        (Kind::Humidity, "101", "%"),
        (Kind::Temperature, "18", "%"),
    ] {
        assert_eq!(sample(kind, state, unit), None);
    }
}

#[test]
fn a_sensor_with_ambiguous_registry_ownership_cannot_supply_a_reading() {
    let registry: Entities = serde_json::from_value(serde_json::json!({"entities":[
        {"ei":"sensor.test","di":"left"},{"ei":"sensor.test","di":"right"}
    ]}))
    .unwrap();
    let state = serde_json::from_value(serde_json::json!({
        "entity_id":"sensor.test","state":"45","attributes":{"device_class":"power","unit_of_measurement":"W"}
    })).unwrap();
    assert!(registry.into_device_readings(vec![state]).0.is_empty());
}
