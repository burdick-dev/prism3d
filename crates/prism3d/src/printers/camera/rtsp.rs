//! Reads an RTSP camera's H.264 video over TCP with retina, and passes it on as fragmented MP4. A
//! frame is sent when the next one arrives, since the next one's timestamp gives its duration.

use std::future::Future;
use std::sync::Arc;

use bytes::Bytes;
use futures::StreamExt;
use retina::client::Credentials;
use retina::client::Demuxed;
use retina::client::PlayOptions;
use retina::client::Session;
use retina::client::SessionOptions;
use retina::client::SetupOptions;
use retina::codec::CodecItem;
use retina::codec::FrameFormat;
use retina::codec::ParametersRef;
use rustls::ClientConfig;
use url::Url;

use super::WAIT;
use super::bambu;
use super::credentials;
use super::failure::Failure;
use super::failure::Problem;
use super::fmp4;
use super::pieces::Feed;
use super::pieces::Keep;
use super::pieces::Piece;
use super::relay;
use super::relay::Relay;
use super::still;
use super::still::Still;

/// The most frames kept after a key frame for viewers yet to come. A camera that sends key frames
/// further apart than this makes a new viewer wait for the next one.
const KEPT_FRAMES: usize = 300;
/// The codec and the init segment, which a new viewer always gets first.
const PRELUDE: usize = 2;

pub(super) struct BambuLogin<'a> {
    pub tls: Arc<ClientConfig>,
    pub access_code: &'a str,
}

/// Reads the camera at `url` into `feed` until it fails, and says why.
pub(super) async fn read(url: &Url, feed: &Feed, bambu: Option<BambuLogin<'_>>) -> Failure {
    match stream(url, feed, bambu).await {
        Ok(()) => Failure::Unreachable,
        Err(problem) => problem.logged(url),
    }
}

/// Private and printer-reported addresses and replies don't belong in workshop logs.
pub(super) async fn private(url: &Url, feed: &Feed) -> Failure {
    match stream(url, feed, None).await {
        Ok(()) => Failure::Unreachable,
        Err(problem) => problem.failure,
    }
}

/// `step`, named `what` for the log, which must answer within `WAIT`.
async fn waited<T, E: std::fmt::Display>(
    what: &str,
    step: impl Future<Output = Result<T, E>>,
) -> Result<T, Problem> {
    match tokio::time::timeout(WAIT, step).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(Problem::new(
            Failure::Unreachable,
            format!("{what}: {error}"),
        )),
        Err(_) => Err(Problem::new(
            Failure::Unreachable,
            format!("{what}: no answer in {WAIT:?}"),
        )),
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
/// before any frame, and gives the parameters a snapshot decodes a key frame with.
fn announce(
    parameters: Option<ParametersRef<'_>>,
    timescale: u32,
    feed: &Feed,
) -> Result<Option<(Bytes, usize)>, Problem> {
    let Some(ParametersRef::Video(video)) = parameters else {
        return Err(Problem::new(Failure::Unsupported, "no video parameters"));
    };
    let entry = video
        .mp4_sample_entry()
        .build()
        .map_err(|error| Problem::new(Failure::Unsupported, error))?;
    let (width, height) = video.pixel_dimensions();
    let codec = serde_json::json!({
        "codec": video.rfc6381_codec(), "width": width, "height": height
    });
    feed.send(Piece::Codec(codec.to_string().into()), Keep::After(0));
    let init = fmp4::init(&entry, width, height, timescale);
    feed.send(Piece::Init(init.into()), Keep::After(1));
    Ok(still::parameters(video.extra_data()))
}

/// The camera's first H.264 video, playing.
struct Playing {
    frames: Demuxed,
    index: usize,
    timescale: u32,
    /// The relay to a camera over TLS, which must outlive the session.
    _relay: Option<Relay>,
}

/// Where retina connects to a Bambu camera, after its TLS identity has been verified.
async fn dialled(url: &Url, tls: Arc<ClientConfig>) -> Result<(Url, Relay), Problem> {
    let host = url.host_str().unwrap_or_default();
    let port = url.port().unwrap_or(bambu::PORT);
    let relay = relay::open(host, port, tls, Failure::Liveview).await?;
    let local = Url::parse(&format!("rtsp://{}{}", relay.address, url.path()))
        .map_err(|error| Problem::new(Failure::Unreachable, format!("relay: {error}")))?;
    Ok((local, relay))
}

async fn play(url: &Url, bambu: Option<BambuLogin<'_>>) -> Result<Playing, Problem> {
    let (bare, relay, creds) = match bambu {
        Some(BambuLogin { tls, access_code }) => {
            let (local, relay) = dialled(url, tls).await?;
            let login = Credentials {
                username: "bblp".to_string(),
                password: access_code.to_string(),
            };
            (local, Some(relay), Some(login))
        }
        None => {
            let (bare, user) = credentials(url);
            (
                bare,
                None,
                user.map(|(username, password)| Credentials { username, password }),
            )
        }
    };
    let options = SessionOptions::default()
        .creds(creds)
        .user_agent("Prism3D".to_string());
    let mut session = waited("DESCRIBE", Session::describe(bare, options)).await?;
    let index = session
        .streams()
        .iter()
        .position(|stream| stream.media() == "video" && stream.encoding_name() == "h264")
        .ok_or_else(|| {
            let offered: Vec<_> = session
                .streams()
                .iter()
                .map(|stream| format!("{}/{}", stream.media(), stream.encoding_name()))
                .collect();
            Problem::new(
                Failure::Unsupported,
                format!("no H.264 video; offers {offered:?}"),
            )
        })?;
    let timescale = session.streams()[index].clock_rate_hz();
    let setup = SetupOptions::default().frame_format(FrameFormat::MP4);
    waited("SETUP", session.setup(index, setup)).await?;
    let playing = waited("PLAY", session.play(PlayOptions::default())).await?;
    let frames = playing
        .demuxed()
        .map_err(|error| Problem::new(Failure::Unsupported, error))?;

    Ok(Playing {
        frames,
        index,
        timescale,
        _relay: relay,
    })
}

async fn stream(url: &Url, feed: &Feed, bambu: Option<BambuLogin<'_>>) -> Result<(), Problem> {
    let Playing {
        mut frames,
        index,
        timescale,
        _relay,
    } = play(url, bambu).await?;
    let mut announced = false;
    let mut pending: Option<Pending> = None;
    let mut sequence = 0u32;
    let mut kept = 0usize;
    let mut decoding = None;
    loop {
        let item = waited("the next frame", async {
            frames.next().await.ok_or("the stream ended")
        })
        .await?;
        let frame = match item {
            Ok(CodecItem::VideoFrame(frame)) => frame,
            Ok(_) => continue,
            Err(error) => return Err(Problem::new(Failure::Unreachable, error)),
        };
        let timestamp = frame.timestamp();
        let key = frame.is_random_access_point();
        if let Some(last) = pending.take() {
            // A frame shown before the one decoded ahead of it is a B-frame. The fragments carry
            // no composition offsets, so such a stream would play out of order.
            if timestamp.timestamp() < last.timestamp {
                return Err(Problem::new(
                    Failure::Unsupported,
                    "B-frames (reordered timestamps)",
                ));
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
            decoding = announce(frames.streams()[index].parameters(), timescale, feed)?;
            announced = true;
        }
        if key && let Some((parameters, length)) = &decoding {
            feed.keep_still(Still::H264 {
                parameters: parameters.clone(),
                length: *length,
                frame: Bytes::copy_from_slice(frame.data()),
            });
        }
        pending = Some(Pending {
            timestamp: timestamp.timestamp(),
            decode_time: u64::try_from(timestamp.elapsed()).unwrap_or(0),
            key,
            data: frame.into_data(),
        });
    }
}
