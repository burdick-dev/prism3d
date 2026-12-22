//! The MQTT connection to one Bambu printer: TLS on port 8883, the user `bblp`, and the printer's
//! LAN access code. A task keeps reading reports: nothing counts until the full report that
//! answers `pushall` arrives, and each update after it is merged into it.

mod reader;

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use rumqttc::AsyncClient;
use rumqttc::ConnectReturnCode;
use rumqttc::ConnectionError;
use rumqttc::Event;
use rumqttc::EventLoop;
use rumqttc::MqttOptions;
use rumqttc::Packet;
use rumqttc::QoS;
use rumqttc::TlsConfiguration;
use rumqttc::TlsError;
use rumqttc::Transport;
use serde_json::Value;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::recovery::Attempt;
use super::tls;
use crate::printers::models::Model;
use crate::printers::protocol::{BambuObservation, ControlError, DeveloperMode, RecordBambuMode};
use crate::printers::recovery::{Error, Request, View};
use reader::Reports;

const PORT: u16 = 8883;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkError {
    /// The printer answered and refused the access code.
    Refused,
    Certificate,
    Unreachable,
}

pub struct Link {
    client: AsyncClient,
    serial: String,
    report: Arc<Mutex<Reports>>,
    heard: Arc<Notify>,
    alive: Arc<AtomicBool>,
    reader: JoinHandle<()>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

impl Link {
    /// Connects, subscribes to the printer's reports, and asks for a full one.
    pub async fn open(
        address: &str,
        serial: &str,
        access_code: &str,
        tls: Arc<rustls::ClientConfig>,
        record: Option<RecordBambuMode>,
        conclusive_seen: bool,
    ) -> Result<Self, LinkError> {
        let (host, Some(port)) = split_port(address) else {
            return Err(LinkError::Unreachable);
        };
        let mut options = MqttOptions::new(format!("prism3d-{}", uuid::Uuid::new_v4()), host, port);
        options
            .set_credentials("bblp", access_code)
            .set_keep_alive(Duration::from_secs(30))
            .set_max_packet_size(4 * 1024 * 1024, 64 * 1024)
            .set_transport(Transport::tls_with_config(TlsConfiguration::Rustls(tls)));
        let (client, mut events) = AsyncClient::new(options, 16);
        tokio::time::timeout(CONNECT_TIMEOUT, connected(&mut events))
            .await
            .map_err(|_elapsed| LinkError::Unreachable)??;
        let link = Self::reading(client, serial, events, record, conclusive_seen);
        let topic = format!("device/{serial}/report");
        link.client
            .subscribe(topic, QoS::AtMostOnce)
            .await
            .map_err(|_client_error| LinkError::Unreachable)?;
        link.pushall().await.map_err(|()| LinkError::Unreachable)?;
        Ok(link)
    }

    fn reading(
        client: AsyncClient,
        serial: &str,
        events: EventLoop,
        record: Option<RecordBambuMode>,
        conclusive_seen: bool,
    ) -> Self {
        let report = Arc::new(Mutex::new(Reports::new(conclusive_seen)));
        let heard = Arc::new(Notify::new());
        let alive = Arc::new(AtomicBool::new(true));
        let topic = format!("device/{serial}/report");
        let reader = tokio::spawn(reader::read(
            events,
            topic,
            report.clone(),
            heard.clone(),
            alive.clone(),
            record,
        ));
        Self {
            client,
            serial: serial.to_string(),
            report,
            heard,
            alive,
            reader,
        }
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    /// The merged report, waiting up to `wait` for the full one to arrive.
    pub async fn report(&self, wait: Duration) -> Option<Value> {
        self.wait_for_full_after(0, wait)
            .await
            .then(|| self.reports().data.clone())
    }

    pub fn observation(&self) -> BambuObservation {
        self.reports().observation
    }

    fn reports(&self) -> std::sync::MutexGuard<'_, Reports> {
        self.report.lock().expect("bambu report")
    }

    /// Reuse a recent report on this connection; otherwise wait for a new full one.
    pub async fn refresh_if_stale(&self, age: Duration, wait: Duration) -> Result<(), ()> {
        let (full, at) = {
            let reports = self.reports();
            (reports.full, reports.full_at)
        };
        if at.is_some_and(|at| at.elapsed() < age) {
            return self.is_alive().then_some(()).ok_or(());
        }
        // A link that just opened already sent its first request.
        if full != 0 {
            self.pushall().await?;
        }
        self.wait_for_full_after(full, wait)
            .await
            .then_some(())
            .ok_or(())
    }

    async fn wait_for_full_after(&self, full: u64, wait: Duration) -> bool {
        tokio::time::timeout(wait, self.next_full(full))
            .await
            .unwrap_or(false)
    }

    async fn next_full(&self, full: u64) -> bool {
        loop {
            let heard = self.heard.notified();
            if !self.is_alive() {
                return false;
            }
            if self.reports().full > full {
                return true;
            }
            heard.await;
        }
    }

    /// The only non-control request: ask the printer to report status.
    async fn pushall(&self) -> Result<(), ()> {
        let topic = format!("device/{}/request", self.serial);
        let request = serde_json::json!({"pushing": {"sequence_id": "0", "command": "pushall", "version": 1, "push_target": 1}});
        self.client
            .publish(topic, QoS::AtMostOnce, false, request.to_string())
            .await
            .map_err(|_client_error| ())
    }

    /// Decide and queue a control against the same report, without yielding to the reader.
    pub fn publish_control(
        &self,
        max_age: Duration,
        prepare: impl FnOnce(&Value, BambuObservation) -> Result<Value, ControlError>,
    ) -> Result<(), ControlError> {
        let reports = self.reports();
        if !self.is_alive()
            || reports.saving_mode
            || reports.full_at.is_none_or(|at| at.elapsed() >= max_age)
        {
            return Err(ControlError::Unreachable);
        }
        let request = prepare(&reports.data, reports.observation)?;
        self.enqueue(request)
            .map_err(|_unreachable| ControlError::Unreachable)
    }

    fn enqueue(&self, request: Value) -> Result<(), Error> {
        self.client
            .try_publish(
                format!("device/{}/request", self.serial),
                QoS::AtMostOnce,
                false,
                request.to_string(),
            )
            .map_err(|_client_error| Error::Unreachable)
    }

    fn recovery_ready(&self, reports: &Reports, max_age: Duration) -> bool {
        self.is_alive()
            && !reports.saving_mode
            && reports.observation.mode == DeveloperMode::On
            && reports.full_at.is_some_and(|at| at.elapsed() < max_age)
    }

    pub(super) fn recovery(&self, model: &Model, max_age: Duration) -> View {
        let mut reports = self.reports();
        let ready = self.recovery_ready(&reports, max_age);
        reports
            .recovery
            .view(model, &self.serial, ready, Instant::now())
    }

    pub(super) fn recover(
        &self,
        model: &Model,
        request: Request,
    ) -> Result<(View, Attempt), Error> {
        let mut reports = self.reports();
        if !self.recovery_ready(&reports, Duration::from_secs(5)) {
            return Err(Error::Stale);
        }
        // Read the latest evidence and enqueue under the report lock; no competing local
        // request or report can change the prompt between the two.
        let view =
            reports
                .recovery
                .send(model, &self.serial, request, Instant::now(), |value| {
                    self.enqueue(value)
                })?;
        let attempt = reports.recovery.attempt().expect("queued attempt").clone();
        Ok((view, attempt))
    }

    pub(super) fn take_recovery(&self) -> Option<Attempt> {
        self.reports().recovery.take_attempt()
    }

    pub(super) fn restore_recovery(&self, attempt: Option<Attempt>) {
        self.reports().recovery.restore_attempt(attempt);
    }
}

/// Polls until the broker accepts or refuses the connection.
async fn connected(events: &mut EventLoop) -> Result<(), LinkError> {
    loop {
        match events.poll().await {
            Ok(Event::Incoming(Packet::ConnAck(_))) => return Ok(()),
            Ok(_) => {}
            Err(error) => return Err(failure(&error)),
        }
    }
}

/// Separate a broker refusing credentials from TLS rejecting its certificate before MQTT begins.
fn failure(error: &ConnectionError) -> LinkError {
    match error {
        ConnectionError::ConnectionRefused(
            ConnectReturnCode::BadUserNamePassword | ConnectReturnCode::NotAuthorized,
        ) => LinkError::Refused,
        ConnectionError::Tls(TlsError::Io(error)) if tls::is_certificate_error(error) => {
            LinkError::Certificate
        }
        _ => LinkError::Unreachable,
    }
}

/// A printer is saved by its host; a port is accepted for printers behind a forwarded port.
/// A port that is not a number is refused when the address is saved, so it never reaches here.
pub(super) fn split_port(address: &str) -> (&str, Option<u16>) {
    match address.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => (host, port.parse().ok()),
        _ => (address, Some(PORT)),
    }
}

#[cfg(test)]
#[path = "link_lifecycle_tests.rs"]
mod lifecycle_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::Instant;

    #[test]
    fn a_refused_access_code_is_told_apart_from_an_unreachable_printer() {
        let refused = ConnectionError::ConnectionRefused(ConnectReturnCode::NotAuthorized);
        let bad = ConnectionError::ConnectionRefused(ConnectReturnCode::BadUserNamePassword);
        let other = ConnectionError::ConnectionRefused(ConnectReturnCode::ServiceUnavailable);
        assert_eq!(failure(&refused), LinkError::Refused);
        assert_eq!(failure(&bad), LinkError::Refused);
        assert_eq!(failure(&other), LinkError::Unreachable);
    }

    #[test]
    fn a_port_after_the_host_is_used_and_8883_otherwise() {
        assert_eq!(split_port("192.168.1.60"), ("192.168.1.60", Some(8883)));
        assert_eq!(split_port("127.0.0.1:18883"), ("127.0.0.1", Some(18883)));
        assert_eq!(split_port("x1c.local:1883x"), ("x1c.local", None));
        assert_eq!(split_port("x1c.local:"), ("x1c.local", None));
    }

    #[tokio::test]
    async fn stale_status_cannot_queue_a_control_if_the_refresh_gets_no_new_report() {
        let (client, _events) = AsyncClient::new(MqttOptions::new("test", "127.0.0.1", PORT), 2);
        let max_age = Duration::from_secs(60);
        let link = Link {
            client,
            serial: "fixture".into(),
            report: Arc::new(Mutex::new(Reports {
                data: serde_json::json!({"print": {"gcode_state": "RUNNING", "fun": "41C18FFF"}}),
                full: 1,
                full_at: Some(Instant::now() - max_age),
                ..Reports::default()
            })),
            heard: Arc::new(Notify::new()),
            alive: Arc::new(AtomicBool::new(true)),
            reader: tokio::spawn(std::future::pending()),
        };

        // The client can queue the read-only request, but no newer report arrives.
        assert_eq!(
            link.refresh_if_stale(max_age, Duration::ZERO).await,
            Err(())
        );
        assert_eq!(
            link.publish_control(max_age, |_, _| panic!(
                "a stale report cannot prepare a control"
            )),
            Err(ControlError::Unreachable)
        );
    }
}
