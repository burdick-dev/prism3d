//! Why a camera could not be watched: a short code the viewer is told, and the detail the log
//! keeps, with the camera's address shown without its secrets.

use std::fmt::Display;

use url::Url;

use super::WAIT;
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

/// A step of reaching a camera, named in the log as the camera's own protocol names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Connect,
    Tls,
    Describe,
    Setup,
    Play,
    Frame,
}

impl Step {
    fn name(self) -> &'static str {
        match self {
            Step::Connect => "connect",
            Step::Tls => "TLS",
            Step::Describe => "DESCRIBE",
            Step::Setup => "SETUP",
            Step::Play => "PLAY",
            Step::Frame => "the next frame",
        }
    }
}

/// What stopped the camera being reached.
#[derive(Debug, PartialEq, Eq)]
pub enum Cause {
    /// Nothing came back within `WAIT`.
    NoAnswer,
    Error(String),
}

/// A failure and what caused it.
#[derive(Debug)]
pub struct Problem {
    pub failure: Failure,
    /// The step it happened at, when it happened at one of the named steps.
    pub step: Option<Step>,
    pub cause: Cause,
}

impl Problem {
    pub fn new(failure: Failure, detail: impl Display) -> Self {
        Self {
            failure,
            step: None,
            cause: Cause::Error(detail.to_string()),
        }
    }

    /// A problem at `step` that reported `error`.
    pub fn at(failure: Failure, step: Step, error: impl Display) -> Self {
        Self {
            step: Some(step),
            ..Self::new(failure, error)
        }
    }

    /// A problem at `step`, which did not answer in time.
    pub fn unanswered(failure: Failure, step: Step) -> Self {
        Self {
            failure,
            step: Some(step),
            cause: Cause::NoAnswer,
        }
    }

    /// What the log keeps: the step, when there is one, then the cause.
    pub fn detail(&self) -> String {
        let cause = match &self.cause {
            Cause::NoAnswer => format!("no answer in {WAIT:?}"),
            Cause::Error(error) => error.clone(),
        };
        match self.step {
            Some(step) => format!("{}: {cause}", step.name()),
            None => cause,
        }
    }

    /// Logs the problem with the camera at `url`, and gives the failure the viewer is told.
    pub fn logged(self, url: &Url) -> Failure {
        let detail = self.detail();
        let failure = self.failure.code();
        tracing::warn!(camera = %shown(url), failure, %detail, "camera could not be watched");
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
    use tracing::field::{Field, Visit};
    use tracing::instrument::WithSubscriber;
    use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

    type Fields = std::collections::BTreeMap<&'static str, String>;

    /// Keeps the fields of each warning this module logs, other than its message.
    #[derive(Clone, Default)]
    struct Warnings(std::sync::Arc<std::sync::Mutex<Vec<Fields>>>);

    impl<S: tracing::Subscriber> Layer<S> for Warnings {
        fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
            let metadata = event.metadata();
            if *metadata.level() != tracing::Level::WARN
                || module_path!().strip_suffix("::tests") != Some(metadata.target())
            {
                return;
            }
            let mut fields = Recorded(Fields::new());
            event.record(&mut fields);
            self.0.lock().unwrap().push(fields.0);
        }
    }

    struct Recorded(Fields);

    impl Visit for Recorded {
        fn record_str(&mut self, field: &Field, value: &str) {
            self.0.insert(field.name(), value.to_owned());
        }

        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            if field.name() != "message" {
                self.0.insert(field.name(), format!("{value:?}"));
            }
        }
    }

    #[tokio::test]
    async fn a_stalled_describe_logs_the_step_but_not_the_camera_secrets() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let url = Url::parse(&format!(
            "rtsp://operator:password@{address}/live?token=private#fragment"
        ))
        .unwrap();
        let warnings = Warnings::default();
        let subscriber = tracing_subscriber::registry().with(warnings.clone());
        let reader = tokio::spawn(
            async move {
                // Not a warning of this module, so it must not be kept.
                tracing::info!("watching the camera");
                rtsp::read(&url, &Feed::new(), None).await
            }
            .with_subscriber(subscriber),
        );

        // Do not advance the clock until the camera has received the request.
        let (stream, _) = timeout(WAIT, listener.accept()).await.unwrap().unwrap();
        let mut camera = BufReader::new(stream);
        let mut request = String::new();
        timeout(WAIT, camera.read_line(&mut request))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(request.split(' ').next(), Some("DESCRIBE"));
        tokio::time::pause();
        let failure = timeout(WAIT * 2, reader).await.unwrap().unwrap();
        tokio::time::resume();
        assert_eq!(failure, Failure::Unreachable);

        // The address is logged whole, so none of its user, password, query or fragment is.
        let stalled = Problem::unanswered(Failure::Unreachable, Step::Describe);
        let expected = Fields::from([
            ("camera", format!("rtsp://{address}/live")),
            ("failure", "unreachable".to_owned()),
            ("detail", stalled.detail()),
        ]);
        assert_eq!(*warnings.0.lock().unwrap(), [expected]);
    }
}
