//! The printer API. Every route here needs a session while sign-in is required.
//!
//! Writes require JSON or (for audio uploads) a custom header. A form post is a "simple" cross-site request that a browser sends
//! without asking, so accepting one would let any page on the network add or re-point a
//! printer while sign-in is off.

mod bambu_setup;
mod creation;

use axum::Json;
use axum::Router;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::header;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use axum::routing::post;
use serde::Deserialize;
use uuid::Uuid;

use super::camera;
use super::controls;
use super::events;
use super::finish_photo;
use super::history;
use super::inputs;
use super::inputs::checked_location;
use super::inputs::checked_rotation;
use super::inputs::entered;
use super::inputs::required_name;
use super::inputs::sent;
use super::models;
use super::plate;
use super::plate_image;
use super::protocol::{BambuControls, Target};
use super::recovery;
use super::store;
use super::view::PrinterView;
use super::{Model, NewPrinter, Protocol};
use crate::app::AppState;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::error::internal;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/printers", get(list).post(connect))
        .route("/api/printers/bambu-check", post(bambu_setup::add_check))
        .route("/api/printers/events", get(events::stream))
        .merge(super::recording::routes())
        .merge(super::overlays::admin_routes())
        .merge(super::timelapses::routes())
        .route("/api/printers/{id}", post(edit).delete(remove))
        .route(
            "/api/printers/{id}/bambu-check",
            post(bambu_setup::edit_check),
        )
        .route("/api/printers/{id}/controls", post(controls::send))
        .merge(recovery::routes())
        .route("/api/printers/{id}/history", get(history))
        .route("/api/printers/{id}/plate-cleared", post(plate::cleared))
        .merge(super::plate_check::routes())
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

/// One series' sampled readings, for a panel's graph.
async fn history(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(query): Query<HistoryQuery>,
) -> ApiResult<Json<history::View>> {
    if !state.sessions.is_watching(id) {
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    let now = super::history::unix_now();
    let view = state
        .sessions
        .history()
        .series(&state.pool, id, &query.series, query.range, now)
        .await
        .map_err(internal("printer history"))?;
    Ok(Json(view))
}

type PrinterList = (
    [(header::HeaderName, &'static str); 1],
    Json<Vec<PrinterView>>,
);

async fn list(
    State(state): State<AppState>,
    axum::Extension(access): axum::Extension<crate::permissions::Access>,
) -> ApiResult<PrinterList> {
    use crate::permissions::Access;
    let printers = store::list(&state.pool)
        .await
        .map_err(internal("printer list"))?;
    let views = printers
        .into_iter()
        .map(|printer| PrinterView::shown(printer, &state.filaments, &state.sessions))
        .map(|view| match access {
            Access::Admin { .. } => view,
            Access::Member { .. } => view.monitoring(true),
            Access::Guest => view.monitoring(false),
        })
        .collect();
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(views)))
}

#[derive(Deserialize)]
struct ConnectBody {
    #[serde(flatten)]
    camera: inputs::CameraFields,
    camera_rotation: Option<i16>,
    name: String,
    location: Option<String>,
    address: String,
    /// The printer's API key, or a Bambu printer's LAN access code.
    token: Option<String>,
    /// A Bambu printer's serial number.
    serial: Option<String>,
    model: Option<String>,
    bambu_controls: Option<BambuControls>,
}

/// Saves a printer only after it answers and accepts the API key.
async fn connect(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConnectBody>,
) -> ApiResult {
    let model = match entered(body.model.as_deref()) {
        None => models::resolve(None),
        Some(id) => models::find(id).ok_or(ApiError::Refused("model"))?,
    };
    let name = required_name(&body.name)?;
    let camera_rotation = checked_rotation(body.camera_rotation)?;
    let camera = body
        .camera
        .checked_change(model.protocol, true, &state.cameras)
        .await?;
    let location = checked_location(body.location.as_deref())?;
    let address = model
        .protocol
        .normalize_address(&body.address)
        .map_err(|_invalid| ApiError::Refused("address"))?;
    let target = Target {
        address: &address,
        username: None,
        secret: entered(body.token.as_deref()),
        serial: entered(body.serial.as_deref()),
    };
    let access =
        bambu_setup::verify_save(&state, model.protocol, target, body.bambu_controls).await?;
    let printer = NewPrinter {
        name,
        location,
        camera_rotation,
        target,
        model,
    };
    if model.protocol == Protocol::PrusaLink {
        let _gate = state.sessions.configuration().lock().await;
        let (tx, _grant) = state.admin_write(&headers).await?;
        return printer.save_prusalink(&state, tx, None, camera).await;
    }
    let (mut tx, _grant) = state.admin_write(&headers).await?;
    let connection = printer
        .insert((&mut tx).into(), access, None)
        .await
        .map_err(internal("printer insert"))?;
    if let Some(change) = camera {
        store::save_camera(&mut tx, connection.id, change).await?;
    }
    tx.commit()
        .await
        .map_err(internal("commit printer insert"))?;
    Ok(creation::watch(&state, connection, None))
}

#[derive(Deserialize)]
struct EditBody {
    name: String,
    #[serde(default, deserialize_with = "sent")]
    location: Option<Option<String>>,
    #[serde(default, deserialize_with = "sent")]
    camera_rotation: Option<Option<i16>>,
    model: String,
    address: String,
    /// A Bambu printer's serial number. Left out, the saved one is kept.
    serial: Option<String>,
    /// A new key. Empty keeps the saved one.
    token: Option<String>,
    /// Forgets the saved key, unless a new one was entered.
    #[serde(default)]
    forget_token: bool,
    #[serde(flatten)]
    camera: inputs::CameraFields,
    bambu_controls: Option<BambuControls>,
    connection_revision: Option<Uuid>,
}

/// Saves a changed printer. A new address or key is tested first, the same as adding.
async fn edit(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<EditBody>,
) -> ApiResult<StatusCode> {
    let existing = store::connection(&state.pool, id)
        .await
        .map_err(internal("printer lookup"))?
        .ok_or(ApiError::Status(StatusCode::NOT_FOUND))?;
    bambu_setup::check_revision(&existing, body.connection_revision)?;
    let model = models::find(body.model.trim())
        .filter(|model| model.protocol == existing.protocol)
        .ok_or(ApiError::Refused("model"))?;
    let name = required_name(&body.name)?;
    let location = body
        .location
        .as_ref()
        .map(|sent| checked_location(sent.as_deref()))
        .transpose()?;
    let camera_rotation = body.camera_rotation.map(checked_rotation).transpose()?;
    let camera = body
        .camera
        .checked_change(model.protocol, false, &state.cameras)
        .await?;
    let address = existing
        .protocol
        .normalize_address(&body.address)
        .map_err(|_invalid| ApiError::Refused("address"))?;
    // Older PrusaLink rows can spell the same origin with host capitals
    // or an explicit default port. A label edit must not clear their history.
    let address = if existing.protocol == Protocol::PrusaLink
        && existing
            .protocol
            .normalize_address(&existing.address)
            .as_ref()
            == Ok(&address)
    {
        existing.address.clone()
    } else {
        address
    };
    let token = bambu_setup::edit_token(
        &existing,
        &address,
        body.token.as_deref(),
        body.forget_token,
    )?;
    let serial = inputs::edited_serial(body.serial.as_deref(), &existing.serial);
    let connection = store::Connection {
        address,
        token,
        serial,
        model,
        ..existing.clone()
    };
    let reconnect = connection.address != existing.address
        || connection.token != existing.token
        || connection.serial != existing.serial;
    let permission = bambu_setup::edit_permission(
        &state,
        &connection,
        reconnect,
        body.bambu_controls,
        body.connection_revision,
    )
    .await?;
    let restart = reconnect || permission.is_some() || connection.polling_changed(&existing);
    let developer_mode = permission.as_ref().and_then(|change| change.mode);
    let changes = store::Changes {
        name,
        location,
        model,
        target: connection.target(),
        reconnect,
        camera,
        camera_rotation,
        revision: existing.revision,
        restart_as: restart.then(Uuid::new_v4),
        observed_bambu_version: (developer_mode.is_some() && !reconnect)
            .then_some(existing.bambu_observation_version),
        developer_mode,
        bambu_manual: permission.map(|change| change.manual),
    };
    apply_edit(&state, &headers, id, changes, &connection).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn apply_edit(
    state: &AppState,
    headers: &HeaderMap,
    id: Uuid,
    changes: store::Changes<'_>,
    connection: &store::Connection,
) -> ApiResult<()> {
    let _gate = state.sessions.configuration().lock().await;
    let restart_as = changes.restart_as;
    let reconnect = changes.reconnect;
    let (tx, _grant) = state.admin_write(headers).await?;
    if !save(tx, id, changes).await? {
        let exists = store::connection(&state.pool, id)
            .await
            .map_err(internal("printer lookup"))?
            .is_some();
        return Err(if exists {
            ApiError::Conflict("printer_changed")
        } else {
            ApiError::Status(StatusCode::NOT_FOUND)
        });
    }
    state.sessions.material_changed();
    let Some(revision) = restart_as else {
        return Ok(());
    };
    let connection = store::Connection {
        revision,
        ..connection.clone()
    };
    let (http, pool) = (state.http.clone(), state.pool.clone());
    state.sessions.restart(http, pool, connection, reconnect);
    Ok(())
}

/// Saves an edit. One that points the printer at what may be another machine deletes its samples
/// with it, so the edit and the delete happen together or not at all.
async fn save(
    mut tx: crate::database::Transaction<'_>,
    id: Uuid,
    mut changes: store::Changes<'_>,
) -> ApiResult<bool> {
    let reconnect = changes.reconnect;
    let camera = changes.camera.take();
    if reconnect && changes.model.protocol == Protocol::PrusaLink {
        store::prusalink_match(&mut tx, changes.target.address, None, Some(id)).await?;
    }
    let saved = store::update((&mut tx).into(), id, changes)
        .await
        .map_err(internal("printer update"))?;
    if saved && let Some(change) = camera {
        store::save_camera(&mut tx, id, change).await?;
    }
    if saved && reconnect {
        super::materials::retire(&mut tx, id)
            .await
            .map_err(internal("printer material history"))?;
        history::clear(&mut tx, id)
            .await
            .map_err(internal("printer history"))?;
    }
    tx.commit().await.map_err(internal("printer update"))?;
    Ok(saved)
}

/// The session is stopped only once the row is gone, so a refused delete keeps it running.
async fn remove(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    let _gate = state.sessions.configuration().lock().await;
    let (tx, _grant) = state.admin_write(&headers).await?;
    let removed = store::remove(tx, id)
        .await
        .map_err(internal("printer removal"))?;
    match removed {
        store::Removed::Yes => {
            state.sessions.stop(id);
            state.sessions.material_changed();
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
