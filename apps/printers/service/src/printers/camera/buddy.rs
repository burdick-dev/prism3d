//! Profile-only Buddy3D media. The Prusa router applies its private response headers.

use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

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
use crate::error::{ApiError, ApiResult};

const RECHECK: Duration = Duration::from_secs(5);

/// The release selects the personal account integration. Machines serves the
/// camera media, but does not know how the integration authorizes its target.
pub trait BuddyTargets: Send + Sync {
    /// Recheck the original credential and the current profile-owned target
    /// on each call. A URL from a previous successful check is not authority.
    fn current<'a>(
        &'a self,
        headers: &'a HeaderMap,
        printer: Uuid,
        camera: Uuid,
    ) -> Pin<Box<dyn Future<Output = ApiResult<Url>> + Send + 'a>>;
}

#[derive(Clone)]
struct Buddy {
    targets: Arc<dyn BuddyTargets>,
    cameras: Cameras,
    public_url: String,
}

pub fn routes(cameras: Cameras, public_url: String, targets: Arc<dyn BuddyTargets>) -> Router {
    let base = "/api/printers/prusa-connect/{id}/camera/{camera_id}";
    Router::new()
        .route(&format!("{base}/stream"), get(stream))
        .route(&format!("{base}/snapshot"), get(snapshot))
        .with_state(Buddy {
            targets,
            cameras,
            public_url,
        })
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
    State(state): State<Buddy>,
    Path((printer, camera)): Path<(Uuid, Uuid)>,
    Query(rate): Query<Rate>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> ApiResult {
    same_origin(&headers, &state.public_url, true)?;
    let url = state.targets.current(&headers, printer, camera).await?;
    Ok(upgrade.on_upgrade(move |socket| async move {
        let check = || state.targets.current(&headers, printer, camera);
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
    State(state): State<Buddy>,
    Path((printer, camera)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> ApiResult {
    same_origin(&headers, &state.public_url, false)?;
    capture(&state.cameras, camera, || {
        state.targets.current(&headers, printer, camera)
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
