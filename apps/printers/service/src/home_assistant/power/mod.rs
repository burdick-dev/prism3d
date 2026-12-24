//! Bind Home Assistant power entities to printers, read them, and manually switch a bound plug.

mod control;
mod store;

use axum::Router;
use axum::extract::{Json, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post, put};
use prism3d_contracts::host::configuration_v1::SourceError;
use prism3d_home_assistant_protocol::client;
use prism3d_home_assistant_protocol::devices::{Device, Kind, Reading};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{PowerCheck, PowerHoldError};
use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};

pub use store::power_source_bindings;

const NO_SOURCE: ApiError = ApiError::Conflict("Connect Home Assistant before choosing a device.");
const SOURCE_CHANGED: ApiError = ApiError::CodedConflict {
    code: "home_assistant_source_changed",
    reason: "The Home Assistant connection changed. Choose a device again.",
};
const BINDING_CHANGED: ApiError = ApiError::CodedConflict {
    code: "home_assistant_power_binding_changed",
    reason: "This power binding or Home Assistant connection changed. Refresh before trying again.",
};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/settings/home-assistant/power", get(bindings))
        .route(
            "/api/settings/home-assistant/power/{printer_id}",
            put(bind).delete(detach),
        )
        .route("/api/home-assistant/power/readings", get(readings))
        .route(
            "/api/home-assistant/power/{printer_id}/switch",
            post(control::switch),
        )
}

#[derive(sqlx::FromRow, Serialize)]
struct Binding {
    printer_id: Uuid,
    revision: Uuid,
    device_id: String,
    device_name: String,
    #[sqlx(flatten)]
    entities: Slots<String>,
}

#[derive(Deserialize, Serialize, sqlx::FromRow)]
struct Slots<T> {
    #[serde(skip_serializing_if = "Option::is_none")]
    plug_state: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    power: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    energy: Option<T>,
}

impl<T> Slots<T> {
    fn map<U>(&self, mut f: impl FnMut(&T, Kind) -> U) -> Slots<U> {
        Slots {
            plug_state: self.plug_state.as_ref().map(|v| f(v, Kind::PlugState)),
            power: self.power.as_ref().map(|v| f(v, Kind::Power)),
            energy: self.energy.as_ref().map(|v| f(v, Kind::Energy)),
        }
    }
}

impl Slots<String> {
    fn validate(&self, device: &Device) -> ApiResult<()> {
        let matched = self.map(|id, kind| device.supports(id, kind));
        let roles = [matched.plug_state, matched.power, matched.energy];
        if roles.iter().all(Option::is_none) {
            return Err(ApiError::Refused("Choose at least one power entity."));
        }
        if roles.contains(&Some(false)) {
            return Err(ApiError::Refused(
                "Each power entity must belong to the selected device and match its role.",
            ));
        }
        Ok(())
    }
}

#[derive(Serialize)]
struct Bindings {
    bindings: Vec<Binding>,
}

async fn bindings(State(app): State<AppState>) -> ApiResult<Json<Bindings>> {
    let bindings = store::list(&app.pool)
        .await
        .map_err(internal("list printer power bindings"))?;
    Ok(Json(Bindings { bindings }))
}

#[derive(Deserialize)]
struct Assignment {
    source: String,
    device_id: String,
    entities: Slots<String>,
}

#[derive(Deserialize)]
struct Edit {
    revision: Option<Uuid>,
}

async fn bind(
    State(app): State<AppState>,
    Path(printer_id): Path<Uuid>,
    Query(edit): Query<Edit>,
    headers: HeaderMap,
    Json(assignment): Json<Assignment>,
) -> ApiResult<Json<Binding>> {
    // The picker still supplies the canonical address. Discover afresh on the
    // exact saved version and fence that version, not the browser's address.
    let source = app
        .power_provider
        .load()
        .await
        .map_err(internal("read Home Assistant connection"))?
        .ok_or(NO_SOURCE)?;
    if assignment.source != source.url {
        return Err(SOURCE_CHANGED);
    }
    let device = client::discover(&source)
        .await
        .map_err(connection_error)?
        .into_iter()
        .find(|device| device.id == assignment.device_id)
        .ok_or(ApiError::Refused("Choose a device from Home Assistant."))?;
    assignment.entities.validate(&device)?;

    let binding = Binding {
        printer_id,
        revision: Uuid::new_v4(),
        device_id: device.id,
        device_name: device.name,
        entities: assignment.entities,
    };
    // Host authorization and source evidence share a fence, taken before
    // Machines. Host examines committed bindings under its source lock.
    let hold = source
        .connection
        .hold(&headers, PowerCheck::SourceVersion)
        .await
        .map_err(|error| hold_error(error, "verify power binding access"))?;
    let tx = store::stage(&app.pool, source.version.source, &binding, edit.revision)
        .await
        .map_err(binding_error)?;
    // Once COMMIT can be on the wire, a disconnected client must not drop
    // the Host fence before Machines finishes committing the binding.
    tokio::spawn(async move {
        let result = tx.commit().await;
        drop(hold);
        result
    })
    .await
    .map_err(internal("finish printer power binding"))?
    .map_err(internal("commit printer power binding"))?;
    Ok(Json(binding))
}

fn hold_error(error: PowerHoldError, access: &'static str) -> ApiError {
    match error {
        PowerHoldError::Forbidden => ApiError::Status(StatusCode::FORBIDDEN),
        PowerHoldError::Authority(error) => internal(access)(error),
        PowerHoldError::Source(error) => source_error(error),
        PowerHoldError::CredentialsChanged => BINDING_CHANGED,
        PowerHoldError::Credentials(error) => {
            internal("verify current Home Assistant credentials")(error)
        }
    }
}

fn source_error(error: SourceError) -> ApiError {
    match error {
        SourceError::Changed => SOURCE_CHANGED,
        SourceError::Forbidden | SourceError::Unavailable => {
            tracing::warn!(%error, "could not verify Home Assistant source for printer power");
            ApiError::Unavailable(
                "Could not verify the current Home Assistant connection. Try again.",
            )
        }
    }
}

fn connection_error(error: client::Error) -> ApiError {
    match error {
        client::Error::Rejected => ApiError::Refused(error.reason()),
        client::Error::RefusedUpgrade
        | client::Error::Unreachable
        | client::Error::HeartbeatTimedOut
        | client::Error::UnexpectedReply => ApiError::Unavailable(error.reason()),
    }
}

fn binding_error(error: store::SaveError) -> ApiError {
    match error {
        store::SaveError::PrinterMissing => ApiError::Status(StatusCode::NOT_FOUND),
        store::SaveError::DeviceConflict => ApiError::Conflict(
            "Remove this printer's power binding before choosing another device.",
        ),
        store::SaveError::BindingChanged => ApiError::Conflict(
            "This sensor binding changed. Open it again to review the current assignments.",
        ),
        store::SaveError::Database(error) => {
            ApiError::internal("save printer power binding", error)
        }
    }
}

#[derive(Deserialize)]
struct Removal {
    revision: Uuid,
}

async fn detach(
    State(app): State<AppState>,
    Path(printer_id): Path<Uuid>,
    Query(removal): Query<Removal>,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    let (mut tx, _authority) = app.admin_write(&headers).await?;
    let gone = store::detach(&mut tx, printer_id, removal.revision)
        .await
        .map_err(internal("remove printer power binding"))?;
    if !gone {
        return Err(ApiError::Conflict(
            "This sensor binding changed. Review it before removing it.",
        ));
    }
    tx.commit()
        .await
        .map_err(internal("commit power binding removal"))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct Readings {
    readings: Vec<PrinterReading>,
}

#[derive(Serialize)]
struct PrinterReading {
    printer_id: Uuid,
    revision: Uuid,
    #[serde(flatten)]
    roles: Slots<Reading>,
}

async fn readings(State(app): State<AppState>) -> ApiResult<Json<Readings>> {
    let mut sampled = None;
    let mut source_hold = None;
    if let Some(saved) = app
        .power_provider
        .load()
        .await
        .map_err(internal("read Home Assistant connection"))?
    {
        let revisions = store::revisions(&app.pool, saved.version.source)
            .await
            .map_err(internal("read printer power binding revisions"))?;
        if !revisions.is_empty()
            && let Ok(snapshot) = client::device_readings(&saved).await
        {
            // Rotation or replacement during the poll makes the sample stale.
            // Hold its version while we resolve current local assignments.
            match app.source_configuration.hold(saved.version).await {
                Ok(hold) => {
                    source_hold = Some(hold);
                    sampled = Some((revisions, snapshot));
                }
                Err(SourceError::Changed) => {}
                Err(error) => return Err(source_error(error)),
            }
        }
    }

    // Current bindings are authoritative about configured roles. An edit during
    // the poll invalidates the sample, not the fact that a role is configured.
    let bindings = store::list(&app.pool)
        .await
        .map_err(internal("list current printer power bindings"))?;
    let readings = bindings
        .into_iter()
        .map(|binding| {
            let snapshot = sampled
                .as_ref()
                .filter(|(revisions, _)| {
                    revisions.get(&binding.printer_id) == Some(&binding.revision)
                })
                .map(|(_, snapshot)| snapshot);
            PrinterReading {
                printer_id: binding.printer_id,
                revision: binding.revision,
                roles: binding.entities.map(|id, kind| {
                    snapshot.map_or_else(Reading::unavailable, |snapshot| {
                        snapshot.reading(&binding.device_id, id, kind)
                    })
                }),
            }
        })
        .collect();
    drop(source_hold);
    Ok(Json(Readings { readings }))
}
