use std::time::Duration;

use serde_json::Value;

use super::App;

const EVENT_TIMEOUT: Duration = Duration::from_secs(10);

/// An open `GET /api/printers/events`, read an event at a time.
pub struct Stream {
    response: reqwest::Response,
    buffered: Vec<u8>,
}

impl Stream {
    pub async fn open(app: &App) -> Self {
        Self::open_with_cookie(app, None).await
    }

    /// Open a second session without replacing the fixture's default cookie.
    pub async fn open_with_cookie(app: &App, cookie: Option<&str>) -> Self {
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut request = super::client().get(format!("{}/api/printers/events", app.url));
            if let Some(cookie) = cookie {
                request = request.header("cookie", cookie);
            }
            let response = request.send().await.expect("stream");
            assert_eq!(response.status(), 200);
            assert_eq!(response.headers()["content-type"], "text/event-stream");
            let mut stream = Self {
                response,
                buffered: Vec::new(),
            };
            assert_eq!(stream.next_block().await.as_deref(), Some(": open\n\n"));
            stream
        })
        .await
        .expect("the event stream opens within 10 seconds")
    }

    /// The next event of `kind` whose data `matches`, within 10 seconds.
    pub async fn next_where(&mut self, kind: &str, matches: impl Fn(&Value) -> bool) -> Value {
        tokio::time::timeout(EVENT_TIMEOUT, self.find(kind, matches))
            .await
            .unwrap_or_else(|_| panic!("a {kind} event within 10 seconds"))
    }

    /// Looks for one matching event under the caller's timeout.
    pub(super) async fn find(&mut self, kind: &str, matches: impl Fn(&Value) -> bool) -> Value {
        loop {
            let block = self.next_block().await.expect("the stream stays open");
            if let Some(data) = event_data(&block, kind).filter(&matches) {
                return data;
            }
        }
    }

    /// Skip comments only: an unexpected event must not disappear while waiting for a change.
    pub async fn next_event(&mut self) -> (String, Value) {
        let deadline = tokio::time::Instant::now() + EVENT_TIMEOUT;
        loop {
            let block = tokio::time::timeout_at(deadline, self.next_block())
                .await
                .expect("an event within 10 seconds")
                .expect("the stream stays open");
            if let Some(name) = event_name(&block) {
                let data = payloads(&block).next().expect("event data");
                return (name.to_owned(), data);
            }
        }
    }

    /// Check every payload, including events buffered with the opening comment.
    pub async fn until_closed(mut self, check: impl Fn(&Value)) {
        while let Some(block) = self.next_block().await {
            for payload in payloads(&block) {
                check(&payload);
            }
        }
    }

    async fn next_block(&mut self) -> Option<String> {
        loop {
            if let Some(end) = self.buffered.windows(2).position(|pair| pair == b"\n\n") {
                let block = self.buffered.drain(..end + 2).collect();
                return Some(String::from_utf8(block).expect("text"));
            }
            let Some(chunk) = self.response.chunk().await.expect("chunk") else {
                assert!(self.buffered.is_empty(), "incomplete event at EOF");
                return None;
            };
            self.buffered.extend_from_slice(&chunk);
        }
    }
}

fn event_name(block: &str) -> Option<&str> {
    block.lines().find_map(|line| line.strip_prefix("event: "))
}

/// Only decode the payload of the requested event; other events and comments are irrelevant.
fn event_data(block: &str, kind: &str) -> Option<Value> {
    if event_name(block)? != kind {
        return None;
    }
    payloads(block).next()
}

fn payloads(block: &str) -> impl Iterator<Item = Value> {
    block
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(|data| serde_json::from_str(data).expect("event payload JSON"))
}
