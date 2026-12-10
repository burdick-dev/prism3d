//! The printer API. Every route here needs a session while sign-in is required.
//!
//! Writes take JSON only. A form post is a "simple" cross-site request that a browser sends
//! without asking, so accepting one would let any page on the network add or re-point a
//! printer while sign-in is off.

use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::routing::post;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use super::Catalog;
use super::Model;
use super::ProbeError;
use super::camera;
use super::controls;
use super::finish_photo;
use super::history;
use super::models;
use super::plate;
use super::plate_image;
use super::protocol::Target;
use super::status::Details;
use super::status::Slot;
use super::status::Toolhead;
use super::store;
use super::temperatures;
use crate::app::AppState;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::error::internal;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/printers", get(list).post(connect))
        .route("/api/printers/{id}", post(edit).delete(remove))
        .route("/api/printers/{id}/controls", post(controls::send))
        .route("/api/printers/{id}/history", get(history))
        .route("/api/printers/{id}/plate-cleared", post(plate::cleared))
        .route("/api/printer-models", get(printer_models))
        .merge(camera::routes())
        .merge(plate_image::routes())
        .merge(finish_photo::routes())
}

#[derive(Deserialize)]
struct HistoryQuery {
    /// A toolhead's label, `nozzle`, `bed`, `chamber`, or `fan:` and a fan's label.
    series: String,
    range: history::Range,
}

/// One series' recent readings, for a panel's graph.
async fn history(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(query): Query<HistoryQuery>,
) -> ApiResult<Json<history::View>> {
    if !state.sessions.is_watching(id) {
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    let now = super::session::unix_now();
    Ok(Json(state.sessions.history().series(
        id,
        &query.series,
        query.range,
        now,
    )))
}

async fn list(State(state): State<AppState>) -> ApiResult<Json<Vec<PrinterView>>> {
    let printers = store::list(&state.pool)
        .await
        .map_err(internal("printer list"))?;
    Ok(Json(
        printers
            .into_iter()
            .map(|printer| {
                let id = printer.id;
                let mut view = PrinterView::new(printer, &state.filaments);
                let images = state.sessions.plate_images();
                view.plate_image = images.shown(id, view.job_name.as_deref());
                let photos = state.sessions.finish_photos();
                view.finish_photo = photos.shown(id, view.job_name.as_deref());
                view
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
struct ConnectBody {
    name: String,
    address: String,
    /// The printer's API key, or a Bambu printer's LAN access code.
    token: Option<String>,
    /// A Bambu printer's serial number.
    serial: Option<String>,
    model: Option<String>,
}

/// Saves a printer only after it answers and accepts the API key.
async fn connect(State(state): State<AppState>, Json(body): Json<ConnectBody>) -> ApiResult {
    let model = match entered(body.model.as_deref()) {
        None => models::resolve(None),
        Some(id) => models::find(id).ok_or(ApiError::Refused("model"))?,
    };
    let name = required_name(&body.name)?;
    let address = model
        .protocol
        .normalize_address(&body.address)
        .map_err(|_| ApiError::Refused("address"))?;
    let target = Target {
        address: &address,
        username: None,
        secret: entered(body.token.as_deref()),
        serial: entered(body.serial.as_deref()),
    };
    model
        .protocol
        .probe(&state.http, target)
        .await
        .map_err(refused)?;
    let id = store::insert(&state.pool, name, target, model)
        .await
        .map_err(internal("printer insert"))?;
    state.sessions.watch(
        state.http.clone(),
        state.pool.clone(),
        store::Connection {
            id,
            protocol: model.protocol,
            address: address.clone(),
            username: target.username.map(str::to_string),
            token: target.secret.map(str::to_string),
            serial: target.serial.map(str::to_string),
        },
    );
    Ok((StatusCode::CREATED, Json(serde_json::json!({ "id": id }))).into_response())
}

#[derive(Deserialize)]
struct EditBody {
    name: String,
    model: String,
    address: String,
    /// A Bambu printer's serial number. Left out, the saved one is kept.
    serial: Option<String>,
    /// A new key. Empty keeps the saved one.
    token: Option<String>,
    /// Forgets the saved key, unless a new one was entered.
    #[serde(default)]
    forget_token: bool,
    /// A new camera address. Empty keeps the saved one.
    camera: Option<String>,
    /// Forgets the saved camera, unless a new one was entered.
    #[serde(default)]
    forget_camera: bool,
}

/// Saves a changed printer. A new address or key is tested first, the same as adding.
async fn edit(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<EditBody>,
) -> ApiResult<StatusCode> {
    let existing = store::connection(&state.pool, id)
        .await
        .map_err(internal("printer lookup"))?
        .ok_or(ApiError::Status(StatusCode::NOT_FOUND))?;
    let model = models::find(body.model.trim())
        .filter(|model| model.protocol == existing.protocol)
        .ok_or(ApiError::Refused("model"))?;
    let name = required_name(&body.name)?;
    // `None` keeps the saved camera; `Some(None)` forgets it.
    let camera = match (entered(body.camera.as_deref()), body.forget_camera) {
        (Some(entered), _) => Some(Some(
            camera::parse(entered).ok_or(ApiError::Refused("camera"))?,
        )),
        (None, true) => Some(None),
        (None, false) => None,
    };
    let address = existing
        .protocol
        .normalize_address(&body.address)
        .map_err(|_| ApiError::Refused("address"))?;
    let token = match (entered(body.token.as_deref()), body.forget_token) {
        (Some(token), _) => Some(token.to_string()),
        (None, true) => None,
        (None, false) => existing.token.clone(),
    };
    let username = existing.username.clone();
    let serial = match entered(body.serial.as_deref()) {
        Some(serial) => Some(serial.to_string()),
        None => existing.serial.clone(),
    };
    let target = Target {
        address: &address,
        username: username.as_deref(),
        secret: token.as_deref(),
        serial: serial.as_deref(),
    };
    let reconnect =
        address != existing.address || token != existing.token || serial != existing.serial;
    if reconnect {
        existing
            .protocol
            .probe(&state.http, target)
            .await
            .map_err(refused)?;
    }
    let camera = camera
        .as_ref()
        .map(|camera| camera.as_ref().map(url::Url::as_str));
    let changes = store::Changes {
        name,
        model,
        target,
        reconnect,
        camera,
    };
    let saved = store::update(&state.pool, id, changes)
        .await
        .map_err(internal("printer update"))?;
    if !saved {
        // Removed while the printer was being tested.
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    if reconnect {
        state.sessions.stop(id);
        state.sessions.watch(
            state.http.clone(),
            state.pool.clone(),
            store::Connection {
                id,
                protocol: existing.protocol,
                address,
                username,
                token,
                serial,
            },
        );
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The session is stopped only once the row is gone, so a refused delete keeps it running.
async fn remove(State(state): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    let removed = store::remove(&state.pool, id)
        .await
        .map_err(internal("printer removal"))?;
    match removed {
        store::Removed::Yes => {
            state.sessions.stop(id);
            Ok(StatusCode::NO_CONTENT)
        }
        store::Removed::Missing => {
            state.sessions.stop(id);
            Err(ApiError::Status(StatusCode::NOT_FOUND))
        }
    }
}

async fn printer_models() -> Json<&'static [Model]> {
    Json(models::MODELS)
}

/// A trimmed value, or `None` when it was left empty.
fn entered(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

fn required_name(name: &str) -> Result<&str, ApiError> {
    entered(Some(name)).ok_or(ApiError::Refused("name"))
}

fn refused(error: ProbeError) -> ApiError {
    ApiError::Refused(match error {
        ProbeError::NeedsToken => "token",
        ProbeError::BadToken => "token_refused",
        ProbeError::Unreachable => "unreachable",
        ProbeError::NeedsSerial => "serial",
        ProbeError::DeveloperModeOff => "developer_mode",
        ProbeError::Silent => "silent",
    })
}

#[derive(Serialize)]
struct PrinterView {
    id: Uuid,
    name: String,
    address: String,
    status: Option<String>,
    job_state: Option<String>,
    job_name: Option<String>,
    job_progress: Option<f64>,
    nozzle_temp: Option<f64>,
    bed_temp: Option<f64>,
    model: &'static Model,
    toolheads: Vec<Toolhead>,
    chamber_temp: Option<f64>,
    print_duration: Option<f64>,
    remaining_seconds: Option<f64>,
    slots: Option<Vec<Slot>>,
    light_on: Option<bool>,
    has_token: bool,
    /// A Bambu printer's serial number. It is printed on the printer, so it is not a secret.
    serial: Option<String>,
    details: Details,
    /// The heaters a person can set: toolhead labels, `bed`, and `chamber`.
    settable: Vec<String>,
    camera: Option<camera::View>,
    /// When Prism3D saw the last job end, in Unix seconds, or `None` when it did not see it end.
    job_ended_at: Option<f64>,
    /// Whether a person has said the plate is clear since the last job ended.
    plate_cleared: bool,
    /// The key of the listed job's plate image, which `/plate-image` serves, when there is one.
    plate_image: Option<String>,
    /// The key of the listed job's finish photo, which `/finish-photo` serves, when there is one.
    finish_photo: Option<String>,
}

/// What the card shows of a printer's details. The door bit means something only on models
/// with a door sensor.
fn shown(model: &Model, details: Details) -> Details {
    Details {
        door_open: details.door_open.filter(|_| model.door_sensor),
        ..details
    }
}

impl PrinterView {
    /// The printer as the card shows it, with its slots described from the filament catalogue.
    fn new(printer: store::Printer, filaments: &Catalog) -> Self {
        let model = models::resolve(printer.model.as_deref());
        let mut toolheads = printer.toolheads.map(|json| json.0).unwrap_or_default();
        toolheads
            .iter_mut()
            .filter_map(|toolhead| toolhead.nozzle.as_mut())
            .for_each(|nozzle| filaments.name_nozzle(nozzle));
        let mut details = shown(
            model,
            printer.details.map(|json| json.0).unwrap_or_default(),
        );
        details
            .nozzles
            .iter_mut()
            .for_each(|nozzle| filaments.name_nozzle(&mut nozzle.info));
        let settable = temperatures::settable(model, &toolheads, printer.bed_temp.is_some());
        let slots = printer.slots.map(|json| {
            let mut slots = json.0;
            slots.iter_mut().for_each(|slot| filaments.describe(slot));
            slots
        });
        let camera = camera::shown_for(
            printer.camera_url.as_deref(),
            printer.model.as_deref(),
            &printer.address,
            printer.has_token,
        );
        Self {
            id: printer.id,
            name: printer.name,
            address: printer.address,
            status: printer.status,
            job_state: printer.job_state,
            job_name: printer.job_name,
            job_progress: printer.job_progress,
            nozzle_temp: printer.nozzle_temp,
            bed_temp: printer.bed_temp,
            model,
            toolheads,
            chamber_temp: printer.chamber_temp,
            print_duration: printer.print_duration,
            remaining_seconds: printer.remaining_seconds,
            slots,
            light_on: printer.light_on,
            has_token: printer.has_token,
            serial: printer.serial,
            details,
            settable,
            camera,
            job_ended_at: printer.job_ended_at,
            plate_cleared: printer.plate_cleared,
            plate_image: None,
            finish_photo: None,
        }
    }
}
