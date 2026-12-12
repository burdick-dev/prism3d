//! Join Home Assistant's device registry with the entities and states a user can read.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub(super) struct RegisteredDevice {
    id: String,
    name: Option<String>,
    name_by_user: Option<String>,
    area_id: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct RegisteredArea {
    area_id: String,
    name: String,
}

#[derive(Deserialize)]
pub(super) struct Entities {
    entities: Vec<RegisteredEntity>,
}

#[derive(Deserialize)]
struct RegisteredEntity {
    ei: String,
    di: Option<String>,
    en: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct State {
    entity_id: String,
    state: String,
    attributes: Attributes,
}

#[derive(Deserialize)]
struct Attributes {
    friendly_name: Option<String>,
    device_class: Option<String>,
    state_class: Option<String>,
    unit_of_measurement: Option<String>,
}

pub(super) struct Registry {
    pub devices: Vec<RegisteredDevice>,
    pub areas: Vec<RegisteredArea>,
    pub entities: Entities,
    pub states: Vec<State>,
}

#[derive(Serialize)]
pub(super) struct Device {
    pub id: String,
    pub name: String,
    area: Option<String>,
    entities: Vec<Entity>,
}

impl Device {
    pub fn supports(&self, id: &str, kind: Kind) -> bool {
        self.entities
            .iter()
            .any(|entity| entity.id == id && entity.kind == kind)
    }
}

#[derive(Serialize)]
pub(super) struct Entity {
    pub id: String,
    name: String,
    pub kind: Kind,
    state: String,
    unit: Option<String>,
}

impl Entity {
    pub fn reading(&self) -> Reading {
        let state = self.state.trim();
        let valid = match self.kind {
            Kind::PlugState => matches!(state, "on" | "off"),
            _ => state.parse::<f64>().is_ok_and(f64::is_finite),
        };
        if !valid {
            return Reading::unavailable();
        }
        Reading {
            state: state.to_owned(),
            unit: self.unit.clone(),
        }
    }
}

#[derive(Serialize)]
pub(super) struct Reading {
    state: String,
    unit: Option<String>,
}

impl Reading {
    pub fn unavailable() -> Self {
        Self {
            state: "unavailable".to_owned(),
            unit: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    PlugState,
    Power,
    Energy,
    Humidity,
    Temperature,
}

#[derive(Default)]
pub(super) struct DeviceReadings(HashMap<String, (String, Entity)>);

impl DeviceReadings {
    pub fn reading(&self, device_id: &str, entity_id: &str, kind: Kind) -> Reading {
        self.0
            .get(entity_id)
            .filter(|(current_device, entity)| current_device == device_id && entity.kind == kind)
            .map_or_else(Reading::unavailable, |(_, entity)| entity.reading())
    }

    pub fn has_known_plug_state(&self, device_id: &str, entity_id: &str) -> bool {
        matches!(
            self.reading(device_id, entity_id, Kind::PlugState)
                .state
                .as_str(),
            "on" | "off"
        )
    }
}

impl Entities {
    pub fn owns_entity(&self, device_id: &str, entity_id: &str) -> bool {
        let mut matches = self.entities.iter().filter(|entry| entry.ei == entity_id);
        matches
            .next()
            .is_some_and(|entry| entry.di.as_deref() == Some(device_id))
            && matches.next().is_none()
    }

    pub fn into_device_readings(self, states: Vec<State>) -> DeviceReadings {
        DeviceReadings(
            self.with_states(states)
                .map(|(device_id, entity)| (entity.id.clone(), (device_id, entity)))
                .collect(),
        )
    }

    fn with_states(self, states: Vec<State>) -> impl Iterator<Item = (String, Entity)> {
        let mut states: HashMap<_, _> = states
            .into_iter()
            .map(|state| (state.entity_id.clone(), state))
            .collect();
        self.entities.into_iter().filter_map(move |entry| {
            let device_id = entry.di?;
            let entity = states.remove(&entry.ei)?.into_entity(entry.en)?;
            Some((device_id, entity))
        })
    }
}

impl Registry {
    pub fn into_devices(self) -> Vec<Device> {
        let areas: HashMap<_, _> = self
            .areas
            .into_iter()
            .map(|a| (a.area_id, a.name))
            .collect();
        let mut grouped: HashMap<String, Vec<Entity>> = HashMap::new();
        for (device_id, entity) in self.entities.with_states(self.states) {
            grouped.entry(device_id).or_default().push(entity);
        }
        let mut devices: Vec<_> = self
            .devices
            .into_iter()
            .filter_map(|device| {
                let mut entities = grouped.remove(&device.id)?;
                entities.sort_unstable_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
                Some(Device {
                    name: nonblank(device.name_by_user)
                        .or_else(|| nonblank(device.name))
                        .unwrap_or_else(|| entities[0].name.clone()),
                    area: device.area_id.and_then(|id| areas.get(&id).cloned()),
                    id: device.id,
                    entities,
                })
            })
            .collect();
        devices.sort_unstable_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        devices
    }
}

impl State {
    pub fn into_entity(self, label: Option<String>) -> Option<Entity> {
        let (domain, _) = self.entity_id.split_once('.')?;
        let kind = match (
            domain,
            self.attributes.device_class.as_deref(),
            self.attributes.state_class.as_deref(),
        ) {
            ("switch", _, _) => Kind::PlugState,
            ("sensor", Some("power"), _) => Kind::Power,
            ("sensor", Some("energy"), Some("total" | "total_increasing")) => Kind::Energy,
            ("sensor", Some("humidity"), _) => Kind::Humidity,
            ("sensor", Some("temperature"), _) => Kind::Temperature,
            _ => return None,
        };
        Some(Entity {
            name: nonblank(label)
                .or_else(|| nonblank(self.attributes.friendly_name))
                .unwrap_or_else(|| self.entity_id.clone()),
            id: self.entity_id,
            kind,
            state: self.state,
            unit: self.attributes.unit_of_measurement,
        })
    }
}

fn nonblank(value: Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}
