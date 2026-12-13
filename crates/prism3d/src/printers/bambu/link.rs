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

use super::report;
use super::tls;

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
    report: Arc<Mutex<Value>>,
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
        link.send(serde_json::json!({"pushing": {"sequence_id": "0", "command": "pushall", "version": 1, "push_target": 1}}))
            .await
            .map_err(|()| LinkError::Unreachable)?;
        Ok(link)
    }

    fn reading(client: AsyncClient, serial: &str, events: EventLoop) -> Self {
        let report = Arc::new(Mutex::new(Value::Null));
        let heard = Arc::new(Notify::new());
        let alive = Arc::new(AtomicBool::new(true));
        let reader = tokio::spawn(read(events, report.clone(), heard.clone(), alive.clone()));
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
        let notified = self.heard.notified();
        if let Some(report) = self.current() {
            return Some(report);
        }
        let _ = tokio::time::timeout(wait, notified).await;
        self.current()
    }

    fn current(&self) -> Option<Value> {
        let report = self.report.lock().expect("bambu report");
        (!report.is_null()).then(|| report.clone())
    }

    pub async fn send(&self, request: Value) -> Result<(), ()> {
        let topic = format!("device/{}/request", self.serial);
        self.client
            .publish(topic, QoS::AtMostOnce, false, request.to_string())
            .await
            .map_err(|_| ())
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
    report: Arc<Mutex<Value>>,
    heard: Arc<Notify>,
    alive: Arc<AtomicBool>,
) {
    loop {
        match events.poll().await {
            Ok(Event::Incoming(Packet::Publish(publish))) if publish.retain => continue,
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
                return;
            }
        }
    }
}

/// Merges an update into the report once the full report has arrived. Updates before it are
/// dropped, since the full report carries everything they do. Returns whether anything was kept.
fn keep(report: &mut Value, update: Value) -> bool {
    if report.is_null() && !report::is_full(&update) {
        return false;
    }
    report::merge(report, update);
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
        let mut report = Value::Null;
        let partial = serde_json::json!({"print": {"gcode_state": "PAUSE"}});
        assert!(!keep(&mut report, partial.clone()));
        assert!(report.is_null());
        let full = serde_json::json!({"print": {"fun": "41C18FFF", "gcode_state": "RUNNING"}});
        assert!(keep(&mut report, full));
        assert!(keep(&mut report, partial));
        assert_eq!(report["print"]["gcode_state"], "PAUSE");
        assert_eq!(report["print"]["fun"], "41C18FFF");
    }
}
