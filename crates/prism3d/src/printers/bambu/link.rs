//! The MQTT connection to one Bambu printer: TLS on port 8883, the user `bblp`, and the printer's
//! LAN access code. A task keeps reading reports: nothing counts until the full report that
//! answers `pushall` arrives, and each update after it is merged into it.
//!
//! Bambu printers present a certificate from Bambu's own authority, which no trust store holds,
//! so the certificate is not checked, as other local Bambu tools do. The access code still has
//! to match, and the connection is still encrypted.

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
use rumqttc::Transport;
use serde_json::Value;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::report;
use super::tls;
use crate::printers::protocol::{BambuObservation, ControlError};

const PORT: u16 = 8883;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkError {
    /// The printer answered and refused the access code.
    Refused,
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

#[derive(Default)]
struct Reports {
    data: Value,
    observation: BambuObservation,
    full: u64,
    full_at: Option<Instant>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

impl Link {
    /// Connects, subscribes to the printer's reports, and asks for a full one.
    pub async fn open(address: &str, serial: &str, access_code: &str) -> Result<Self, LinkError> {
        let (host, Some(port)) = split_port(address) else {
            return Err(LinkError::Unreachable);
        };
        let mut options = MqttOptions::new(format!("prism3d-{}", uuid::Uuid::new_v4()), host, port);
        options
            .set_credentials("bblp", access_code)
            .set_keep_alive(Duration::from_secs(30))
            .set_max_packet_size(4 * 1024 * 1024, 64 * 1024)
            .set_transport(Transport::tls_with_config(TlsConfiguration::Rustls(
                tls::config(),
            )));
        let (client, mut events) = AsyncClient::new(options, 16);
        tokio::time::timeout(CONNECT_TIMEOUT, connected(&mut events))
            .await
            .map_err(|_| LinkError::Unreachable)??;
        let link = Self::reading(client, serial, events);
        let topic = format!("device/{serial}/report");
        link.client
            .subscribe(topic, QoS::AtMostOnce)
            .await
            .map_err(|_| LinkError::Unreachable)?;
        link.pushall().await.map_err(|()| LinkError::Unreachable)?;
        Ok(link)
    }

    fn reading(client: AsyncClient, serial: &str, events: EventLoop) -> Self {
        let report = Arc::new(Mutex::new(Reports::default()));
        let heard = Arc::new(Notify::new());
        let alive = Arc::new(AtomicBool::new(true));
        let topic = format!("device/{serial}/report");
        let reader = tokio::spawn(read(
            events,
            topic,
            report.clone(),
            heard.clone(),
            alive.clone(),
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
            .map_err(|_| ())
    }

    /// Decide and queue a control against the same report, without yielding to the reader.
    pub fn publish_control(
        &self,
        max_age: Duration,
        prepare: impl FnOnce(&Value, BambuObservation) -> Result<Value, ControlError>,
    ) -> Result<(), ControlError> {
        let reports = self.reports();
        if !self.is_alive() || reports.full_at.is_none_or(|at| at.elapsed() >= max_age) {
            return Err(ControlError::Unreachable);
        }
        let request = prepare(&reports.data, reports.observation)?;
        self.client
            .try_publish(
                format!("device/{}/request", self.serial),
                QoS::AtMostOnce,
                false,
                request.to_string(),
            )
            .map_err(|_| ControlError::Unreachable)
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

/// A printer answers a wrong access code with a refusal; anything else means it was not reached.
fn failure(error: &ConnectionError) -> LinkError {
    match error {
        ConnectionError::ConnectionRefused(
            ConnectReturnCode::BadUserNamePassword | ConnectReturnCode::NotAuthorized,
        ) => LinkError::Refused,
        _ => LinkError::Unreachable,
    }
}

async fn read(
    mut events: EventLoop,
    topic: String,
    report: Arc<Mutex<Reports>>,
    heard: Arc<Notify>,
    alive: Arc<AtomicBool>,
) {
    loop {
        match events.poll().await {
            Ok(Event::Incoming(Packet::Publish(publish)))
                if publish.retain || publish.topic != topic =>
            {
                continue;
            }
            Ok(Event::Incoming(Packet::Publish(publish))) => {
                let Ok(update) = serde_json::from_slice::<Value>(&publish.payload) else {
                    continue;
                };
                if keep(&mut report.lock().expect("bambu report"), update) {
                    heard.notify_waiters();
                }
            }
            Ok(_) => {}
            Err(_) => {
                alive.store(false, Ordering::Relaxed);
                heard.notify_waiters();
                return;
            }
        }
    }
}

/// Merges an update into the report once the full report has arrived. Updates before it are
/// dropped, since the full report carries everything they do. Returns whether anything was kept.
fn keep(reports: &mut Reports, update: Value) -> bool {
    let full = report::is_full(&update);
    if reports.full == 0 && !full {
        return false;
    }
    if full {
        reports.full += 1;
        reports.full_at = Some(Instant::now());
    }
    // Classify the unmerged report: a new full one may omit `fun`, and an incremental message
    // can carry it at a different level. Stale keys in the telemetry merge are not evidence.
    // A nested `print.fun` can also arrive as a status delta. An info-only root field cannot
    // update permission; a root `fun` counts as part of a full, usable status report.
    if full || update.pointer("/print/fun").is_some() {
        let mode = report::developer_mode(&update);
        reports.observation.mode = mode;
        reports.observation.conclusive_seen |= mode.is_conclusive();
        report::forget_fun(&mut reports.data);
    }
    report::merge(&mut reports.data, update);
    true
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

    #[test]
    fn updates_before_the_full_report_are_dropped_and_later_ones_merged() {
        let mut reports = Reports::default();
        let partial = serde_json::json!({"print": {"gcode_state": "PAUSE"}});
        assert!(!keep(&mut reports, partial.clone()));
        assert!(reports.data.is_null());
        let full = serde_json::json!({"print": {"fun": "41C18FFF", "gcode_state": "RUNNING"}});
        assert!(keep(&mut reports, full));
        assert!(keep(&mut reports, partial));
        assert_eq!(reports.data["print"]["gcode_state"], "PAUSE");
        assert_eq!(reports.data["print"]["fun"], "41C18FFF");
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
