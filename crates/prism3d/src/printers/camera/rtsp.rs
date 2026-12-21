//! Reads an RTSP camera's H.264 video over TCP with retina, and passes it on as fragmented MP4. A
//! frame is sent when the next one arrives, since the next one's timestamp gives its duration.

use std::future::Future;
use std::sync::Arc;

use futures::StreamExt;
use retina::client::Credentials;
use retina::client::Demuxed;
use retina::client::PlayOptions;
use retina::client::Session;
use retina::client::SessionOptions;
use retina::client::SetupOptions;
use retina::codec::CodecItem;
use retina::codec::FrameFormat;
use rustls::ClientConfig;
use url::Url;

use super::WAIT;
use super::bambu;
use super::credentials;
use super::failure::Failure;
use super::failure::Problem;
use super::h264::Output;
use super::pieces::Feed;
use super::relay;
use super::relay::Relay;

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

/// The camera's first H.264 video, playing.
struct Playing {
    frames: Demuxed,
    index: usize,
    timescale: u32,
    /// The relay to a camera over TLS, which must outlive the session.
    _relay: Option<Relay>,
}

/// Where retina connects to a Bambu camera, after its TLS identity has been verified.
async fn dialled(url: &Url, tls: Arc<ClientConfig>, feed: &Feed) -> Result<(Url, Relay), Problem> {
    let host = url.host_str().unwrap_or_default();
    let port = url.port().unwrap_or(bambu::PORT);
    let relay = relay::open(host, port, tls, feed).await?;
    let local = Url::parse(&format!("rtsp://{}{}", relay.address, url.path()))
        .map_err(|error| Problem::new(Failure::Unreachable, format!("relay: {error}")))?;
    Ok((local, relay))
}

async fn play(url: &Url, bambu: Option<BambuLogin<'_>>, feed: &Feed) -> Result<Playing, Problem> {
    let (bare, relay, creds) = match bambu {
        Some(BambuLogin { tls, access_code }) => {
            let (local, relay) = dialled(url, tls, feed).await?;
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
    } = play(url, bambu, feed).await?;
    let mut announced = false;
    let mut output = Output::default();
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
        let elapsed = frame.timestamp().elapsed();
        let key = frame.is_random_access_point();
        output.finish(feed, elapsed)?;
        if !announced || frame.has_new_parameters() {
            if !key {
                // Nothing can be decoded before a key frame with these parameters.
                announced = false;
                continue;
            }
            output.announce(feed, frames.streams()[index].parameters(), timescale)?;
            announced = true;
        }
        output.hold(feed, elapsed, key, frame.into_data());
    }
}
