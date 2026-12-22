//! Queue a trim for the renderer or withdraw one specific attempt.
mod store;

use std::collections::HashMap;
use std::str::FromStr;

use axum::body::Bytes;
use axum::extract::multipart::{MultipartError, MultipartRejection};
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use uuid::Uuid;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};
use crate::permissions::admin_write;

pub(super) const MAX_MUSIC: usize = 16 * 1024 * 1024;
// Allow multipart framing and the other fields in addition to a full-size song.
const BODY_LIMIT: usize = MAX_MUSIC + 64 * 1024;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/printers/timelapses/{id}/render",
            post(render).layer(DefaultBodyLimit::max(BODY_LIMIT)),
        )
        .route("/api/printers/timelapses/{id}/cancel", post(cancel))
}

async fn render(
    State(state): State<AppState>,
    headers: HeaderMap,
    path: Result<Path<Uuid>, PathRejection>,
    body: Result<Multipart, MultipartRejection>,
) -> ApiResult<StatusCode> {
    // Browsers can submit multipart forms cross-origin without a preflight.
    if headers.get("X-Prism3D-Timelapse").is_none_or(|v| v != "1") {
        return Err(ApiError::Status(StatusCode::FORBIDDEN));
    }
    let Path(clip) = path.map_err(|error| ApiError::Status(error.status()))?;
    let expected = expected_revision(&headers)?;
    let mut edit = Edit::read(body.map_err(|error| ApiError::Status(error.status()))?).await?;

    // Don't hold an admin grant or a clip lock while receiving the upload.
    let mut tx = admin_write(&state, &headers).await?;
    let (revision, ready, duration) = store::lock_clip(&mut tx, clip)
        .await
        .map_err(internal("read timelapse for editing"))?
        .ok_or(ApiError::Status(StatusCode::NOT_FOUND))?;
    if revision != expected {
        return Err(ApiError::Conflict("clip_changed"));
    }
    let duration = duration
        .filter(|d| ready && d.is_finite() && *d > 0.0)
        .ok_or(ApiError::Conflict("not_ready"))?;
    edit.fit_to(duration)?;
    if !store::queue(&mut tx, clip, &edit)
        .await
        .map_err(internal("queue timelapse render"))?
    {
        return Err(ApiError::Conflict("render_active"));
    }
    tx.commit()
        .await
        .map_err(internal("commit timelapse render"))?;
    Ok(StatusCode::ACCEPTED)
}

fn expected_revision(headers: &HeaderMap) -> ApiResult<Uuid> {
    let mut values = headers.get_all("X-Prism3D-Timelapse-Revision").iter();
    values
        .next()
        .filter(|_| values.next().is_none())
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.parse().ok())
        .ok_or(ApiError::Status(StatusCode::PRECONDITION_FAILED))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    render_id: Uuid,
}

async fn cancel(
    State(state): State<AppState>,
    headers: HeaderMap,
    path: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<Cancel>, JsonRejection>,
) -> ApiResult<StatusCode> {
    let Path(clip) = path.map_err(|error| ApiError::Status(error.status()))?;
    let Json(input) = body.map_err(|error| ApiError::Status(error.status()))?;
    let mut tx = admin_write(&state, &headers).await?;
    if !store::cancel(&mut tx, clip, input.render_id)
        .await
        .map_err(internal("cancel timelapse render"))?
    {
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    tx.commit()
        .await
        .map_err(internal("commit timelapse cancellation"))?;
    Ok(StatusCode::NO_CONTENT)
}

struct Edit {
    start: f64,
    end: f64,
    speed: f64,
    volume: i32,
    replace: bool,
    music: Option<Bytes>,
}

impl Edit {
    async fn read(mut form: Multipart) -> ApiResult<Self> {
        let mut fields = HashMap::new();
        let mut music = None;
        while let Some(field) = form.next_field().await.map_err(upload_error)? {
            match field.name() {
                Some("music") if music.is_none() => {
                    let bytes = field.bytes().await.map_err(upload_error)?;
                    check_music(&bytes)?;
                    music = Some(bytes);
                }
                Some(name @ ("start" | "end" | "speed" | "volume" | "replace"))
                    if field.file_name().is_none() && !fields.contains_key(name) =>
                {
                    let key = name.to_owned();
                    let bytes = field.bytes().await.map_err(upload_error)?;
                    fields.insert(key, bytes);
                }
                _ => return Err(ApiError::Refused("fields")),
            }
        }
        let speed = value(&fields, "speed")?;
        if ![0.5, 1.0, 1.5, 2.0, 4.0].contains(&speed) {
            return Err(ApiError::Refused("speed"));
        }
        let volume = value(&fields, "volume")?;
        if !(0..=100).contains(&volume) {
            return Err(ApiError::Refused("volume"));
        }
        Ok(Self {
            start: value(&fields, "start")?,
            end: value(&fields, "end")?,
            speed,
            volume,
            replace: value(&fields, "replace")?,
            music,
        })
    }

    fn fit_to(&mut self, duration: f64) -> ApiResult<()> {
        // Permit a rounded display time but never enqueue a trim past the last frame.
        if !(0.0..duration).contains(&self.start)
            || !self.end.is_finite()
            || self.end <= self.start
            || self.end > duration + 0.01
        {
            return Err(ApiError::Refused("trim"));
        }
        self.end = self.end.min(duration);
        Ok(())
    }
}

fn value<T: FromStr>(fields: &HashMap<String, Bytes>, name: &'static str) -> ApiResult<T> {
    fields
        .get(name)
        .filter(|bytes| bytes.len() <= 64)
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .and_then(|text| text.parse().ok())
        .ok_or(ApiError::Refused(name))
}

fn upload_error(error: MultipartError) -> ApiError {
    ApiError::Status(match error.status() {
        StatusCode::PAYLOAD_TOO_LARGE => StatusCode::PAYLOAD_TOO_LARGE,
        _ => StatusCode::BAD_REQUEST,
    })
}

fn check_music(bytes: &[u8]) -> ApiResult<()> {
    if bytes.len() > MAX_MUSIC {
        return Err(ApiError::Status(StatusCode::PAYLOAD_TOO_LARGE));
    }
    if music_format(bytes).is_none() {
        return Err(ApiError::Refused("music"));
    }
    Ok(())
}

/// Choose a demuxer by signature, never by the browser's filename or MIME
/// type. The renderer still has to decode the audio before replacing anything.
pub(super) fn music_format(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
        return Some("wav");
    }
    // ID3v2 stores the tag length in four seven-bit groups. A tag on its own
    // doesn't identify the audio format; look for a Layer III frame after it.
    let mut audio = bytes;
    if bytes.starts_with(b"ID3") {
        let mut len = 0;
        for &byte in bytes.get(6..10)? {
            if byte > 127 {
                return None;
            }
            len = (len << 7) | usize::from(byte);
        }
        let footer = if bytes[3] == 4 && bytes[5] & 0x10 != 0 {
            10
        } else {
            0
        };
        audio = bytes.get(10 + len + footer..)?;
    }
    matches!(audio, [0xff, 0xfa | 0xfb | 0xf2 | 0xf3 | 0xe2 | 0xe3, rate, _, _, ..]
        if rate & 0xf0 != 0xf0 && rate & 0x0c != 0x0c)
    .then_some("mp3")
}
