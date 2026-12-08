//! The open cameras. Each is read once into a feed that every viewer shares; a new viewer starts
//! from what the feed keeps (an RTSP camera's codec, init segment, and frames since the last key
//! frame, or an MJPEG camera's last frame). A camera is closed a while after its last viewer leaves.

use std::collections::HashMap;
use std::hash::DefaultHasher;
use std::hash::Hash;
use std::hash::Hasher;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use bytes::Bytes;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::AbortHandle;
use url::Url;

use super::Kind;
use super::WAIT;
use super::chamber;
use super::failure::Failure;
use super::kind;
use super::mjpeg;
use super::rtsp;

/// How many pieces a viewer may fall behind before it skips to the next key frame.
const BEHIND: usize = 256;

#[derive(Clone, Debug)]
pub enum Piece {
    /// The stream's codec and frame size, as JSON for the browser.
    Codec(Arc<str>),
    /// The fragmented MP4 init segment.
    Init(Bytes),
    /// A frame: an MP4 fragment, or a JPEG. A viewer can start at a key frame.
    Frame { bytes: Bytes, key: bool },
    /// The camera could not be watched. Nothing follows.
    Failed(Failure),
}

/// What a feed keeps of a piece for viewers yet to come.
pub enum Keep {
    /// The first `n` pieces kept so far, then this one.
    After(usize),
    /// Everything kept so far, then this one.
    Appended,
    /// Only the first `n` pieces kept so far: viewers yet to come wait for the next key frame.
    First(usize),
}

pub struct Feed {
    sender: broadcast::Sender<Piece>,
    head: Mutex<Vec<Piece>>,
}

impl Feed {
    pub fn new(sender: broadcast::Sender<Piece>) -> Self {
        Self {
            sender,
            head: Mutex::new(Vec::new()),
        }
    }

    pub fn send(&self, piece: Piece, keep: Keep) {
        let mut head = self.head.lock().expect("camera feed");
        match keep {
            Keep::After(n) => {
                head.truncate(n);
                head.push(piece.clone());
            }
            Keep::Appended => head.push(piece.clone()),
            Keep::First(n) => head.truncate(n),
        }
        // No receivers is fine: the camera lingers a while after its last viewer.
        let _ = self.sender.send(piece);
    }

    /// Whether the camera has sent a frame that a new viewer would start from.
    fn showing(&self) -> bool {
        let head = self.head.lock().expect("camera feed");
        head.iter()
            .any(|piece| matches!(piece, Piece::Frame { .. }))
    }

    /// What a viewer starts from and the pieces after it, taken together so none is missed.
    fn subscribe(&self) -> (Vec<Piece>, broadcast::Receiver<Piece>) {
        let head = self.head.lock().expect("camera feed");
        (head.clone(), self.sender.subscribe())
    }
}

/// One person watching a camera.
pub struct Viewer {
    head: std::vec::IntoIter<Piece>,
    receiver: broadcast::Receiver<Piece>,
    /// Skipping frames until a key frame, after joining mid-way or falling behind.
    waiting: bool,
    done: bool,
    _watch: Watch,
}

impl Viewer {
    /// The next piece to pass on, or `None` once the camera has failed.
    pub async fn next(&mut self) -> Option<Piece> {
        if self.done {
            return None;
        }
        let piece = match self.head.next() {
            Some(piece) => piece,
            None => self.receive().await?,
        };
        self.done = matches!(piece, Piece::Failed(_));
        Some(piece)
    }

    async fn receive(&mut self) -> Option<Piece> {
        loop {
            match self.receiver.recv().await {
                Ok(Piece::Frame { key: false, .. }) if self.waiting => {}
                Ok(piece) => {
                    self.waiting &= !matches!(piece, Piece::Frame { .. });
                    return Some(piece);
                }
                Err(RecvError::Lagged(_)) => self.waiting = true,
                Err(RecvError::Closed) => return None,
            }
        }
    }
}

/// The cameras open now, by address.
#[derive(Clone)]
pub struct Cameras(Arc<Inner>);

struct Inner {
    open: Mutex<HashMap<String, Open>>,
    linger: Duration,
    /// Without an overall timeout, which would cut an MJPEG stream short.
    http: reqwest::Client,
    /// The port every Bambu printer's camera is reached on, in place of its model's own.
    bambu_port: Option<u16>,
    /// Why each camera last failed, for an image that cannot say, by a digest of its address so
    /// the address's secrets are not kept.
    failures: Mutex<HashMap<u64, Failure>>,
}

struct Open {
    feed: Arc<Feed>,
    viewers: usize,
    /// Counts the lingers armed, so only the one armed by the latest leave may close the camera.
    lingers: u64,
    task: AbortHandle,
}

impl Cameras {
    /// Cameras that stay open for `linger` after their last viewer leaves, so a person who
    /// closes and reopens the camera does not wait for it to connect again.
    pub fn new(linger: Duration) -> Self {
        Self::reaching(linger, None)
    }

    /// Cameras as `new` gives them, but reaching every Bambu printer's camera, of either kind, on
    /// `bambu_port`, as a test's fake printer serves it.
    pub fn with_bambu_port(linger: Duration, bambu_port: u16) -> Self {
        Self::reaching(linger, Some(bambu_port))
    }

    fn reaching(linger: Duration, bambu_port: Option<u16>) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(WAIT)
            .build()
            .unwrap_or_default();
        Self(Arc::new(Inner {
            open: Mutex::new(HashMap::new()),
            linger,
            bambu_port,
            http,
            failures: Mutex::new(HashMap::new()),
        }))
    }

    /// The port every Bambu printer's camera is reached on, in place of its model's own.
    pub fn bambu_port(&self) -> Option<u16> {
        self.0.bambu_port
    }

    /// Starts watching the camera at `url`, opening it if nobody is watching it yet.
    pub fn watch(&self, url: &Url) -> Viewer {
        let key = url.as_str().to_string();
        let feed = {
            let mut open = self.0.open.lock().expect("open cameras");
            let entry = open
                .entry(key.clone())
                .or_insert_with(|| self.open(key.clone(), url.clone()));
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
            _watch: Watch {
                cameras: self.clone(),
                key,
                feed,
            },
        }
    }

    /// Why the camera at `url` last failed, unless it is showing frames now. Opening it again
    /// does not forget why, so a viewer whose image failed still learns why after another opens it.
    pub fn failure(&self, url: &Url) -> Option<Failure> {
        let open = self.0.open.lock().expect("open cameras");
        if open
            .get(url.as_str())
            .is_some_and(|entry| entry.feed.showing())
        {
            return None;
        }
        drop(open);
        let failures = self.0.failures.lock().expect("camera failures");
        failures.get(&digest(url)).copied()
    }

    fn open(&self, key: String, url: Url) -> Open {
        let (sender, _) = broadcast::channel(BEHIND);
        let feed = Arc::new(Feed::new(sender));
        let cameras = self.clone();
        let reading = feed.clone();
        let task = tokio::spawn(async move {
            let failure = match kind(&url) {
                Kind::Rtsp => rtsp::read(&url, &reading).await,
                Kind::Mjpeg if url.scheme() == super::bambu::CHAMBER_SCHEME => {
                    chamber::read(&url, &reading).await
                }
                Kind::Mjpeg => mjpeg::read(&cameras.0.http, &url, &reading).await,
                Kind::Unsupported => Failure::Unsupported,
            };
            let failures = &cameras.0.failures;
            failures
                .lock()
                .expect("camera failures")
                .insert(digest(&url), failure);
            reading.send(Piece::Failed(failure), Keep::After(0));
            cameras.close(&key, &reading, |_| true);
        });
        Open {
            feed,
            viewers: 0,
            lingers: 0,
            task: task.abort_handle(),
        }
    }

    /// Forgets the camera at `key` if it is still `feed` and `ready` agrees, and stops reading it.
    fn close(&self, key: &str, feed: &Arc<Feed>, ready: impl FnOnce(&Open) -> bool) {
        let mut open = self.0.open.lock().expect("open cameras");
        let current = open
            .get(key)
            .is_some_and(|entry| Arc::ptr_eq(&entry.feed, feed) && ready(entry));
        if current && let Some(entry) = open.remove(key) {
            entry.task.abort();
        }
    }
}

/// What a camera's failure is kept by.
fn digest(url: &Url) -> u64 {
    let mut hasher = DefaultHasher::new();
    url.as_str().hash(&mut hasher);
    hasher.finish()
}

/// Counts a viewer while it lives, and starts the linger when the last one leaves.
struct Watch {
    cameras: Cameras,
    key: String,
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
        entry.lingers += 1;
        let armed = entry.lingers;
        let cameras = self.cameras.clone();
        let key = self.key.clone();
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
    use super::*;

    /// Cameras with one open at `url` that reads nothing, so only viewers decide when it closes.
    fn open_camera(linger: Duration, url: &Url) -> (Cameras, Arc<Feed>) {
        let cameras = Cameras::new(linger);
        let (sender, _) = broadcast::channel(BEHIND);
        let feed = Arc::new(Feed::new(sender));
        let task = tokio::spawn(std::future::pending::<()>()).abort_handle();
        let entry = Open {
            feed: feed.clone(),
            viewers: 0,
            lingers: 0,
            task,
        };
        cameras
            .0
            .open
            .lock()
            .unwrap()
            .insert(url.to_string(), entry);
        (cameras, feed)
    }

    fn is_open(cameras: &Cameras, url: &Url) -> bool {
        cameras.0.open.lock().unwrap().contains_key(url.as_str())
    }

    fn failed(cameras: &Cameras, url: &Url, failure: Failure) {
        let mut failures = cameras.0.failures.lock().unwrap();
        failures.insert(digest(url), failure);
    }

    #[tokio::test]
    async fn why_a_camera_failed_outlasts_opening_it_again() {
        let url = Url::parse("http://maker:s3cret@127.0.0.1:9/webcam/webrtc").unwrap();
        let cameras = Cameras::new(Duration::from_secs(10));
        failed(&cameras, &url, Failure::Page);
        // Another viewer opens it; this test does not yield, so the camera is not read yet.
        let _viewer = cameras.watch(&url);
        assert_eq!(cameras.failure(&url), Some(Failure::Page));
    }

    #[tokio::test]
    async fn a_camera_showing_frames_has_not_failed() {
        let url = Url::parse("http://maker:s3cret@camera/webcam/webrtc").unwrap();
        let (cameras, feed) = open_camera(Duration::from_secs(10), &url);
        failed(&cameras, &url, Failure::Page);
        assert_eq!(cameras.failure(&url), Some(Failure::Page));
        let frame = Piece::Frame {
            bytes: Bytes::from_static(b"jpeg"),
            key: true,
        };
        feed.send(frame, Keep::After(0));
        assert_eq!(cameras.failure(&url), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_camera_stays_open_for_the_whole_linger_after_its_latest_viewer_leaves() {
        let url = Url::parse("rtsp://camera/stream").unwrap();
        let (cameras, _feed) = open_camera(Duration::from_secs(10), &url);
        drop(cameras.watch(&url));
        tokio::time::sleep(Duration::from_secs(5)).await;
        drop(cameras.watch(&url));
        // The first leave's linger ends here; the second one's does not.
        tokio::time::sleep(Duration::from_secs(6)).await;
        assert!(is_open(&cameras, &url));
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert!(!is_open(&cameras, &url));
    }
}
