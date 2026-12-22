//! Why a camera could not be watched: a short code the viewer is told, and the detail the log
//! keeps, with the camera's address shown without its secrets.

use std::fmt::Display;

use url::Url;

use super::shown;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Unreachable,
    Unsupported,
    /// The address answered with a web page rather than a stream.
    Page,
    /// A Bambu printer refused its camera's connection, as it does while LAN Mode Liveview is off.
    Liveview,
    /// The camera did not prove the saved printer's identity.
    Certificate,
}

impl Failure {
    pub fn code(self) -> &'static str {
        match self {
            Failure::Unreachable => "unreachable",
            Failure::Unsupported => "unsupported",
            Failure::Page => "page",
            Failure::Liveview => "liveview",
            Failure::Certificate => "certificate",
        }
    }
}

/// A failure and what caused it.
#[derive(Debug)]
pub struct Problem {
    pub failure: Failure,
    pub detail: String,
}

impl Problem {
    pub fn new(failure: Failure, detail: impl Display) -> Self {
        Self {
            failure,
            detail: detail.to_string(),
        }
    }

    /// Logs the problem with the camera at `url`, and gives the failure the viewer is told.
    pub fn logged(self, url: &Url) -> Failure {
        tracing::warn!(
            camera = %shown(url),
            failure = self.failure.code(),
            detail = %self.detail,
            "camera could not be watched"
        );
        self.failure
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printers::camera::{Feed, WAIT, rtsp};
    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::net::TcpListener;
    use tokio::time::timeout;
    use tracing::instrument::WithSubscriber;

    #[tokio::test]
    async fn a_stalled_describe_logs_the_step_but_not_the_camera_secrets() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let url = Url::parse(&format!(
            "rtsp://operator:password@{address}/live?token=private#fragment"
        ))
        .unwrap();
        let log = tempfile::NamedTempFile::new().unwrap();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::WARN)
            .with_ansi(false)
            .with_writer(log.reopen().unwrap())
            .finish();
        let reader = tokio::spawn(
            async move { rtsp::read(&url, &Feed::new(), None).await }.with_subscriber(subscriber),
        );

        // Do not advance the clock until the camera has received the request.
        let (stream, _) = timeout(WAIT, listener.accept()).await.unwrap().unwrap();
        let mut camera = BufReader::new(stream);
        let mut request = String::new();
        timeout(WAIT, camera.read_line(&mut request))
            .await
            .unwrap()
            .unwrap();
        assert!(request.starts_with("DESCRIBE "));
        tokio::time::pause();
        let failure = timeout(WAIT * 2, reader).await.unwrap().unwrap();
        tokio::time::resume();
        assert_eq!(failure, Failure::Unreachable);

        let logged = tokio::fs::read_to_string(log.path()).await.unwrap();
        assert!(logged.contains(&format!("camera=rtsp://{address}/live ")));
        assert!(logged.contains("failure=\"unreachable\""));
        assert!(logged.contains("DESCRIBE: no answer"));
        for secret in ["operator", "password", "token=private", "fragment"] {
            assert!(!logged.contains(secret));
        }
    }
}
