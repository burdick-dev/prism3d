//! A cap is local to one response. Leave the shared reader, snapshots and
//! original-rate viewers alone, including all interdependent H.264 fragments.

use std::time::Duration;

use printer_service::valid_camera_frame_rate;
use serde::Deserialize;
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until, timeout_at};

use super::super::pieces::Latest;
use super::{Failure, Piece, Still, Viewer, Watch};

const MAX_AGE: Duration = Duration::from_secs(2);

#[derive(Default, Deserialize)]
pub(in crate::printers::camera) struct Rate {
    #[serde(default, deserialize_with = "limit")]
    fps: Option<u8>,
}

fn limit<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<u8>, D::Error> {
    let fps = u8::deserialize(input)?;
    if valid_camera_frame_rate(fps) {
        Ok(Some(fps))
    } else {
        Err(serde::de::Error::custom("unsupported frame rate"))
    }
}

pub(in crate::printers::camera) enum Playback {
    Original(Viewer),
    Limited(Sampled),
}

impl Rate {
    pub fn apply(self, viewer: Viewer) -> Playback {
        let Some(fps) = self.fps else {
            return Playback::Original(viewer);
        };
        // Drop the full-rate queue subscription; keep only the lifetime guard.
        Playback::Limited(Sampled {
            latest: viewer.watch.feed.pictures(),
            _watch: viewer.watch,
            period: Duration::from_secs(1) / u32::from(fps),
            due: Instant::now(),
            done: false,
        })
    }
}

impl Playback {
    pub async fn next(&mut self) -> Option<Piece> {
        match self {
            Self::Original(viewer) => viewer.next().await,
            Self::Limited(viewer) => viewer.next().await,
        }
    }
}

pub(in crate::printers::camera) struct Sampled {
    _watch: Watch,
    latest: watch::Receiver<Latest>,
    period: Duration,
    due: Instant,
    done: bool,
}

impl Sampled {
    async fn fresh(&mut self) -> Result<bytes::Bytes, Failure> {
        loop {
            // A deadline alone must never repeat the last frame on a slow camera.
            self.latest
                .changed()
                .await
                .map_err(|_closed| Failure::Unreachable)?;
            // Never delay a disconnect. At the deadline take the newest available picture.
            if self.due > Instant::now() {
                tokio::select! {
                    () = sleep_until(self.due) => {}
                    _ = self.latest.wait_for(|state| state.failure.is_some()) => {}
                }
            }
            let Some((received, still)) = self.current()? else {
                continue;
            };
            // Don't replay stale work after contention for a conversion slot.
            let expires = received + MAX_AGE;
            if expires > Instant::now()
                && let Ok(bytes) = timeout_at(expires, still.sample()).await
                && expires > Instant::now()
            {
                return bytes.ok_or(Failure::Unsupported);
            }
        }
    }

    fn current(&mut self) -> Result<Option<(Instant, Still)>, Failure> {
        let latest = self.latest.borrow_and_update();
        match latest.failure {
            Some(failure) => Err(failure),
            None => Ok(latest.picture.clone()),
        }
    }

    async fn next(&mut self) -> Option<Piece> {
        if self.done {
            return None;
        }
        match self.fresh().await {
            Ok(bytes) => {
                self.due = Instant::now() + self.period;
                Some(Piece::Frame { bytes, key: true })
            }
            Err(failure) => {
                self.done = true;
                Some(Piece::Failed(failure))
            }
        }
    }
}
