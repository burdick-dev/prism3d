//! Place climate bindings (#8). The printer service owns the Home Assistant connection;
//! `source` and `source_id` identify the saved source, but filament never contacts it.

mod store;

use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::routing::get;
use axum::routing::put;
use serde::Deserialize;
use serde::Serialize;
use url::Url;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/place-climate", get(list))
        .route(
            "/api/filament/place-climate/{place}",
            put(save)
                .delete(remove)
                .layer(axum::middleware::from_fn(crate::access::administration)),
        )
}

#[derive(Serialize)]
struct Bindings {
    bindings: Vec<Binding>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Binding {
    /// The place's id, which the bindings table keys on; answers name it by `place`, its code.
    #[serde(skip)]
    place_id: Uuid,
    place: String,
    revision: Uuid,
    #[serde(flatten)]
    #[sqlx(flatten)]
    device: Device,
}

#[derive(Deserialize, Serialize, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
struct Device {
    device_id: String,
    device_name: String,
    source: String,
    source_id: Uuid,
    #[sqlx(flatten)]
    entities: Entities,
}

#[derive(Deserialize, Serialize, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
struct Entities {
    #[serde(skip_serializing_if = "Option::is_none")]
    humidity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<String>,
}

async fn list(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> Result<Json<Bindings>, Failure> {
    let mut bindings = store::list(&state.pool).await?;
    if !crate::access::admin(&headers) {
        for binding in &mut bindings {
            // Readers correlate readings by source generation, not the
            // address or Home Assistant device configuration.
            binding.device.source.clear();
            binding.device.device_id.clear();
            binding.device.device_name.clear();
        }
    }
    Ok(Json(Bindings { bindings }))
}

#[derive(Deserialize)]
struct Edit {
    revision: Option<Uuid>,
}

async fn save(
    State(state): State<AppState>,
    Path(place): Path<String>,
    Query(edit): Query<Edit>,
    form: Result<Json<Device>, JsonRejection>,
) -> Result<Json<Binding>, Failure> {
    let Json(device) = form?;
    device.validate()?;
    let place_id = crate::places::known(&state.pool, &place).await?;
    let binding = Binding {
        place_id,
        place: crate::places::normal(&place),
        revision: Uuid::new_v4(),
        device,
    };
    store::save(&state.pool, &binding, edit.revision).await?;
    Ok(Json(binding))
}

#[derive(Deserialize)]
struct Removal {
    revision: Uuid,
}

async fn remove(
    State(state): State<AppState>,
    Path(place): Path<String>,
    Query(removal): Query<Removal>,
) -> Result<StatusCode, Failure> {
    let place_id = crate::places::known(&state.pool, &place).await?;
    if !store::remove(&state.pool, place_id, removal.revision).await? {
        return Err(Failure::Conflict(
            "This sensor binding changed. Review it before removing it.".into(),
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}

impl Device {
    fn validate(&self) -> Result<(), Failure> {
        let valid_text = |value: &str| !value.trim().is_empty() && !value.contains('\0');
        if !valid_text(&self.device_id) || !valid_text(&self.device_name) {
            return Err(Failure::Refused(
                "A climate sensor needs a valid device ID and name.".into(),
            ));
        }
        if !valid_source(&self.source) {
            return Err(Failure::Refused(
                "Use the Home Assistant address returned by the connected workshop.".into(),
            ));
        }
        let entities = [
            self.entities.humidity.as_deref(),
            self.entities.temperature.as_deref(),
        ];
        if entities.iter().all(Option::is_none) || !entities.into_iter().flatten().all(sensor_id) {
            return Err(Failure::Refused(
                "Choose at least one entity, and use only valid sensor entity IDs.".into(),
            ));
        }
        Ok(())
    }
}

fn valid_source(value: &str) -> bool {
    // Keep the printer service's canonical identifier verbatim so readers can compare it exactly.
    Url::parse(value).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.as_str().trim_end_matches('/') == value
    })
}

fn sensor_id(value: &str) -> bool {
    value.strip_prefix("sensor.").is_some_and(|id| {
        !id.is_empty()
            && id
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    })
}
