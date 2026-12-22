//! A cap is local to one response. Leave the shared reader, snapshots and
//! original-rate viewers alone, including all interdependent H.264 fragments.

use std::time::Duration;

use serde::Deserialize;
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until};

use super::super::pieces::Latest;
use super::{Failure, Piece, Still, Viewer, Watch};
use crate::printers::camera_preferences::valid_limit;

#[derive(Default, Deserialize)]
pub(in crate::printers::camera) struct Rate {
    #[serde(default, deserialize_with = "limit")]
    fps: Option<u8>,
}

fn limit<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<u8>, D::Error> {
    let fps = u8::deserialize(input)?;
    if valid_limit(fps) {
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
    async fn fresh(&mut self) -> Result<Still, Failure> {
        loop {
            // A deadline alone must never repeat the last frame on a slow camera.
            self.latest
                .changed()
                .await
                .map_err(|_| Failure::Unreachable)?;
            // Never delay a disconnect. At the deadline take the newest available picture.
            if self.due > Instant::now() {
                tokio::select! {
                    () = sleep_until(self.due) => {}
                    _ = self.latest.wait_for(|state| state.failure.is_some()) => {}
                }
            }
            let latest = self.latest.borrow_and_update();
            if let Some(failure) = latest.failure {
                return Err(failure);
            }
            // The snapshot cache can hold an old key frame indefinitely.
            // Match the browser's two-second live playback window.
            if let Some((received, still)) = &latest.picture
                && received.elapsed() <= Duration::from_secs(2)
            {
                return Ok(still.clone());
            }
        }
    }

    async fn next(&mut self) -> Option<Piece> {
        if self.done {
            return None;
        }
        let result = match self.fresh().await {
            Ok(still) => still.picture().await.ok_or(Failure::Unsupported),
            Err(failure) => Err(failure),
        };
        match result {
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
