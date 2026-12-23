//! Publish only the intersection of the bindings before and after the provider
//! read. Never hold a connection or binding lock across Home Assistant I/O.

use std::collections::HashSet;

use serde::Serialize;
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

use crate::devices::{DeviceReadings, Kind};
use crate::store;

#[derive(Eq, Hash, PartialEq, sqlx::FromRow)]
pub(crate) struct Binding {
    place_id: Uuid,
    revision: Uuid,
    pub(crate) device_id: String,
    humidity: Option<String>,
    temperature: Option<String>,
    power: Option<String>,
    energy: Option<String>,
}

impl Binding {
    pub(crate) fn sensors(&self) -> impl Iterator<Item = (Kind, &str)> {
        [
            (Kind::Humidity, &self.humidity),
            (Kind::Temperature, &self.temperature),
            (Kind::Power, &self.power),
            (Kind::Energy, &self.energy),
        ]
        .into_iter()
        .filter_map(|(kind, entity)| Some((kind, entity.as_deref()?)))
    }

    fn observations<'a>(
        &'a self,
        readings: &'a DeviceReadings,
    ) -> impl Iterator<Item = Observation<'a>> {
        self.sensors().map(|(role, entity_id)| {
            let (value, unit) = readings
                .measurement(&self.device_id, entity_id, role)
                .unzip();
            Observation {
                place_id: self.place_id,
                revision: self.revision,
                role,
                entity_id,
                value,
                unit,
            }
        })
    }
}

#[derive(Serialize)]
struct Observation<'a> {
    place_id: Uuid,
    revision: Uuid,
    role: Kind,
    entity_id: &'a str,
    value: Option<f64>,
    unit: Option<String>,
}

pub(super) type Bindings = HashSet<Binding>;

pub(super) fn entities(bindings: &Bindings) -> HashSet<String> {
    bindings
        .iter()
        .flat_map(Binding::sensors)
        .map(|(_, id)| id.to_owned())
        .collect()
}

fn observations<'a>(
    previous: &'a Bindings,
    current: &'a Bindings,
    readings: &'a DeviceReadings,
) -> Vec<Observation<'a>> {
    current
        .intersection(previous)
        .flat_map(|binding| binding.observations(readings))
        .collect()
}

pub(super) struct Source<'a> {
    pool: &'a PgPool,
    revision: Uuid,
    source_id: Uuid,
}

impl<'a> Source<'a> {
    /// At startup and on disconnect, remove any available values before
    /// (re)connecting. A cancelled snapshot may already be committing; taking
    /// conflicting locks here lets the UPDATE see even its first INSERT.
    pub(super) async fn reset(
        pool: &'a PgPool,
        revision: Uuid,
    ) -> sqlx::Result<Option<(Self, Bindings)>> {
        // The printer host may start first, or run without Filament entirely.
        let installed: bool = sqlx::query_scalar(
            "select to_regclass('place_climate_bindings') is not null
                and to_regclass('place_sensor_observations') is not null",
        )
        .fetch_one(pool)
        .await?;
        if !installed {
            return Ok(None);
        }
        let mut tx = pool.begin().await?;
        let Some(source_id) = store::current_source(&mut *tx, revision).await? else {
            return Ok(None);
        };
        let rows = sqlx::query_as(
            "select place_id, revision, device_id, humidity, temperature, power, energy
             from place_climate_bindings where source_id = $1 for no key update",
        )
        .bind(source_id)
        .fetch_all(&mut *tx)
        .await?;
        if rows.is_empty() {
            return Ok(None);
        }
        sqlx::query(
            "update place_sensor_observations
             set value = null, unit = null, observed_at = clock_timestamp()
             where source_id = $1 and value is not null",
        )
        .bind(source_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        let source = Self {
            pool,
            revision,
            source_id,
        };
        Ok(Some((source, rows.into_iter().collect())))
    }

    pub(super) async fn publish(
        &self,
        previous: &Bindings,
        readings: &DeviceReadings,
    ) -> sqlx::Result<Bindings> {
        let mut tx = self.pool.begin().await?;
        if store::current_source(&mut *tx, self.revision).await? != Some(self.source_id) {
            return Ok(Bindings::new());
        }
        let rows = sqlx::query_as(
            "select place_id, revision, device_id, humidity, temperature, power, energy
             from place_climate_bindings where source_id = $1 for share",
        )
        .bind(self.source_id)
        .fetch_all(&mut *tx)
        .await?;
        let current: Bindings = rows.into_iter().collect();
        sqlx::query(
            "insert into place_sensor_observations
                (place_id, revision, role, entity_id, value, unit, source_id)
             select o.*, $2 from jsonb_to_recordset($1) as o(
                 place_id uuid, revision uuid, role text, entity_id text, value float8, unit text)
             on conflict (place_id, role) do update set
                revision = excluded.revision, entity_id = excluded.entity_id,
                value = excluded.value, unit = excluded.unit, source_id = excluded.source_id,
                observed_at = excluded.observed_at",
        )
        .bind(Json(observations(previous, &current, readings)))
        .bind(self.source_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::Entities;
    use serde_json::{from_value, json};

    fn binding(revision: Uuid) -> Binding {
        Binding {
            place_id: Uuid::nil(),
            revision,
            device_id: "meter".to_owned(),
            humidity: None,
            temperature: None,
            power: Some("sensor.watts".to_owned()),
            energy: Some("sensor.total".to_owned()),
        }
    }

    #[test]
    fn preserves_zero_and_rejects_changed_owners_unbound_entities_and_in_flight_edits() {
        let registry: Entities = from_value(json!({"entities":[
            {"ei":"sensor.watts","di":"meter"},
            {"ei":"sensor.total","di":"other"},
            {"ei":"sensor.spare","di":"meter"}
        ]}))
        .unwrap();
        let states = from_value(json!([
            {"entity_id":"sensor.watts","state":"0","attributes":{
                "device_class":"power","unit_of_measurement":"W"}},
            {"entity_id":"sensor.total","state":"2","attributes":{
                "device_class":"energy","state_class":"total","unit_of_measurement":"kWh"}},
            {"entity_id":"sensor.spare","state":"5","attributes":{
                "device_class":"power","unit_of_measurement":"W"}}
        ]))
        .unwrap();
        let readings = registry.into_device_readings(states);
        let original = Bindings::from([binding(Uuid::new_v4())]);
        assert_eq!(
            entities(&original),
            HashSet::from(["sensor.watts".to_owned(), "sensor.total".to_owned()])
        );
        let rows = observations(&original, &original, &readings);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].entity_id, "sensor.watts");
        assert_eq!(rows[0].value, Some(0.0));
        assert_eq!(rows[0].unit.as_deref(), Some("W"));
        assert_eq!(rows[1].entity_id, "sensor.total");
        assert_eq!(rows[1].value, None);
        assert_eq!(rows[1].unit, None);
        let edited = Bindings::from([binding(Uuid::new_v4())]);
        assert!(observations(&original, &edited, &readings).is_empty());
    }
}
