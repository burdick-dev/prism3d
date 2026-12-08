//! Reads an RTSP camera's H.264 video over TCP with retina, and passes it on as fragmented MP4. A
//! frame is sent when the next one arrives, since the next one's timestamp gives its duration.

use std::future::Future;

use futures::StreamExt;
use retina::client::Credentials;
use retina::client::PlayOptions;
use retina::client::Session;
use retina::client::SessionOptions;
use retina::client::SetupOptions;
use retina::codec::CodecItem;
use retina::codec::FrameFormat;
use retina::codec::ParametersRef;
use url::Url;

use super::WAIT;
use super::credentials;
use super::feed::Failure;
use super::feed::Feed;
use super::feed::Keep;
use super::feed::Piece;
use super::fmp4;

/// The most frames kept after a key frame for viewers yet to come. A camera that sends key frames
/// further apart than this makes a new viewer wait for the next one.
const KEPT_FRAMES: usize = 300;
/// The codec and the init segment, which a new viewer always gets first.
const PRELUDE: usize = 2;

/// Reads the camera at `url` into `feed` until it fails, and says why.
pub(super) async fn read(url: &Url, feed: &Feed) -> Failure {
    match stream(url, feed).await {
        Ok(()) => Failure::Unreachable,
        Err(failure) => failure,
    }
}

async fn waited<T, E>(step: impl Future<Output = Result<T, E>>) -> Result<T, Failure> {
    match tokio::time::timeout(WAIT, step).await {
        Ok(Ok(value)) => Ok(value),
        _ => Err(Failure::Unreachable),
    }
}

/// A frame waiting for the next one, which gives its duration.
struct Pending {
    timestamp: i64,
    decode_time: u64,
    key: bool,
    data: Vec<u8>,
}

/// Sends the codec and the init segment for the stream's current parameters, which a viewer needs
/// before any frame.
fn announce(
    parameters: Option<ParametersRef<'_>>,
    timescale: u32,
    feed: &Feed,
) -> Result<(), Failure> {
    let Some(ParametersRef::Video(video)) = parameters else {
        return Err(Failure::Unsupported);
    };
    let entry = video
        .mp4_sample_entry()
        .build()
        .map_err(|_| Failure::Unsupported)?;
    let (width, height) = video.pixel_dimensions();
    let codec = serde_json::json!({
        "codec": video.rfc6381_codec(), "width": width, "height": height
    });
    feed.send(Piece::Codec(codec.to_string().into()), Keep::After(0));
    let init = fmp4::init(&entry, width, height, timescale);
    feed.send(Piece::Init(init.into()), Keep::After(1));
    Ok(())
}

async fn stream(url: &Url, feed: &Feed) -> Result<(), Failure> {
    let (bare, user) = credentials(url);
    let creds = user.map(|(username, password)| Credentials { username, password });
    let options = SessionOptions::default()
        .creds(creds)
        .user_agent("Prism3D".to_string());
    let mut session = waited(Session::describe(bare, options)).await?;
    let index = session
        .streams()
        .iter()
        .position(|stream| stream.media() == "video" && stream.encoding_name() == "h264")
        .ok_or(Failure::Unsupported)?;
    let timescale = session.streams()[index].clock_rate_hz();
    let setup = SetupOptions::default().frame_format(FrameFormat::MP4);
    waited(session.setup(index, setup)).await?;
    let playing = waited(session.play(PlayOptions::default())).await?;
    let mut frames = playing.demuxed().map_err(|_| Failure::Unsupported)?;

    let mut announced = false;
    let mut pending: Option<Pending> = None;
    let mut sequence = 0u32;
    let mut kept = 0usize;
    loop {
        let item = waited(async { frames.next().await.ok_or(()) }).await?;
        let Ok(CodecItem::VideoFrame(frame)) = item else {
            if item.is_err() {
                return Err(Failure::Unreachable);
            }
            continue;
        };
        let timestamp = frame.timestamp();
        let key = frame.is_random_access_point();
        if let Some(last) = pending.take() {
            // A frame shown before the one decoded ahead of it is a B-frame. The fragments carry
            // no composition offsets, so such a stream would play out of order.
            if timestamp.timestamp() < last.timestamp {
                return Err(Failure::Unsupported);
            }
            let duration = u32::try_from(timestamp.timestamp() - last.timestamp)
                .unwrap_or(1)
                .max(1);
            sequence = sequence.wrapping_add(1);
            let bytes = fmp4::fragment(sequence, last.decode_time, duration, last.key, &last.data);
            let keep = match (last.key, kept < KEPT_FRAMES) {
                (true, _) => Keep::After(PRELUDE),
                (false, true) => Keep::Appended,
                (false, false) => Keep::First(PRELUDE),
            };
            kept = if last.key { 1 } else { kept + 1 };
            feed.send(
                Piece::Frame {
                    bytes: bytes.into(),
                    key: last.key,
                },
                keep,
            );
        }
        if !announced || frame.has_new_parameters() {
            if !key {
                // Nothing can be decoded before a key frame with these parameters.
                announced = false;
                continue;
            }
            announce(frames.streams()[index].parameters(), timescale, feed)?;
            announced = true;
        }
        pending = Some(Pending {
            timestamp: timestamp.timestamp(),
            decode_time: u64::try_from(timestamp.elapsed()).unwrap_or(0),
            key,
            data: frame.into_data(),
        });
    }
}
