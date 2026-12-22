//! What a camera sends, and what its feed keeps of it: the head a new viewer starts from, and the
//! pieces its viewers have yet to read, each within a byte budget.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bytes::Bytes;
use tokio::sync::watch;
use tokio::time::Instant;

use super::failure::Failure;
use super::queue::Queue;
use super::queue::Reader;
use super::queue::size;
use super::still::Still;

/// The bytes a feed keeps for viewers that have not read them yet. A viewer that falls further
/// behind skips to the newest key frame. A JPEG frame can be up to 8 MiB, and the newest is always
/// kept, so this holds a few such frames, or several seconds of H.264.
const BUDGET: usize = 32 * 1024 * 1024;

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

/// A camera's pieces, each read by every viewer, and the head a new viewer starts from. The head
/// and the pieces not yet read are each kept within `BUDGET`.
pub struct Feed {
    queue: Arc<Queue>,
    head: Mutex<Vec<Piece>>,
    /// Limited viewers want only the latest independent frame, never a backlog.
    latest: watch::Sender<Latest>,
    /// A Bambu connection got as far as TCP. A subsequent timeout is not a closed port.
    connected: AtomicBool,
}

#[derive(Default)]
pub(super) struct Latest {
    /// Poll start for freshness checks, distinct from delivery time for rate-limited viewers.
    started: Option<Instant>,
    pub picture: Option<(Instant, Still)>,
    pub failure: Option<Failure>,
}

impl Feed {
    pub fn new() -> Self {
        Self {
            queue: Queue::new(BUDGET),
            head: Mutex::new(Vec::new()),
            latest: watch::Sender::default(),
            connected: AtomicBool::new(false),
        }
    }

    pub(super) fn port_opened(&self) {
        self.connected.store(true, Ordering::Relaxed);
    }

    pub(super) fn port_open(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    /// Keeps `still` as the newest picture a snapshot can be made from.
    pub fn keep_still(&self, still: Still) {
        self.keep_since(Instant::now(), still);
    }

    /// For a polled camera, the GET may have started before a fresh picture
    /// was requested. Do not date that response by when decoding finished.
    pub(super) fn keep_since(&self, started: Instant, still: Still) {
        self.latest.send_modify(|latest| {
            latest.started = Some(started);
            latest.picture = Some((Instant::now(), still));
        });
    }

    pub fn still(&self) -> Option<Still> {
        self.latest
            .borrow()
            .picture
            .as_ref()
            .map(|(_, still)| still.clone())
    }

    pub(super) fn pictures(&self) -> watch::Receiver<Latest> {
        let mut pictures = self.latest.subscribe();
        pictures.mark_changed();
        pictures
    }

    /// Check the current picture too: a newly opened camera can publish before we subscribe.
    /// Only JPEGs and H.264 key frames advance this watch, not delta frames.
    pub(super) async fn picture_after(&self, triggered: Instant) -> Option<Still> {
        let mut pictures = self.pictures();
        loop {
            pictures.changed().await.ok()?;
            let latest = pictures.borrow_and_update();
            if let Some((_, still)) = &latest.picture
                && latest.started.is_some_and(|start| start > triggered)
            {
                return Some(still.clone());
            }
            if latest.failure.is_some() {
                return None;
            }
        }
    }

    pub fn send(&self, piece: Piece, keep: Keep) {
        if let Piece::Failed(failure) = piece {
            self.latest
                .send_modify(|latest| latest.failure = Some(failure));
        }
        let mut head = self.head.lock().expect("camera feed");
        match keep {
            Keep::After(n) => {
                head.truncate(n);
                head.push(piece.clone());
            }
            // Frames in the head follow a key frame, so a new viewer can decode the first one.
            Keep::Appended if starts_at_key_frame(&head) => head.push(piece.clone()),
            Keep::Appended => {}
            Keep::First(n) => head.truncate(n),
        }
        if head.iter().map(size).sum::<usize>() > BUDGET {
            // Viewers yet to come wait for the next key frame instead.
            head.retain(|piece| !matches!(piece, Piece::Frame { .. }));
        }
        self.queue.push(piece);
    }

    /// Whether the camera has sent a frame that a new viewer would start from.
    pub fn showing(&self) -> bool {
        let head = self.head.lock().expect("camera feed");
        head.iter()
            .any(|piece| matches!(piece, Piece::Frame { .. }))
    }

    /// What a viewer starts from and the pieces after it, taken together so none is missed.
    pub fn subscribe(&self) -> (Vec<Piece>, Reader) {
        let head = self.head.lock().expect("camera feed");
        (head.clone(), self.queue.reader())
    }
}

/// Whether the head holds a key frame for the frames appended after it.
fn starts_at_key_frame(head: &[Piece]) -> bool {
    head.iter()
        .any(|piece| matches!(piece, Piece::Frame { key: true, .. }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn what_a_new_viewer_starts_from_stays_within_the_budget() {
        let feed = Feed::new();
        feed.send(Piece::Init(Bytes::from_static(b"init")), Keep::After(0));
        let frame = |key| Piece::Frame {
            bytes: Bytes::from(vec![0; 9 * 1024 * 1024]),
            key,
        };
        feed.send(frame(true), Keep::After(1));
        for _ in 0..3 {
            feed.send(frame(false), Keep::Appended);
        }
        let (head, _) = feed.subscribe();
        assert_eq!(head.len(), 1);
        assert!(matches!(head[0], Piece::Init(_)));
        // Frames after the trim wait for the next key frame too.
        feed.send(frame(false), Keep::Appended);
        assert_eq!(feed.subscribe().0.len(), 1);
        feed.send(frame(true), Keep::After(1));
        feed.send(frame(false), Keep::Appended);
        let (head, _) = feed.subscribe();
        assert!(matches!(head[1], Piece::Frame { key: true, .. }));
        assert_eq!(head.len(), 3);
    }
}
