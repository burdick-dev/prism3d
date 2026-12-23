//! Place sensors. Each device supplies one or more roles at a place. Only dryers accept meters.

mod projection;
mod source;
mod store;

use axum::Extension;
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
use crate::Mode;
use crate::access::Admin;

pub use projection::Sensors;
pub use source::Sources;
pub(crate) use source::{MeterScope, MeterSource};

pub(crate) fn routes(sources: Sources) -> Router<AppState> {
    Router::new()
        .route("/api/filament/place-climate", get(list))
        .route(
            "/api/filament/place-climate/{place}",
            put(save)
                .delete(remove)
                .layer(axum::middleware::from_fn(crate::access::administration)),
        )
        .layer(Extension(sources))
}

#[derive(Serialize)]
struct Bindings {
    bindings: Vec<Binding>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Binding {
    /// Answers name the place by its code, not its database id.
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
    #[serde(skip_serializing_if = "Option::is_none")]
    power: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    energy: Option<String>,
}

async fn list(
    State(state): State<AppState>,
    Extension(sources): Extension<Sources>,
    headers: axum::http::HeaderMap,
) -> Result<Json<Bindings>, Failure> {
    let admin = crate::access::admin(&headers);
    let held;
    let visibility = if admin {
        store::Visibility::All
    } else if sources.separate() {
        held = sources.meter_source().await?;
        let MeterSource::Held { source, .. } = &held else {
            return Ok(Json(Bindings { bindings: vec![] }));
        };
        store::Visibility::Release(*source)
    } else {
        let Some(source) = sources.current().await? else {
            return Ok(Json(Bindings { bindings: vec![] }));
        };
        store::Visibility::Shared(source)
    };
    let mut bindings = store::list(&state.pool, visibility).await?;
    if !admin {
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
    Extension(sources): Extension<Sources>,
    admin: Admin,
    Path(place): Path<String>,
    Query(edit): Query<Edit>,
    form: Result<Json<Device>, JsonRejection>,
) -> Result<Json<Binding>, Failure> {
    let Json(device) = form?;
    device.validate(state.mode)?;
    let separate = sources.separate();
    let save = persist(admin, state.mode, place, device, edit.revision, sources);
    if separate {
        // A cancelled HTTP request must not drop the Host hold while
        // Postgres is still committing the owner's assignment.
        tokio::spawn(save)
            .await
            .map_err(|error| sqlx::Error::Io(std::io::Error::other(error)))?
    } else {
        save.await
    }
}

async fn persist(
    admin: Admin,
    mode: Mode,
    place: String,
    device: Device,
    expected_revision: Option<Uuid>,
    sources: Sources,
) -> Result<Json<Binding>, Failure> {
    let (mut tx, source) = admin
        .begin_after(sources.hold_selection(device.source_id, &device.source))
        .await?;
    let place_id = crate::places::known(&mut *tx, &place).await?;
    let binding = Binding {
        place_id,
        place: crate::places::normal(&place),
        revision: Uuid::new_v4(),
        device,
    };
    let fence = if source.is_some() {
        store::SourceFence::Held
    } else {
        store::SourceFence::Shared
    };
    store::save(&mut tx, mode, &binding, expected_revision, fence).await?;
    place_changed(&mut tx, &binding.place).await?;
    admin.commit(tx).await?;
    Ok(Json(binding))
}

#[derive(Deserialize)]
struct Removal {
    revision: Uuid,
}

async fn remove(
    admin: Admin,
    Path(place): Path<String>,
    Query(removal): Query<Removal>,
) -> Result<StatusCode, Failure> {
    let mut tx = admin.begin().await?;
    let place_id = crate::places::known(&mut *tx, &place).await?;
    if !store::remove(&mut tx, place_id, removal.revision).await? {
        return Err(Failure::Conflict(
            "This sensor binding changed. Review it before removing it.".into(),
        ));
    }
    place_changed(&mut tx, &crate::places::normal(&place)).await?;
    admin.commit(tx).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Postgres delivers this existing browser notice only if the binding commits.
async fn place_changed(tx: &mut sqlx::PgConnection, code: &str) -> Result<(), sqlx::Error> {
    sqlx::query("select pg_notify($1, $2)")
        .bind(crate::changes::CHANNEL)
        .bind(format!("places:{code}"))
        .execute(tx)
        .await?;
    Ok(())
}

impl Device {
    fn validate(&self, mode: Mode) -> Result<(), Failure> {
        let valid_text = |value: &str| !value.trim().is_empty() && !value.contains('\0');
        if !valid_text(&self.device_id) || !valid_text(&self.device_name) {
            return Err(Failure::Refused(
                "A sensor needs a valid device ID and name.".into(),
            ));
        }
        if !valid_source(mode, &self.source) {
            return Err(Failure::Refused(
                "Use the Home Assistant source returned by device discovery.".into(),
            ));
        }
        let ids = self.entities.ids();
        if ids.is_empty() || ids.iter().any(|id| !sensor_id(id)) {
            return Err(Failure::Refused(
                "Choose at least one entity, and use only valid sensor entity IDs.".into(),
            ));
        }
        if ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id)) {
            return Err(Failure::Refused(
                "Choose a different sensor for each reading.".into(),
            ));
        }
        Ok(())
    }
}

impl Entities {
    fn ids(&self) -> Vec<&str> {
        [&self.humidity, &self.temperature, &self.power, &self.energy]
            .into_iter()
            .filter_map(|id| id.as_deref())
            .collect()
    }

    fn validate_place(&self, mode: Mode, kind: &str) -> Result<(), Failure> {
        if kind == "dryer" {
            return Ok(());
        }
        if self.power.is_some() || self.energy.is_some() {
            return Err(Failure::Refused(
                "Only a dryer can use a power or energy meter.".into(),
            ));
        }
        if matches!(kind, "shelf" | "cabinet")
            || (mode.has_printers() && matches!(kind, "ams" | "external"))
        {
            return Ok(());
        }
        Err(Failure::Refused("This place cannot have a sensor.".into()))
    }
}

fn valid_source(mode: Mode, value: &str) -> bool {
    if mode == Mode::HomeAssistant {
        return value == "supervisor";
    }
    // Keep the host's canonical identifier verbatim so readers can compare it exactly.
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

#[cfg(test)]
mod tests {
    use super::{Mode, valid_source};

    #[test]
    fn only_the_app_uses_the_supervisor_identity_instead_of_an_address() {
        for mode in [Mode::HomeAssistant, Mode::Standalone, Mode::Bundled] {
            let app = mode == Mode::HomeAssistant;
            assert_eq!(valid_source(mode, "supervisor"), app);
            assert_eq!(valid_source(mode, "https://ha.example"), !app);
        }
    }
}
