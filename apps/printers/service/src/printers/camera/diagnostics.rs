//! An explicit admin check. Drafts never change printer settings, use printer credentials
//! at another address, or return a frame, URL or transport error to the browser.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;
use uuid::Uuid;

use super::source::{self, Source};
use super::{Format, Purpose, parse, target};
use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};
use crate::printers::store;

#[derive(Deserialize)]
#[serde(tag = "source", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Check {
    Url {
        camera: String,
        camera_kind: Option<String>,
    },
    Usb {
        usb_id: Uuid,
    },
    Saved {
        printer_id: Uuid,
        camera_kind: Option<String>,
    },
    Builtin {
        printer_id: Uuid,
    },
    Snapshot {
        printer_id: Uuid,
    },
    Discovered {
        printer_id: Uuid,
        uid: Option<String>,
    },
}

impl Check {
    async fn resolve(self, state: &AppState) -> ApiResult<Source> {
        let missing = || ApiError::Status(StatusCode::NOT_FOUND);
        let printer = async |id| {
            store::camera(&state.pool, id)
                .await
                .map_err(internal("camera test"))?
                .ok_or_else(missing)
        };
        match self {
            Self::Url {
                camera,
                camera_kind,
            } => return manual(&camera, camera_kind.as_deref()),
            Self::Usb { usb_id } => Some(Source::Usb(usb_id)),
            Self::Saved {
                printer_id,
                camera_kind,
            } => {
                let saved = printer(printer_id).await?;
                if let Some(kind) = camera_kind {
                    return manual(
                        saved.external.camera_url.as_deref().ok_or_else(missing)?,
                        Some(&kind),
                    );
                }
                source::select(saved, &state.cameras, Purpose::Viewing)
            }
            Self::Builtin { printer_id } => {
                source::builtin(&printer(printer_id).await?, &state.cameras)
            }
            Self::Snapshot { printer_id } => {
                let saved = printer(printer_id).await?;
                let url = saved.external.snapshot_url.as_deref().ok_or_else(missing)?;
                return manual(url, Some("snapshot"));
            }
            Self::Discovered { printer_id, uid } => printer(printer_id)
                .await?
                .discovery
                .candidate(uid.as_deref()),
        }
        .ok_or_else(missing)
    }
}

fn manual(address: &str, format: Option<&str>) -> ApiResult<Source> {
    let invalid = || ApiError::Refused("camera");
    let url = parse(address).filter(target::allowed).ok_or_else(invalid)?;
    let kind = Format::parse(format.unwrap_or("auto"))?
        .resolve(&url)
        .ok_or_else(invalid)?;
    Ok(Source::Entered(url, kind))
}

pub(super) async fn test(
    State(state): State<AppState>,
    Json(check): Json<Check>,
) -> ApiResult<Response> {
    let source = check.resolve(&state).await?;
    let started = Instant::now();
    let (status, mut body) = match measure(&state, &source).await {
        Ok((width, height, bytes)) => (
            StatusCode::OK,
            json!({
                "kind": source.kind(), "width": width, "height": height, "bytes": bytes,
                "elapsed_ms": started.elapsed().as_millis(),
            }),
        ),
        Err(error) => (StatusCode::BAD_GATEWAY, json!({"error": error})),
    };
    if let Source::Bambu { camera, .. } = source {
        body["port"] = json!(camera.url.port());
    }
    Ok((status, Json(body)).into_response())
}

async fn measure(state: &AppState, source: &Source) -> Result<(u32, u32, usize), &'static str> {
    let still = state.cameras.probe(source).await?;
    // MJPEG and Bambu framing alone do not guarantee a decodable image.
    tokio::task::spawn_blocking(move || {
        let jpeg = still.jpeg()?;
        let pixels = crate::jpeg::decode(&jpeg)?;
        Some((pixels.width(), pixels.height(), jpeg.len()))
    })
    .await
    .ok()
    .flatten()
    .ok_or("no_frame")
}
