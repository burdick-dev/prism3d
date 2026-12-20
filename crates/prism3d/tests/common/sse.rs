use std::time::Duration;

use serde_json::Value;

use super::App;

/// An open `GET /api/printers/events`, read an event at a time.
pub struct Stream {
    response: reqwest::Response,
    buffered: Vec<u8>,
}

impl Stream {
    pub async fn open(app: &App) -> Self {
        tokio::time::timeout(Duration::from_secs(10), async {
            let response = reqwest::get(format!("{}/api/printers/events", app.url))
                .await
                .expect("stream");
            assert_eq!(response.status(), 200);
            assert_eq!(response.headers()["content-type"], "text/event-stream");
            let mut stream = Self {
                response,
                buffered: Vec::new(),
            };
            assert_eq!(stream.next_block().await, ": open\n\n");
            stream
        })
        .await
        .expect("the event stream opens within 10 seconds")
    }

    /// The next event of `kind` whose data `matches`, within 10 seconds.
    pub async fn next_where(&mut self, kind: &str, matches: impl Fn(&Value) -> bool) -> Value {
        tokio::time::timeout(Duration::from_secs(10), self.find(kind, matches))
            .await
            .unwrap_or_else(|_| panic!("a {kind} event within 10 seconds"))
    }

    /// Looks for one matching event under the caller's timeout.
    pub(super) async fn find(&mut self, kind: &str, matches: impl Fn(&Value) -> bool) -> Value {
        loop {
            if let Some((name, data)) = parsed(&self.next_block().await)
                && name == kind
                && matches(&data)
            {
                return data;
            }
        }
    }

    async fn next_block(&mut self) -> String {
        loop {
            if let Some(end) = self.buffered.windows(2).position(|pair| pair == b"\n\n") {
                let block = self.buffered.drain(..end + 2).collect();
                return String::from_utf8(block).expect("text");
            }
            let chunk = self
                .response
                .chunk()
                .await
                .expect("chunk")
                .expect("the stream stays open");
            self.buffered.extend_from_slice(&chunk);
        }
    }
}

/// An event block's name and data; `None` for a comment.
fn parsed(block: &str) -> Option<(String, Value)> {
    let mut name = None;
    let mut data = None;
    for line in block.lines() {
        if let Some(value) = line.strip_prefix("event: ") {
            name = Some(value.to_string());
        } else if let Some(value) = line.strip_prefix("data: ") {
            data = Some(serde_json::from_str(value).expect("json"));
        }
    }
    Some((name?, data?))
}
