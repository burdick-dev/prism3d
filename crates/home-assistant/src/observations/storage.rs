//! Publish only the intersection of the bindings before and after the provider
//! read. Never hold a connection or binding lock across Home Assistant I/O.

use std::collections::HashSet;

#[cfg(test)]
use prism3d_contracts::host::configuration_v1::SourceId;
use prism3d_host_db::Pool;
use serde::Serialize;
#[cfg(test)]
use sqlx::types::Json;
use uuid::Uuid;

use crate::devices::{DeviceReadings, Kind};
use crate::place_sensors::Places;
use crate::store;

/// The exact assignment to check before using a provider measurement.
#[cfg_attr(test, derive(Clone))]
#[derive(Eq, Hash, PartialEq, sqlx::FromRow)]
pub struct Binding {
    place_id: Uuid,
    revision: Uuid,
    pub(crate) device_id: String,
    humidity: Option<String>,
    temperature: Option<String>,
    power: Option<String>,
    energy: Option<String>,
}

impl Binding {
    #[cfg(test)]
    pub(crate) fn fixture_meter() -> Self {
        let (place_id, revision) = (super::tests::PLACE, super::tests::BINDING);
        Self {
            place_id,
            revision,
            device_id: "meter".to_owned(),
            humidity: None,
            temperature: None,
            power: Some("sensor.watts".to_owned()),
            energy: None,
        }
    }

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
    ) -> impl Iterator<Item = Observation> {
        self.sensors().map(|(role, entity_id)| {
            let (value, unit) = readings
                .measurement(&self.device_id, entity_id, role)
                .unzip();
            Observation {
                place_id: self.place_id,
                revision: self.revision,
                role,
                entity_id: entity_id.to_owned(),
                value,
                unit,
            }
        })
    }
}

/// A measurement (or explicit unavailability) for one observed binding revision.
#[derive(Serialize)]
pub struct Observation {
    place_id: Uuid,
    revision: Uuid,
    role: Kind,
    entity_id: String,
    value: Option<f64>,
    unit: Option<String>,
}

/// Place assignments scoped to one Host source.
pub type Bindings = HashSet<Binding>;

#[cfg(test)]
pub(crate) async fn shared_bindings(
    db: &mut sqlx::PgConnection,
    source: SourceId,
    address: &str,
) -> sqlx::Result<Bindings> {
    // Older shared releases may not have places or the meter migration yet.
    if !sqlx::query_scalar::<_, bool>("select to_regclass('place_climate_bindings') is not null")
        .fetch_one(&mut *db)
        .await?
    {
        return Ok(Bindings::new());
    }
    sqlx::query_as(
        "select place_id, device_id, revision, humidity, temperature,
                to_jsonb(b)->>'power' as power, to_jsonb(b)->>'energy' as energy
         from place_climate_bindings b where source_id=$1 and source=$2",
    )
    .bind(Uuid::from(source))
    .bind(address)
    .fetch_all(db)
    .await
    .map(|rows| rows.into_iter().collect())
}

pub(super) fn entities(bindings: &Bindings) -> HashSet<String> {
    bindings
        .iter()
        .flat_map(Binding::sensors)
        .map(|(_, id)| id.to_owned())
        .collect()
}

#[cfg(test)]
fn observations(
    previous: &Bindings,
    current: &Bindings,
    readings: &DeviceReadings,
) -> Vec<Observation> {
    current
        .intersection(previous)
        .flat_map(|binding| binding.observations(readings))
        .collect()
}

pub(super) struct Source<'a> {
    pool: &'a Pool,
    places: &'a Places,
    revision: Uuid,
    source_id: Uuid,
    address: String,
}

impl<'a> Source<'a> {
    /// At startup and on disconnect, remove any available values before
    /// (re)connecting. A cancelled snapshot may already be committing; taking
    /// conflicting locks here lets the UPDATE see even its first INSERT.
    pub(super) async fn reset(
        pool: &'a Pool,
        places: &'a Places,
        revision: Uuid,
    ) -> sqlx::Result<Option<(Self, Bindings)>> {
        let mut tx = pool.begin().await?;
        let Some((source_id, address)) = store::current_selection(&mut tx, revision).await? else {
            return Ok(None);
        };
        let bindings = match places {
            Places::Absent => return Ok(None),
            #[cfg(test)]
            Places::Shared => {
                shared_reset(store::shared_transaction(&mut tx), source_id, &address).await?
            }
            Places::Separate { sensors, .. } => sensors.reset(source_id.into(), &address).await?,
        };
        tx.commit().await?;
        if bindings.is_empty() {
            return Ok(None);
        }
        let source = Self {
            pool,
            places,
            revision,
            source_id,
            address,
        };
        Ok(Some((source, bindings)))
    }

    pub(super) async fn publish(
        &self,
        previous: &Bindings,
        readings: &DeviceReadings,
    ) -> sqlx::Result<Bindings> {
        let mut tx = self.pool.begin().await?;
        if store::current_source(&mut tx, self.revision).await? != Some(self.source_id) {
            return Ok(Bindings::new());
        }
        let current = match self.places {
            Places::Absent => return Ok(Bindings::new()),
            #[cfg(test)]
            Places::Shared => {
                shared_publish(
                    store::shared_transaction(&mut tx),
                    self.source_id,
                    &self.address,
                    previous,
                    readings,
                )
                .await?
            }
            Places::Separate { sensors, .. } => {
                let pending = previous
                    .iter()
                    .flat_map(|row| row.observations(readings))
                    .collect();
                sensors
                    .publish(self.source_id.into(), &self.address, pending)
                    .await?
            }
        };
        tx.commit().await?;
        Ok(current)
    }
}

#[cfg(test)]
async fn shared_reset(
    db: &mut sqlx::PgConnection,
    source: Uuid,
    address: &str,
) -> sqlx::Result<Bindings> {
    // The legacy printer Host can start before the shared Filament schema is installed.
    let installed: bool = sqlx::query_scalar(
        "select to_regclass('place_climate_bindings') is not null
            and to_regclass('place_sensor_observations') is not null",
    )
    .fetch_one(&mut *db)
    .await?;
    if !installed {
        return Ok(Bindings::new());
    }
    let rows = sqlx::query_as(
        "select place_id, revision, device_id, humidity, temperature, power, energy
         from place_climate_bindings where source_id = $1 and source = $2 for no key update",
    )
    .bind(source)
    .bind(address)
    .fetch_all(&mut *db)
    .await?;
    if !rows.is_empty() {
        sqlx::query(
            "update place_sensor_observations
             set value = null, unit = null, observed_at = clock_timestamp()
             where source_id = $1 and value is not null",
        )
        .bind(source)
        .execute(db)
        .await?;
    }
    Ok(rows.into_iter().collect())
}

#[cfg(test)]
async fn shared_publish(
    db: &mut sqlx::PgConnection,
    source: Uuid,
    address: &str,
    previous: &Bindings,
    readings: &DeviceReadings,
) -> sqlx::Result<Bindings> {
    let rows = sqlx::query_as(
        "select place_id, revision, device_id, humidity, temperature, power, energy
         from place_climate_bindings where source_id = $1 and source = $2 for share",
    )
    .bind(source)
    .bind(address)
    .fetch_all(&mut *db)
    .await?;
    let current = rows.into_iter().collect();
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
    .bind(source)
    .execute(db)
    .await?;
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observations::tests::sample;
    use serde_json::json;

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

    #[tokio::test]
    async fn preserves_zero_and_rejects_changed_owners_unbound_entities_and_in_flight_edits() {
        let registry = json!({"entities":[
            {"ei":"sensor.watts","di":"meter"},
            {"ei":"sensor.total","di":"other"},
            {"ei":"sensor.spare","di":"meter"}
        ]});
        let states = json!([
            {"entity_id":"sensor.watts","state":"0","attributes":{
                "device_class":"power","unit_of_measurement":"W"}},
            {"entity_id":"sensor.total","state":"2","attributes":{
                "device_class":"energy","state_class":"total","unit_of_measurement":"kWh"}},
            {"entity_id":"sensor.spare","state":"5","attributes":{
                "device_class":"power","unit_of_measurement":"W"}}
        ]);
        let readings = sample(registry, states).await;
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
