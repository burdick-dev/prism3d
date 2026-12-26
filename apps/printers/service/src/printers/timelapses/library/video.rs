//! MP4 playback needs single byte ranges for seeking. Never use a printer's
//! file name, path or a user-supplied clip name in a response header.
#[cfg(test)]
mod tests;

use std::ops::Range;

use axum::body::Body;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures::stream;
use prism3d_contracts::storage::objects_v1::StorageError;
use serde::Deserialize;
use uuid::Uuid;

use super::super::media::{ClipReader, Video};
use super::clip_id;
use crate::app::AppState;
use crate::error::{ApiError, ApiResult, internal};

const BUFFER_LIMIT: i32 = 1024 * 1024;

#[derive(Deserialize)]
pub(super) struct Playback {
    revision: Option<Uuid>,
    #[serde(default)]
    download: bool,
}

pub(super) async fn read(
    State(state): State<AppState>,
    path: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<Playback>, QueryRejection>,
    method: Method,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let id = clip_id(path)?;
    let Query(playback) = query.map_err(|error| ApiError::Status(error.status()))?;
    let video = Video::find(&state.pool, id)
        .await
        .map_err(internal("read timelapse metadata"))?
        .ok_or(ApiError::Status(StatusCode::NOT_FOUND))?;
    if playback.revision.is_some_and(|r| r != video.revision) {
        return Err(ApiError::Conflict("clip_changed"));
    }
    let size = video.size;
    let disposition = if playback.download {
        "attachment"
    } else {
        "inline"
    };
    let mut response = Response::builder()
        .header(header::CONTENT_TYPE, "video/mp4")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(
            header::CONTENT_DISPOSITION,
            format!("{disposition}; filename=\"timelapse-{id}.mp4\""),
        );
    // No validator can match If-Range, so send the whole representation.
    let bytes = if method == Method::GET
        && !headers.contains_key(header::IF_RANGE)
        && headers.contains_key(header::RANGE)
    {
        let Some(bytes) = requested_bytes(&headers, size) else {
            return Ok((
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{size}"))],
            )
                .into_response());
        };
        response = response.status(StatusCode::PARTIAL_CONTENT).header(
            header::CONTENT_RANGE,
            format!("bytes {}-{}/{size}", bytes.start, bytes.end - 1),
        );
        bytes
    } else {
        0..size
    };
    let length = bytes.end - bytes.start;
    response = response.header(header::CONTENT_LENGTH, length);
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        let reader = video
            .open(state.pool, state.clips.as_deref(), bytes)
            .await
            .map_err(read_error)?;
        video_body(reader, length).await?
    };
    response.body(body).map_err(internal("serve timelapse"))
}

fn read_error(error: StorageError) -> ApiError {
    if error == StorageError::Conflict {
        return ApiError::Conflict("clip_changed");
    }
    if matches!(
        error,
        StorageError::Unavailable | StorageError::WrongRoot | StorageError::Missing
    ) {
        return ApiError::Unavailable("clip_unavailable");
    }
    ApiError::internal("read timelapse video", error)
}

/// Fail small requests before headers. For large responses, propagate a
/// later read failure through the body rather than sending a successful EOF.
async fn video_body(mut reader: ClipReader, length: i32) -> ApiResult<Body> {
    if length <= BUFFER_LIMIT {
        let mut data = Vec::new();
        while let Some(mut chunk) = reader.next().await.map_err(read_error)? {
            data.append(&mut chunk);
        }
        return Ok(Body::from(data));
    }
    Ok(Body::from_stream(stream::try_unfold(
        reader,
        |mut reader| async move {
            reader
                .next()
                .await
                .map(|chunk| chunk.map(|bytes| (bytes, reader)))
        },
    )))
}

/// Convert an inclusive HTTP range to a half-open slice of the stored bytes.
fn requested_bytes(headers: &HeaderMap, size: i32) -> Option<Range<i32>> {
    let mut ranges = headers.get_all(header::RANGE).iter();
    let (unit, spec) = ranges.next()?.to_str().ok()?.split_once('=')?;
    if !unit.eq_ignore_ascii_case("bytes") || ranges.next().is_some() {
        return None;
    }
    let (first, last) = spec.split_once('-')?;
    let bytes = match (first, last) {
        ("", suffix) => (size - decimal(suffix)?).max(0)..size,
        (start, "") => decimal(start)?..size,
        (start, end) => decimal(start)?..decimal(end)?.saturating_add(1).min(size),
    };
    (!bytes.is_empty()).then_some(bytes)
}

// A valid decimal may exceed the supported video size. Large starts are
// unsatisfiable, while large ends and suffixes clamp to the file size.
fn decimal(value: &str) -> Option<i32> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(value.parse().unwrap_or(i32::MAX))
}
