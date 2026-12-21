//! A read-only snapshot for the filament screen. The request names bounded entity IDs, not a
//! Home Assistant address. The connection stays private to the printer service.

use std::collections::{BTreeMap, HashSet};

use axum::Router;
use axum::extract::{Json, State};
use axum::routing::post;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::devices::{Kind, Reading};
use super::{client, store};
use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};

const MAX_ENTITIES: usize = 200;

pub(crate) fn routes() -> Router<AppState> {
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

async fn readings(
    State(app): State<AppState>,
    axum::Extension(access): axum::Extension<crate::permissions::Access>,
    Json(request): Json<Request>,
) -> ApiResult<Json<Snapshot>> {
    if request.entities.is_empty() || request.entities.len() > MAX_ENTITIES {
        return Err(ApiError::Refused(
            "Request between 1 and 200 climate entities.",
        ));
    }
    let saved = store::load(&app.pool)
        .await
        .map_err(internal("read Home Assistant connection"))?
        .ok_or(ApiError::Conflict("Home Assistant is not connected."))?;
    let admin = access.allows(crate::permissions::Action::Administer);
    let requested: HashSet<_> = request.entities.into_iter().collect();
    if !admin {
        let bound:Vec<String> = sqlx::query_scalar(
            "select unnest(array_remove(array[humidity,temperature],null)) from place_climate_bindings
             where source_id=$1 and source=$2"
        ).bind(saved.source_id).bind(&saved.credentials.url).fetch_all(&app.pool)
            .await.map_err(internal("read bound climate sensors"))?;
        if !requested.is_subset(&bound.into_iter().collect()) {
            return Err(ApiError::Status(axum::http::StatusCode::FORBIDDEN));
        }
    }
    let states = client::states(&saved.credentials)
        .await
        .map_err(|_| ApiError::Unavailable("Home Assistant climate readings are unavailable."))?;
    let readings = states
        .into_iter()
        .filter_map(|state| state.into_entity(None))
        .filter(|entity| {
            requested.contains(&entity.id)
                && matches!(entity.kind, Kind::Humidity | Kind::Temperature)
        })
        .map(|entity| {
            let reading = ClimateReading {
                kind: entity.kind,
                reading: entity.reading(),
            };
            (entity.id, reading)
        })
        .collect();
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
