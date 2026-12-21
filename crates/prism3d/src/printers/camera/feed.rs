//! The open cameras. Each is read once into a feed that every viewer shares; a new viewer starts
//! from what the feed keeps (an RTSP camera's codec, init segment, and frames since the last key
//! frame, or an MJPEG camera's last frame). A camera is closed a while after its last viewer leaves.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use bytes::Bytes;
use tokio::task::AbortHandle;
use uuid::Uuid;

use super::WAIT;
use super::failure::Failure;
use super::pieces::Feed;
use super::pieces::Keep;
use super::pieces::Piece;
use super::queue::Read;
use super::queue::Reader;
use super::source::Key;
use super::source::Source;
use super::still::Still;
use crate::BambuTrust;

/// One person watching a camera.
pub struct Viewer {
    head: std::vec::IntoIter<Piece>,
    receiver: Reader,
    /// Skipping frames until a key frame, after joining mid-way or falling behind.
    waiting: bool,
    done: bool,
    watch: Watch,
}

impl Viewer {
    /// The next piece to pass on, or `None` once the camera has failed.
    pub async fn next(&mut self) -> Option<Piece> {
        if self.done {
            return None;
        }
        let piece = match self.head.next() {
            Some(piece) => piece,
            None => self.receive().await,
        };
        self.done = matches!(piece, Piece::Failed(_));
        Some(piece)
    }

    /// The camera's newest picture: the one it already holds, or else the first it sends. A
    /// camera with key frames far apart can hold one that a new viewer could not start from.
    /// A camera that failed is forgotten, so a viewer of one starts a new feed with none.
    async fn still(&mut self) -> Result<Still, Failure> {
        if let Some(still) = self.watch.feed.still() {
            return Ok(still);
        }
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

    async fn receive(&mut self) -> Piece {
        loop {
            match self.receiver.read().await {
                Read::Piece(Piece::Frame { key: false, .. }) if self.waiting => {}
                Read::Piece(piece) => {
                    self.waiting &= !matches!(piece, Piece::Frame { .. });
                    return piece;
                }
                Read::Skipped => self.waiting = true,
            }
        }
    }
}

/// The cameras open now, by connection target.
#[derive(Clone)]
pub struct Cameras(Arc<Inner>);

struct Inner {
    open: Mutex<HashMap<Key, Open>>,
    linger: Duration,
    fixture: Option<std::net::SocketAddr>,
    /// The port every Bambu printer's camera is reached on, in place of its model's own.
    bambu_port: Option<u16>,
    bambu_trust: BambuTrust,
    salt: Uuid,
    /// Why each camera last failed, for an image that cannot say.
    failures: Mutex<HashMap<Key, Failure>>,
}

struct Open {
    feed: Arc<Feed>,
    viewers: usize,
    /// Private and automatically discovered feeds only run while watched.
    no_linger: bool,
    /// Counts the lingers armed, so only the one armed by the latest leave may close the camera.
    lingers: u64,
    task: AbortHandle,
}

impl Cameras {
    /// Cameras that stay open for `linger` after their last viewer leaves, so a person who
    /// closes and reopens the camera does not wait for it to connect again.
    pub fn new(linger: Duration) -> Self {
        Self::reaching(linger, None, BambuTrust::default(), None)
    }

    /// An in-process fixture may resolve camera.invalid on exactly its
    /// listener port. No environment variable or request can enable this.
    pub fn with_fixture(linger: Duration, address: std::net::SocketAddr) -> Self {
        assert!(address.ip().is_loopback());
        Self::reaching(linger, None, BambuTrust::default(), Some(address))
    }

    /// Cameras as `new` gives them, but reaching every Bambu printer's camera, of either kind, on
    /// `bambu_port`, as a test's fake printer serves it.
    pub fn with_bambu_port(linger: Duration, bambu_port: u16) -> Self {
        Self::reaching(linger, Some(bambu_port), BambuTrust::default(), None)
    }

    /// A camera registry sharing `trust` with the printer sessions. It starts without any
    /// feeds or failures from the previous trust policy.
    #[must_use]
    pub fn trusting_bambu(self, trust: BambuTrust) -> Self {
        Self::reaching(self.0.linger, self.0.bambu_port, trust, self.0.fixture)
    }

    fn reaching(
        linger: Duration,
        bambu_port: Option<u16>,
        bambu_trust: BambuTrust,
        fixture: Option<std::net::SocketAddr>,
    ) -> Self {
        Self(Arc::new(Inner {
            open: Mutex::new(HashMap::new()),
            linger,
            bambu_port,
            bambu_trust,
            fixture,
            salt: Uuid::new_v4(),
            failures: Mutex::new(HashMap::new()),
        }))
    }

    /// The port every Bambu printer's camera is reached on, in place of its model's own.
    pub(super) fn bambu_port(&self) -> Option<u16> {
        self.0.bambu_port
    }

    /// Starts watching `source`, opening it if nobody is watching it yet.
    pub(super) fn watch(&self, source: &Source) -> Viewer {
        let key = source.key(self.0.salt);
        let feed = {
            let mut open = self.0.open.lock().expect("open cameras");
            let entry = open
                .entry(key)
                .or_insert_with(|| self.open(key, source.clone()));
            entry.viewers += 1;
            entry.feed.clone()
        };
        let (head, receiver) = feed.subscribe();
        let waiting = !head
            .iter()
            .any(|piece| matches!(piece, Piece::Frame { key: true, .. }));
        Viewer {
            head: head.into_iter(),
            receiver,
            waiting,
            done: false,
            watch: Watch {
                cameras: self.clone(),
                key,
                feed,
            },
        }
    }

    /// The camera's newest picture as a JPEG, opening the camera for a moment if nobody is
    /// watching it. An H.264 camera's newest key frame is decoded.
    pub(in crate::printers) async fn snapshot(&self, source: &Source) -> Result<Bytes, Failure> {
        let mut viewer = self.watch(source);
        let still = tokio::time::timeout(WAIT, viewer.still())
            .await
            .map_err(|_| Failure::Unreachable)??;
        tokio::task::spawn_blocking(move || still.jpeg())
            .await
            .ok()
            .flatten()
            .ok_or(Failure::Unsupported)
    }

    /// Why `source` last failed, unless it is showing frames now. Opening it again
    /// does not forget why, so a viewer whose image failed still learns why after another opens it.
    pub(super) fn failure(&self, source: &Source) -> Option<Failure> {
        let key = source.key(self.0.salt);
        let open = self.0.open.lock().expect("open cameras");
        if open.get(&key).is_some_and(|entry| entry.feed.showing()) {
            return None;
        }
        drop(open);
        let failures = self.0.failures.lock().expect("camera failures");
        failures.get(&key).copied()
    }

    fn open(&self, key: Key, source: Source) -> Open {
        let feed = Arc::new(Feed::new());
        let cameras = self.clone();
        let reading = feed.clone();
        let private = matches!(source, Source::Buddy { .. });
        let no_linger = private || source.discovered() || source.kind() == super::Kind::Snapshot;
        let task = tokio::spawn(async move {
            let failure = source
                .read(cameras.0.fixture, &cameras.0.bambu_trust, &reading)
                .await;
            if !private {
                cameras
                    .0
                    .failures
                    .lock()
                    .expect("camera failures")
                    .insert(key, failure);
            }
            reading.send(Piece::Failed(failure), Keep::After(0));
            cameras.close(&key, &reading, |_| true);
        });
        Open {
            feed,
            viewers: 0,
            no_linger,
            lingers: 0,
            task: task.abort_handle(),
        }
    }

    /// Forgets the camera at `key` if it is still `feed` and `ready` agrees, and stops reading it.
    fn close(&self, key: &Key, feed: &Arc<Feed>, ready: impl FnOnce(&Open) -> bool) {
        let mut open = self.0.open.lock().expect("open cameras");
        let current = open
            .get(key)
            .is_some_and(|entry| Arc::ptr_eq(&entry.feed, feed) && ready(entry));
        if current && let Some(entry) = open.remove(key) {
            entry.task.abort();
        }
    }
}

/// Counts a viewer while it lives, and starts the linger when the last one leaves.
struct Watch {
    cameras: Cameras,
    key: Key,
    feed: Arc<Feed>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let mut open = self.cameras.0.open.lock().expect("open cameras");
        let Some(entry) = open.get_mut(&self.key) else {
            return;
        };
        if !Arc::ptr_eq(&entry.feed, &self.feed) {
            return;
        }
        entry.viewers -= 1;
        if entry.viewers > 0 {
            return;
        }
        if entry.no_linger {
            entry.task.abort();
            open.remove(&self.key);
            return;
        }
        entry.lingers += 1;
        let armed = entry.lingers;
        let cameras = self.cameras.clone();
        let key = self.key;
        let feed = self.feed.clone();
        tokio::spawn(async move {
            tokio::time::sleep(cameras.0.linger).await;
            cameras.close(&key, &feed, |entry| {
                entry.viewers == 0 && entry.lingers == armed
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use url::Url;

    use super::*;

    fn entered(address: &str) -> Source {
        let url = Url::parse(address).unwrap();
        Source::Entered(url.clone(), crate::printers::camera::kind(&url))
    }

    /// Cameras with one open `source` that reads nothing, so only viewers decide when it closes.
    fn open_camera(linger: Duration, source: &Source) -> (Cameras, Arc<Feed>) {
        let cameras = Cameras::new(linger);
        let feed = Arc::new(Feed::new());
        let task = tokio::spawn(std::future::pending::<()>()).abort_handle();
        let entry = Open {
            feed: feed.clone(),
            viewers: 0,
            no_linger: false,
            lingers: 0,
            task,
        };
        cameras
            .0
            .open
            .lock()
            .unwrap()
            .insert(source.key(cameras.0.salt), entry);
        (cameras, feed)
    }

    fn is_open(cameras: &Cameras, source: &Source) -> bool {
        cameras
            .0
            .open
            .lock()
            .unwrap()
            .contains_key(&source.key(cameras.0.salt))
    }

    fn failed(cameras: &Cameras, source: &Source, failure: Failure) {
        let mut failures = cameras.0.failures.lock().unwrap();
        failures.insert(source.key(cameras.0.salt), failure);
    }

    #[tokio::test]
    async fn why_a_camera_failed_outlasts_opening_it_again() {
        let source = entered("http://maker:s3cret@127.0.0.1:9/webcam/webrtc");
        let cameras = Cameras::new(Duration::from_secs(10));
        failed(&cameras, &source, Failure::Page);
        // Another viewer opens it; this test does not yield, so the camera is not read yet.
        let _viewer = cameras.watch(&source);
        assert_eq!(cameras.failure(&source), Some(Failure::Page));
    }

    #[tokio::test]
    async fn a_camera_showing_frames_has_not_failed() {
        let source = entered("http://maker:s3cret@camera/webcam/webrtc");
        let (cameras, feed) = open_camera(Duration::from_secs(10), &source);
        failed(&cameras, &source, Failure::Page);
        assert_eq!(cameras.failure(&source), Some(Failure::Page));
        let frame = Piece::Frame {
            bytes: Bytes::from_static(b"jpeg"),
            key: true,
        };
        feed.send(frame, Keep::After(0));
        assert_eq!(cameras.failure(&source), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_snapshot_gives_the_picture_a_camera_holds_without_waiting_for_its_next_frame() {
        let source = entered("rtsp://camera/stream");
        let (cameras, feed) = open_camera(Duration::from_secs(10), &source);
        let jpeg = Bytes::from_static(b"\xff\xd8 held");
        // Held, though no frame a new viewer could start from has been sent.
        feed.keep_still(Still::Jpeg(jpeg.clone()));
        assert_eq!(cameras.snapshot(&source).await, Ok(jpeg));
    }

    #[tokio::test(start_paused = true)]
    async fn a_camera_stays_open_for_the_whole_linger_after_its_latest_viewer_leaves() {
        let source = entered("rtsp://camera/stream");
        let (cameras, _feed) = open_camera(Duration::from_secs(10), &source);
        drop(cameras.watch(&source));
        tokio::time::sleep(Duration::from_secs(5)).await;
        drop(cameras.watch(&source));
        // The first leave's linger ends here; the second one's does not.
        tokio::time::sleep(Duration::from_secs(6)).await;
        assert!(is_open(&cameras, &source));
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert!(!is_open(&cameras, &source));
    }
}
