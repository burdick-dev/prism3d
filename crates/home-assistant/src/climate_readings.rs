//! The same read-only snapshot for every host. Neither the connection nor
//! the Home Assistant device registry is delegated to a viewer.

use std::collections::{BTreeMap, HashSet};

use axum::Router;
use axum::extract::{Json, State};
use axum::routing::post;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::devices::{DeviceReadings, Kind, Reading};
use super::{client, store};
use crate::Sensors;
use crate::error::{ApiError, ApiResult, internal};
use crate::observations::storage::Binding;

const MAX_ENTITIES: usize = 200;

pub(crate) fn routes() -> Router<Sensors> {
    Router::new().route("/api/home-assistant/climate/readings", post(readings))
}

#[derive(Deserialize)]
struct Request {
    entities: Vec<String>,
}

#[derive(Serialize)]
struct Snapshot {
    source: String,
    source_id: Uuid,
    readings: BTreeMap<String, ClimateReading>,
}

#[derive(Serialize)]
struct ClimateReading {
    kind: Kind,
    #[serde(flatten)]
    reading: Reading,
}

fn bound_readings<'a>(
    bindings: impl Iterator<Item = &'a Binding>,
    states: &DeviceReadings,
    requested: &HashSet<String>,
) -> BTreeMap<String, ClimateReading> {
    let mut readings = BTreeMap::new();
    for binding in bindings {
        for (kind, id) in binding.sensors() {
            if requested.contains(id)
                && let Some((value, unit)) = states.measurement(&binding.device_id, id, kind)
            {
                readings.insert(
                    id.to_owned(),
                    ClimateReading {
                        kind,
                        reading: Reading::measured(value, unit),
                    },
                );
            }
        }
    }
    readings
}

/// Home Assistant did not give its readings. Which failure it was goes to the log.
fn unavailable(error: client::Error) -> ApiError {
    tracing::warn!(reason = error.reason(), "climate readings were not read");
    ApiError::Unavailable("Home Assistant climate readings are unavailable.")
}

async fn current_bindings(
    app: &Sensors,
    saved: &store::SavedConnection,
    #[cfg(test)] tx: &mut sqlx::PgConnection,
) -> sqlx::Result<HashSet<Binding>> {
    match &app.places {
        crate::place_sensors::Places::Absent => Ok(HashSet::new()),
        #[cfg(test)]
        crate::place_sensors::Places::Shared => {
            crate::observations::storage::shared_bindings(
                tx,
                saved.source_id.into(),
                &saved.credentials.url,
            )
            .await
        }
        crate::place_sensors::Places::Separate { sensors, .. } => {
            sensors
                .bindings(saved.source_id.into(), &saved.credentials.url)
                .await
        }
    }
}

async fn readings(
    State(app): State<Sensors>,
    axum::Extension(access): axum::Extension<crate::permissions::Access>,
    Json(request): Json<Request>,
) -> ApiResult<Json<Snapshot>> {
    if !(1..=MAX_ENTITIES).contains(&request.entities.len()) {
        return Err(ApiError::Refused(
            "Request between 1 and 200 climate entities.",
        ));
    }
    let saved = app.connection().await?;
    let admin = access.allows(crate::permissions::Action::Administer);
    let requested: HashSet<_> = request.entities.into_iter().collect();
    let bound = app
        .places
        .bindings(
            #[cfg(test)]
            &app.pool,
            saved.source_id.into(),
            &saved.credentials.url,
        )
        .await
        .map_err(internal("read place sensors"))?;
    let linked: HashSet<_> = bound
        .iter()
        .flat_map(Binding::sensors)
        .map(|(_, id)| id)
        .collect();
    if !admin && requested.iter().any(|id| !linked.contains(id.as_str())) {
        return Err(ApiError::Status(axum::http::StatusCode::FORBIDDEN));
    }
    let states = client::device_readings(&saved.credentials)
        .await
        .map_err(unavailable)?;
    let mut tx = app
        .pool
        .begin()
        .await
        .map_err(internal("hold sensor source"))?;
    if store::current_source(&mut *tx, saved.revision)
        .await
        .map_err(internal("verify sensor source"))?
        != Some(saved.source_id)
    {
        return Err(ApiError::Conflict("The Home Assistant connection changed."));
    }
    let current = current_bindings(
        &app,
        &saved,
        #[cfg(test)]
        &mut tx,
    )
    .await
    .map_err(internal("verify place sensors"))?;
    let unchanged = bound.iter().filter(|binding| current.contains(*binding));
    let mut readings = bound_readings(unchanged, &states, &requested);
    // Keep the existing Admin climate preview. A stale binding never
    // falls through to the unbound preview, even after removal during I/O.
    if admin {
        readings.extend(
            requested
                .into_iter()
                .filter(|id| !linked.contains(id.as_str()))
                .filter_map(|id| {
                    let (kind, reading) = states.climate_preview(&id)?;
                    Some((id, ClimateReading { kind, reading }))
                }),
        );
    }
    tx.commit()
        .await
        .map_err(internal("release sensor source"))?;
    Ok(Json(Snapshot {
        source: if admin {
            saved.credentials.url
        } else {
            String::new()
        },
        source_id: saved.source_id,
        readings,
    }))
}
