//! Profile-only Buddy3D media. The Prusa router applies its private response headers.

use std::time::Duration;

use axum::Router;
use axum::extract::ws::{WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use tokio::time::{sleep, timeout};
use url::Url;
use uuid::Uuid;

use super::feed::rate::Rate;
use super::source::Source;
use super::{Cameras, http};
use crate::app::AppState;
use crate::error::{ApiError, ApiResult};
use crate::prusa::buddy_camera;

const RECHECK: Duration = Duration::from_secs(5);

pub(crate) fn routes() -> Router<AppState> {
    let base = "/api/printers/prusa-connect/{id}/camera/{camera_id}";
    Router::new()
        .route(&format!("{base}/stream"), get(stream))
        .route(&format!("{base}/snapshot"), get(snapshot))
}

/// Browsers always send Origin on a WebSocket upgrade, but can omit it on
/// same-origin image GETs. Never infer our public origin from the Host header.
fn same_origin(headers: &HeaderMap, public_url: &str, websocket: bool) -> ApiResult<()> {
    let mut origins = headers.get_all(header::ORIGIN).iter();
    let expected = match origins.next() {
        Some(origin) => origin == public_url && origins.next().is_none(),
        None => !websocket,
    };
    if !expected
        || headers
            .get_all("sec-fetch-site")
            .iter()
            .any(|site| site != "same-origin")
    {
        return Err(ApiError::Status(StatusCode::FORBIDDEN));
    }
    Ok(())
}

async fn stream(
    State(state): State<AppState>,
    Path((printer, camera)): Path<(Uuid, Uuid)>,
    Query(rate): Query<Rate>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> ApiResult {
    same_origin(&headers, &state.public_url, true)?;
    let url = buddy_camera(&state, &headers, printer, camera).await?;
    Ok(upgrade.on_upgrade(move |socket| async move {
        let check = || buddy_camera(&state, &headers, printer, camera);
        playback(socket, &state.cameras, camera, url, rate, check).await;
    }))
}

async fn playback<F: Future<Output = ApiResult<Url>>>(
    socket: WebSocket,
    cameras: &Cameras,
    id: Uuid,
    url: Url,
    rate: Rate,
    check: impl Fn() -> F,
) {
    let source = Source::Buddy {
        id,
        url: url.clone(),
    };
    let relay = async { http::relay(socket, Some(rate.apply(cameras.watch(&source)))).await };
    while_current(&url, check, relay).await;
}

/// Revalidate after upgrade and periodically thereafter. Pause the entire
/// relay, including a blocked socket send, until the same target is confirmed.
async fn while_current<F: Future<Output = ApiResult<Url>>>(
    url: &Url,
    check: impl Fn() -> F,
    relay: impl Future<Output = ()>,
) {
    tokio::pin!(relay);
    loop {
        if !matches!(timeout(RECHECK, check()).await, Ok(Ok(current)) if current == *url) {
            return;
        }
        tokio::select! {
            biased;
            () = sleep(RECHECK) => {}
            () = &mut relay => return,
        }
    }
}

async fn snapshot(
    State(state): State<AppState>,
    Path((printer, camera)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> ApiResult {
    same_origin(&headers, &state.public_url, false)?;
    capture(&state.cameras, camera, || {
        buddy_camera(&state, &headers, printer, camera)
    })
    .await
}

async fn capture<F: Future<Output = ApiResult<Url>>>(
    cameras: &Cameras,
    id: Uuid,
    check: impl Fn() -> F,
) -> ApiResult {
    let url = check().await?;
    let snapshot = cameras
        .snapshot(&Source::Buddy {
            id,
            url: url.clone(),
        })
        .await;
    if check().await? != url {
        return Err(ApiError::Status(StatusCode::NOT_FOUND));
    }
    Ok((
        [("cross-origin-resource-policy", "same-origin")],
        http::snapshot_response(snapshot),
    )
        .into_response())
}

#[cfg(test)]
mod tests;
