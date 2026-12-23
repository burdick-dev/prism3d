//! The pieces a feed has sent that its viewers have yet to read, kept within a byte budget. A
//! piece goes once every viewer has read it. When the pieces kept go over the budget, the oldest
//! go too, and a viewer that had not read them skips ahead to the newest key frame, which for a
//! JPEG camera is its latest frame.

use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::Mutex;

use tokio::sync::watch;

use super::pieces::Piece;

pub struct Queue {
    kept: Mutex<Kept>,
    budget: usize,
    /// Wakes viewers when a piece arrives.
    arrived: watch::Sender<()>,
}

struct Kept {
    /// The number of the oldest piece kept: every piece sent is numbered in order.
    first: u64,
    pieces: VecDeque<Piece>,
    bytes: usize,
    /// The number of the next piece each viewer will read, by viewer.
    readers: HashMap<u64, u64>,
    next_reader: u64,
}

/// What a viewer reads next.
pub enum Read {
    Piece(Piece),
    /// Pieces this viewer had not read went over the budget. It continues from the newest key
    /// frame kept, or the oldest piece kept when there is no key frame.
    Skipped,
}

/// How many bytes a piece holds.
pub fn size(piece: &Piece) -> usize {
    match piece {
        Piece::Codec(codec) => codec.len(),
        Piece::Init(bytes) | Piece::Frame { bytes, .. } => bytes.len(),
        Piece::Failed(_) => 0,
    }
}

impl Queue {
    /// A queue that keeps up to `budget` bytes, but always the newest piece, however big.
    pub fn new(budget: usize) -> Arc<Self> {
        Arc::new(Self {
            kept: Mutex::new(Kept {
                first: 0,
                pieces: VecDeque::new(),
                bytes: 0,
                readers: HashMap::new(),
                next_reader: 0,
            }),
            budget,
            arrived: watch::Sender::new(()),
        })
    }

    pub fn push(&self, piece: Piece) {
        let mut kept = self.kept.lock().expect("camera queue");
        kept.bytes += size(&piece);
        kept.pieces.push_back(piece);
        kept.drop_read();
        while kept.bytes > self.budget && kept.pieces.len() > 1 {
            kept.drop_oldest();
        }
        drop(kept);
        self.arrived.send_replace(());
    }

    /// A reader that starts with the next piece pushed.
    pub fn reader(self: &Arc<Self>) -> Reader {
        let mut kept = self.kept.lock().expect("camera queue");
        let id = kept.next_reader;
        kept.next_reader += 1;
        let end = kept.end();
        kept.readers.insert(id, end);
        Reader {
            queue: self.clone(),
            id,
            arrived: self.arrived.subscribe(),
        }
    }

    /// Bytes kept now.
    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        self.kept.lock().unwrap().bytes
    }
}

impl Kept {
    fn end(&self) -> u64 {
        self.first + self.pieces.len() as u64
    }

    fn drop_oldest(&mut self) {
        if let Some(piece) = self.pieces.pop_front() {
            self.bytes -= size(&piece);
            self.first += 1;
        }
    }

    /// Drops the pieces every viewer has read; with no viewers, that is all of them.
    fn drop_read(&mut self) {
        let read = self.readers.values().copied().min().unwrap_or(u64::MAX);
        while self.first < read && !self.pieces.is_empty() {
            self.drop_oldest();
        }
    }

    /// Where a viewer that fell behind continues.
    fn catch_up(&self) -> u64 {
        let newest_key = self
            .pieces
            .iter()
            .rposition(|piece| matches!(piece, Piece::Frame { key: true, .. }));
        self.first + newest_key.unwrap_or(0) as u64
    }
}

/// One viewer's place in the queue.
pub struct Reader {
    queue: Arc<Queue>,
    id: u64,
    arrived: watch::Receiver<()>,
}

impl Reader {
    pub async fn read(&mut self) -> Read {
        loop {
            // Marked seen before looking, so a piece pushed after the look still wakes this.
            self.arrived.borrow_and_update();
            if let Some(read) = self.try_read() {
                return read;
            }
            // The queue holds the sender, and this reader holds the queue, so it never closes.
            let _ = self.arrived.changed().await;
        }
    }

    fn try_read(&self) -> Option<Read> {
        let mut kept = self.queue.kept.lock().expect("camera queue");
        let next = kept.readers[&self.id];
        if next < kept.first {
            let from = kept.catch_up();
            kept.readers.insert(self.id, from);
            return Some(Read::Skipped);
        }
        let at = usize::try_from(next - kept.first).ok()?;
        let piece = kept.pieces.get(at)?.clone();
        kept.readers.insert(self.id, next + 1);
        kept.drop_read();
        Some(Read::Piece(piece))
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let mut kept = self.queue.kept.lock().expect("camera queue");
        kept.readers.remove(&self.id);
        kept.drop_read();
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;

    use super::*;

    fn frame(size: usize, key: bool) -> Piece {
        Piece::Frame {
            bytes: Bytes::from(vec![0; size]),
            key,
        }
    }

    /// The size of the next piece, and whether it is a key frame, or `None` after a skip.
    async fn next(reader: &mut Reader) -> Option<(usize, bool)> {
        match reader.read().await {
            Read::Piece(Piece::Frame { bytes, key }) => Some((bytes.len(), key)),
            Read::Piece(other) => panic!("not a frame: {other:?}"),
            Read::Skipped => None,
        }
    }

    #[tokio::test]
    async fn a_viewer_that_stops_reading_cannot_hold_more_than_the_budget() {
        let queue = Queue::new(1_000);
        let _stalled = queue.reader();
        for _ in 0..100 {
            queue.push(frame(300, true));
        }
        assert_eq!(queue.bytes(), 900);
    }

    #[tokio::test]
    async fn the_newest_piece_is_kept_even_when_it_alone_is_over_the_budget() {
        let queue = Queue::new(1_000);
        let mut reader = queue.reader();
        queue.push(frame(300, true));
        queue.push(frame(5_000, true));
        assert_eq!(queue.bytes(), 5_000);
        assert_eq!(next(&mut reader).await, None);
        assert_eq!(next(&mut reader).await, Some((5_000, true)));
    }

    #[tokio::test]
    async fn pieces_every_viewer_has_read_are_let_go() {
        let queue = Queue::new(1_000);
        let mut first = queue.reader();
        let mut second = queue.reader();
        queue.push(frame(100, true));
        queue.push(frame(100, false));
        assert_eq!(next(&mut first).await, Some((100, true)));
        assert_eq!(queue.bytes(), 200);
        assert_eq!(next(&mut second).await, Some((100, true)));
        assert_eq!(queue.bytes(), 100);
        drop(second);
        assert_eq!(next(&mut first).await, Some((100, false)));
        assert_eq!(queue.bytes(), 0);
    }

    #[tokio::test]
    async fn with_no_viewer_nothing_is_kept() {
        let queue = Queue::new(1_000);
        queue.push(frame(100, true));
        assert_eq!(queue.bytes(), 0);
    }

    #[tokio::test]
    async fn a_viewer_that_fell_behind_continues_from_the_newest_key_frame() {
        let queue = Queue::new(1_000);
        let mut reader = queue.reader();
        for (size, key) in [
            (400, true),
            (300, false),
            (200, true),
            (100, false),
            (150, false),
        ] {
            queue.push(frame(size, key));
        }
        assert_eq!(next(&mut reader).await, None);
        assert_eq!(next(&mut reader).await, Some((200, true)));
        assert_eq!(next(&mut reader).await, Some((100, false)));
    }

    #[tokio::test]
    async fn a_jpeg_viewer_that_fell_behind_skips_to_the_latest_frame() {
        let queue = Queue::new(1_000);
        let mut reader = queue.reader();
        for size in [400, 400, 400, 400] {
            queue.push(frame(size, true));
        }
        assert_eq!(next(&mut reader).await, None);
        assert_eq!(next(&mut reader).await, Some((400, true)));
        queue.push(frame(10, true));
        assert_eq!(next(&mut reader).await, Some((10, true)));
    }

    #[tokio::test]
    async fn a_waiting_viewer_wakes_when_a_piece_arrives() {
        let queue = Queue::new(1_000);
        let mut reader = queue.reader();
        let waiting = tokio::spawn(async move { next(&mut reader).await });
        tokio::task::yield_now().await;
        queue.push(frame(10, true));
        assert_eq!(waiting.await.unwrap(), Some((10, true)));
    }
}
