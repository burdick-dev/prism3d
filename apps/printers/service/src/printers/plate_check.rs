//! Admin-configured photos and advisory comparisons. No machine commands or clearance writes.
mod automatic;
mod compare;
mod preview;
mod store;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize, Serializer};
use uuid::Uuid;

use super::camera;
use crate::app::AppState;
use crate::database::Pool;
use crate::error::{ApiError, ApiResult, internal};
#[cfg(unix)]
pub use automatic::Probe;
pub(super) use automatic::observe;
use compare::Area;
pub use compare::PlateAdvisory;
pub(super) use preview::Previews;

pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/api/printers/{id}/plate-check", get(read).post(request))
}

#[derive(Serialize, sqlx::FromRow)]
struct Calibration {
    name: String,
    revision: Uuid,
    trigger: Option<String>,
    pre_print_enabled: bool,
    #[sqlx(json(nullable))]
    area: Option<Area>,
    #[serde(skip)]
    still_revision: Uuid,
    #[serde(skip)]
    rotation: i16,
    #[sqlx(skip)]
    references: Vec<Reference>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Reference {
    id: Uuid,
    name: String,
    #[serde(serialize_with = "image_url")]
    image: Vec<u8>,
}

fn image_url<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    let mut url = String::from("data:image/jpeg;base64,");
    STANDARD.encode_string(bytes, &mut url);
    serializer.serialize_str(&url)
}

#[derive(Deserialize)]
struct Request {
    revision: Uuid,
    #[serde(flatten)]
    action: Action,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Preview,
    Check,
    Automatic {
        enabled: bool,
    },
    Area {
        area: Area,
    },
    Add {
        area: Area,
        token: Uuid,
        name: String,
        confirmed: bool,
    },
    Remove {
        id: Uuid,
    },
}

async fn read(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> ApiResult<Json<Calibration>> {
    let (tx, _grant) = state.admin_write(&headers).await?;
    store::read(tx, id).await.map(Json)
}

async fn request(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(Request { revision, action }): Json<Request>,
) -> ApiResult {
    let previews = state.cameras.plate_checks();
    let update = match action {
        Action::Preview | Action::Check => {
            let (tx, grant) = state.admin_write(&headers).await?;
            let settings = store::read(tx, id).await?;
            drop(grant);
            if revision != settings.revision {
                return Err(ApiError::Conflict("calibration_changed"));
            }
            return capture(
                &state,
                &headers,
                id,
                settings,
                matches!(action, Action::Check),
            )
            .await;
        }
        Action::Automatic { enabled } => store::Update::Automatic(enabled),
        Action::Area { area } => store::Update::Area(area.validate()?),
        Action::Remove { id } => store::Update::Remove(id),
        Action::Add {
            area,
            token,
            name,
            confirmed,
        } => {
            let name = name.trim();
            if !confirmed
                || !(1..=40).contains(&name.chars().count())
                || name.contains(char::is_control)
            {
                return Err(ApiError::Refused("reference"));
            }
            let area = area.validate()?;
            let image = previews.photo(id, revision, token).await?;
            let permit = previews.permit()?;
            let image = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                compare::reference(image, area)
            })
            .await
            .map_err(internal("inspect empty reference"))??;
            store::Update::Add(area, name.to_owned(), image)
        }
    };
    let (tx, _grant) = state.admin_write(&headers).await?;
    Ok(Json(store::save(tx, id, revision, update).await?).into_response())
}

#[derive(Serialize)]
struct Check {
    #[serde(serialize_with = "image_url")]
    image: Vec<u8>,
    #[serde(flatten)]
    result: compare::ResultView,
}

async fn capture(
    state: &AppState,
    headers: &HeaderMap,
    id: Uuid,
    settings: Calibration,
    check: bool,
) -> ApiResult<Response> {
    let revision = settings.revision;
    let started = tokio::time::Instant::now();
    let (image, result) =
        photograph(&state.pool, &state.cameras, id, settings, check, None).await?;

    // Neither a revoked grant nor a changed camera may publish late pixels.
    let (mut tx, _grant) = state.admin_write(headers).await?;
    store::verify(&mut tx, id, revision).await?;
    tx.commit().await.map_err(internal("verify plate check"))?;
    Ok(match result {
        Some(result) => Json(Check { image, result }).into_response(),
        None => Json(
            state
                .cameras
                .plate_checks()
                .hold(id, revision, started, image)
                .await?,
        )
        .into_response(),
    })
}

async fn photograph(
    pool: &Pool,
    cameras: &super::Cameras,
    id: Uuid,
    settings: Calibration,
    check: bool,
    context: Option<Uuid>,
) -> ApiResult<(Vec<u8>, Option<compare::ResultView>)> {
    if check && (settings.area.is_none() || settings.references.is_empty()) {
        return Err(ApiError::Refused("calibration_required"));
    }
    let permit = cameras.plate_checks().permit()?;
    let frame = camera::fresh_frame(
        pool,
        cameras,
        id,
        settings.still_revision,
        context.map(|id| (settings.revision, id)),
    )
    .await
    .ok_or(ApiError::Status(StatusCode::BAD_GATEWAY))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let image = preview::prepare(&frame, settings.rotation)
            .ok_or(ApiError::Status(StatusCode::BAD_GATEWAY))?;
        let result = settings
            .area
            .filter(|_| check)
            .map(|area| compare::assess(&image, &settings.references, area));
        Ok::<_, ApiError>((image, result))
    })
    .await
    .map_err(internal("prepare plate image"))?
}
