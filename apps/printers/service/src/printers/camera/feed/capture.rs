//! A snapshot may use a held picture. Layer captures and diagnostics need a new one.

use tokio::time::{Instant, timeout_at};

use super::{Bytes, Cameras, Failure, Piece, Source, Still, Viewer, WAIT};

impl Viewer {
    async fn next_picture(&mut self) -> Result<Still, Failure> {
        loop {
            match self.next().await {
                Some(Piece::Frame { .. }) => {}
                Some(Piece::Failed(failure)) => return Err(failure),
                None => return Err(Failure::Unreachable),
                Some(Piece::Codec(_) | Piece::Init(_)) => continue,
            }
            if let Some(still) = self.watch.feed.still() {
                return Ok(still);
            }
        }
    }
}

impl Cameras {
    /// Even when the key frame is too old for a new viewer, it can supply a still.
    pub(in crate::printers) async fn snapshot(&self, source: &Source) -> Result<Bytes, Failure> {
        let mut viewer = self.watch(source);
        let still = match viewer.watch.feed.still() {
            Some(still) => still,
            None => tokio::time::timeout(WAIT, viewer.next_picture())
                .await
                .map_err(|_elapsed| Failure::Unreachable)??,
        };
        still.picture().await.ok_or(Failure::Unsupported)
    }

    pub(in crate::printers::camera) async fn fresh_snapshot(
        &self,
        source: &Source,
        triggered: Instant,
    ) -> Option<Bytes> {
        timeout_at(triggered + WAIT, async {
            // Keep the camera open without retaining the full-rate viewer's head or queue.
            let watch = self.watch(source).watch;
            // Keep H.264 conversion bounded even if the caller disconnects.
            watch.feed.picture_after(triggered).await?.sample().await
        })
        .await
        .ok()?
    }

    /// Join the relay so testing an in-use device never competes for its socket or USB handle.
    pub(in crate::printers::camera) async fn probe(
        &self,
        source: &Source,
    ) -> Result<Still, &'static str> {
        let mut viewer = self.join(source, true);
        let result = tokio::time::timeout(WAIT, viewer.next_picture())
            .await
            .unwrap_or(Err(Failure::Unreachable));
        result.map_err(|failure| match failure {
            Failure::Unreachable if viewer.watch.feed.port_open() => "no_frame",
            _ => failure.code(),
        })
    }
}
