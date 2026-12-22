//! The camera routes. RTSP and WebRTC use a WebSocket that sends the codec as text and
//! then the init segment and frames as binary messages. USB and capped streams send a JPEG per binary message
//! so the viewer can detect a disconnect even after the first image has loaded.

use std::convert::Infallible;

use axum::Router;
use axum::body::Body;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::extract::ws::Message;
use axum::extract::ws::WebSocket;
use axum::extract::ws::WebSocketUpgrade;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use axum::routing::post;
use bytes::Bytes;
use futures::StreamExt;
use url::Url;
use uuid::Uuid;

use super::Kind;
use super::Purpose;
use super::failure::Failure;
use super::feed::rate::{Playback, Rate};
use super::pieces::Piece;
use super::source::Source;
use crate::app::AppState;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::error::internal;

const BOUNDARY: &str = "prism3d";

pub fn routes() -> Router<AppState> {
    Router::new()
        // Deliberately not in the monitoring allowlist in printers::access.
        .route("/api/printers/usb-cameras", get(super::usb::list))
        .route("/api/printers/camera/test", post(super::diagnostics::test))
        .route("/api/printers/{id}/camera/stream", get(stream))
        .route("/api/printers/{id}/camera/mjpeg", get(mjpeg))
        .route("/api/printers/{id}/camera/failure", get(failure))
        .route("/api/printers/{id}/camera/snapshot", get(snapshot))
}

/// The printer's camera: the one saved for it, or a Bambu printer's own.
async fn camera(state: &AppState, id: Uuid, purpose: Purpose) -> Result<Source, ApiError> {
    super::of_printer(&state.pool, &state.cameras, id, purpose)
        .await
        .map_err(internal("camera lookup"))?
        .ok_or(ApiError::Status(StatusCode::NOT_FOUND))
}

/// The admin can disable or replace a feed while its first frame is pending.
async fn still_selected(
    state: &AppState,
    id: Uuid,
    source: &Source,
    purpose: Purpose,
) -> ApiResult<()> {
    let current = camera(state, id, purpose).await?;
    let salt = Uuid::new_v4();
    if current.key(salt) != source.key(salt) {
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    Ok(())
}

/// A viewer that ignores the workshop change stream must not keep watching
/// after the admin disables a camera or Moonraker removes it.
async fn revoked(
    state: AppState,
    headers: HeaderMap,
    access: crate::permissions::Access,
    id: Uuid,
    source: Source,
) {
    let changed = async {
        loop {
            tokio::time::sleep(super::WAIT).await;
            if still_selected(&state, id, &source, Purpose::Viewing)
                .await
                .is_err()
            {
                return;
            }
        }
    };
    tokio::select! {
        () = changed => {},
        () = crate::printers::access::revoked(state.clone(), headers, access) => {},
    }
}

/// A browser sends cookies with a WebSocket from any page, so only this site's own pages may open
/// one. A caller that is not a browser sends no `Origin`.
pub(super) fn same_origin(headers: &HeaderMap) -> Result<(), ApiError> {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return Ok(());
    };
    let origin = origin
        .to_str()
        .ok()
        .and_then(|origin| Url::parse(origin).ok());
    let origin_host = origin.as_ref().and_then(|origin| {
        let host = origin.host_str()?;
        Some(match origin.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_string(),
        })
    });
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok());
    match (origin_host, host) {
        (Some(origin), Some(host)) if origin.eq_ignore_ascii_case(host) => Ok(()),
        _ => Err(ApiError::Status(StatusCode::FORBIDDEN)),
    }
}

async fn stream(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(rate): Query<Rate>,
    headers: HeaderMap,
    axum::Extension(access): axum::Extension<crate::permissions::Access>,
    upgrade: WebSocketUpgrade,
) -> ApiResult<Response> {
    same_origin(&headers)?;
    let source = camera(&state, id, Purpose::Viewing).await?;
    let viewer = matches!(source.kind(), Kind::Rtsp | Kind::Webrtc | Kind::Usb)
        .then(|| rate.apply(state.cameras.watch(&source)));
    Ok(upgrade.on_upgrade(move |socket| async move {
        tokio::select! {
            () = relay(socket,viewer) => {},
            () = revoked(state, headers, access, id, source) => {},
        }
    }))
}

fn failed(failure: Failure) -> Message {
    Message::Text(
        serde_json::json!({ "error": failure.code() })
            .to_string()
            .into(),
    )
}

/// Passes the camera on until it fails or the browser goes.
pub(super) async fn relay(mut socket: WebSocket, viewer: Option<Playback>) {
    let Some(mut viewer) = viewer else {
        let _ = socket.send(failed(Failure::Unsupported)).await;
        return;
    };
    loop {
        let piece = tokio::select! {
            piece = viewer.next() => piece,
            () = closed(&mut socket) => return,
        };
        let message = match piece {
            None => return,
            Some(Piece::Codec(text)) => Message::Text(text.as_ref().into()),
            Some(Piece::Init(bytes) | Piece::Frame { bytes, .. }) => Message::Binary(bytes),
            Some(Piece::Failed(failure)) => failed(failure),
        };
        if socket.send(message).await.is_err() {
            return;
        }
    }
}

// A client ping must not cancel a pending sample or restart its frame deadline.
async fn closed(socket: &mut WebSocket) {
    while let Some(Ok(message)) = socket.recv().await {
        if matches!(message, Message::Close(_)) {
            return;
        }
    }
}

/// The next JPEG, or `None` once the camera has failed.
async fn next_frame(viewer: &mut Playback) -> Option<Bytes> {
    loop {
        match viewer.next().await? {
            Piece::Frame { bytes, .. } => return Some(bytes),
            Piece::Failed(_) => return None,
            Piece::Codec(_) | Piece::Init(_) => {}
        }
    }
}

fn part(jpeg: &Bytes) -> Bytes {
    let mut part = format!(
        "--{BOUNDARY}\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
        jpeg.len()
    )
    .into_bytes();
    part.extend_from_slice(jpeg);
    part.extend_from_slice(b"\r\n");
    part.into()
}

/// Why the printer's camera last failed, for an image that cannot say: `{"error": code}`, or 204
/// when it has not failed since it was last opened.
async fn failure(State(state): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Response> {
    let source = camera(&state, id, Purpose::Viewing).await?;
    // WebSocket errors travel in-band. A failed image needs the error
    // from its own MJPEG attempt, not the preceding WebRTC negotiation.
    let media = source.fallback().unwrap_or(source);
    let response = match state.cameras.failure(&media) {
        Some(failure) => failure_body(failure).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    };
    Ok(([(header::CACHE_CONTROL, "no-store")], response).into_response())
}

fn failure_body(failure: Failure) -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({ "error": failure.code() }))
}

/// The camera's newest picture as a JPEG, for a finish photo or a notification. 502 says why when
/// the camera cannot give one.
async fn snapshot(State(state): State<AppState>, Path(id): Path<Uuid>) -> ApiResult<Response> {
    let source = camera(&state, id, Purpose::Still).await?;
    let mut picture = state.cameras.snapshot(&source).await;
    if picture.is_err()
        && let Some(fallback) = source.fallback()
    {
        still_selected(&state, id, &source, Purpose::Still).await?;
        picture = state.cameras.snapshot(&fallback).await;
    }
    still_selected(&state, id, &source, Purpose::Still).await?;
    Ok(snapshot_response(picture))
}

pub(super) fn snapshot_response(snapshot: Result<Bytes, Failure>) -> Response {
    match snapshot {
        Ok(jpeg) => (
            [
                (header::CONTENT_TYPE, "image/jpeg"),
                (header::CACHE_CONTROL, "no-store"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            jpeg,
        )
            .into_response(),
        Err(failure) => (
            StatusCode::BAD_GATEWAY,
            [(header::CACHE_CONTROL, "no-store")],
            failure_body(failure),
        )
            .into_response(),
    }
}

/// The camera as MJPEG, for an `<img>`. It answers once the first frame is in, and with 502 if
/// none comes, so the image fails rather than waits.
async fn mjpeg(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(rate): Query<Rate>,
    headers: HeaderMap,
    axum::Extension(access): axum::Extension<crate::permissions::Access>,
) -> ApiResult<Response> {
    let source = camera(&state, id, Purpose::Viewing).await?;
    // Watch only the selected device's alternative. Recheck the original
    // binding rather than mistaking the fallback for a selection change.
    let fallback = source.fallback();
    let media = fallback.as_ref().unwrap_or(&source);
    if !matches!(media.kind(), Kind::Mjpeg | Kind::Snapshot | Kind::Usb) {
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    let mut viewer = rate.apply(state.cameras.watch(media));
    let mut revoked = Box::pin(revoked(state.clone(), headers, access, id, source.clone()));
    let first = tokio::select! {
        () = &mut revoked => return Err(ApiError::Status(StatusCode::FORBIDDEN)),
        frame = next_frame(&mut viewer) => frame.ok_or(ApiError::Status(StatusCode::BAD_GATEWAY))?,
    };
    still_selected(&state, id, &source, Purpose::Viewing).await?;
    let frames = futures::stream::unfold((Some(first), viewer), |(first, mut viewer)| async move {
        let jpeg = match first {
            Some(jpeg) => jpeg,
            None => next_frame(&mut viewer).await?,
        };
        Some((Ok::<_, Infallible>(part(&jpeg)), (None, viewer)))
    });
    Response::builder()
        .header(
            header::CONTENT_TYPE,
            format!("multipart/x-mixed-replace; boundary={BOUNDARY}"),
        )
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from_stream(frames.take_until(revoked)))
        .map_err(internal("camera response"))
}
