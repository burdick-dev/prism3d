//! OBS uses the workshop relay, not the workshop session. The first socket
//! message authenticates the viewer so a secret never enters a request URL.

use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::{Router, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::types::chrono::Utc;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::feed::rate::Rate;
use super::source::Source;
use super::{Kind, Purpose, http, of_printer};
use crate::app::AppState;
use crate::error::{ApiResult, internal};
use crate::numbers;
use crate::printers::{Printer, overlays};

const RECHECK: Duration = Duration::from_secs(2);

pub(in crate::printers) struct Video {
    pub printer: Uuid,
    pub id: Uuid,
    pub key: Vec<u8>,
    pub expires_at: f64,
}

// WebRTC's relay key includes a transient discovery revision. Bind the
// long-lived grant to the actual endpoint, peer and fallback instead.
fn identity(source: &Source, id: Uuid) -> [u8; 32] {
    match source {
        Source::Webrtc {
            endpoint,
            peer,
            uid,
            fallback,
            ..
        } => {
            let target = (
                endpoint,
                peer,
                uid,
                fallback.as_ref().map(|url| url.as_str()),
            );
            Sha256::new()
                .chain_update(id.as_bytes())
                .chain_update([4])
                .chain_update(serde_json::to_vec(&target).expect("serializable endpoint"))
                .finalize()
                .into()
        }
        _ => source.key(id),
    }
}

async fn selected(state: &AppState, printer: Uuid) -> ApiResult<Option<Source>> {
    Ok(
        of_printer(&state.pool, &state.cameras, printer, Purpose::Viewing)
            .await
            .map_err(internal("overlay camera"))?
            .filter(|source| source.kind() != Kind::Unsupported),
    )
}

pub(in crate::printers) async fn video_key(
    state: &AppState,
    printer: Uuid,
    id: Uuid,
) -> ApiResult<Option<[u8; 32]>> {
    Ok(selected(state, printer)
        .await?
        .map(|source| identity(&source, id)))
}

fn view(printer: &Printer) -> Option<super::View> {
    printer.external.shown_for(
        &printer.discovery,
        printer.model.as_deref(),
        &printer.address,
        printer.has_token,
    )
}

/// A snapshot-only selection uses the still revision. For live cameras
/// changing a secondary snapshot URL doesn't replace the shared video.
pub(in crate::printers) fn selection_revision(printer: &Printer) -> Option<Uuid> {
    let camera = view(printer)?;
    Some(camera.revision.unwrap_or(printer.external.camera_revision))
}

pub(in crate::printers) fn presentation(printer: &Printer) -> Option<Value> {
    let camera = view(printer)?;
    let mut result = json!({"kind": camera.kind});
    if camera.mjpeg_fallback {
        result["mjpeg_fallback"] = json!(true);
    }
    if let Some(orientation) = camera.orientation {
        result["orientation"] = orientation.transform(printer.camera_rotation);
    } else if let Some(rotation) = printer.camera_rotation {
        result["orientation"] = json!({"rotation": rotation, "flip_horizontal": false, "flip_vertical": false, "aspect_ratio": null});
    }
    Some(result)
}

#[derive(Deserialize)]
struct Options {
    #[serde(default)]
    fallback: bool,
}

pub(in crate::printers) fn routes() -> Router<AppState> {
    Router::new().route("/api/overlay/stream", get(stream))
}

async fn stream(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(rate): Query<Rate>,
    Query(options): Query<Options>,
    upgrade: WebSocketUpgrade,
) -> ApiResult {
    http::same_origin(&headers)?;
    Ok(upgrade
        .max_message_size(128)
        .max_frame_size(128)
        .on_upgrade(move |socket| serve(state, socket, rate, options)))
}

async fn serve(state: AppState, mut socket: WebSocket, rate: Rate, options: Options) {
    let Ok(Some(Ok(Message::Text(secret)))) = timeout(Duration::from_secs(5), socket.recv()).await
    else {
        return;
    };
    let Ok(grant) = overlays::video(&state, &secret).await else {
        return;
    };
    let Ok(Some(source)) = selected(&state, grant.printer).await else {
        return;
    };
    if grant.key != identity(&source, grant.id) {
        return;
    }
    let media = if options.fallback {
        source.fallback()
    } else {
        Some(source)
    };
    let relay = async {
        let viewer = media.map(|source| rate.apply(state.cameras.watch(&source)));
        http::relay(socket, viewer).await;
    };
    tokio::pin!(relay);
    // Don't poll the relay while revalidating, even if the client is slow.
    loop {
        let check = current(&state, &secret, &grant);
        if !matches!(timeout(RECHECK, check).await, Ok(Ok(true))) {
            return;
        }
        let remaining = grant.expires_at - numbers::float(Utc::now().timestamp_millis()) / 1000.;
        if remaining <= 0. {
            return;
        }
        tokio::select! {
            biased;
            () = sleep(RECHECK.min(Duration::from_secs_f64(remaining))) => {}
            () = &mut relay => return,
        }
    }
}

async fn current(state: &AppState, secret: &str, grant: &Video) -> ApiResult<bool> {
    let active = overlays::video(state, secret).await?;
    let key = video_key(state, grant.printer, grant.id).await?;
    Ok(active.id == grant.id && key.is_some_and(|k| grant.key == k))
}
