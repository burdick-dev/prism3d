//! Optional Snapmaker U1 LAN reports. No account sign-in or mode changes.
//! See Snapmaker/u1-moonraker, components/machine.py and client_manager.py.

use std::time::Duration;

use futures::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::time::{Instant, timeout};
use tokio_tungstenite::connect_async_with_config;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::{Message, WebSocketConfig};

use super::request;
use crate::printers::direct_client;
use crate::printers::nozzle_cache::Labeled;
use crate::printers::status::{ConfiguredMode, NozzleInfo, PrinterStatus};

const DEADLINE: Duration = Duration::from_secs(1);
const REFRESH: Duration = Duration::from_secs(300);

#[derive(Default)]
pub(super) struct Cache {
    next: Option<Instant>,
    product: Option<Product>,
    mode: Option<ConfiguredMode>,
}

pub(super) struct Product {
    hardware: Option<[u8; 32]>,
    pub(super) firmware: Option<String>,
    nozzles: Labeled,
}

impl Cache {
    /// Keep these infrequent reads off the normal heater polling cadence.
    /// Each has its own deadline: an unsupported socket cannot hide firmware.
    pub(super) async fn fit(
        &mut self,
        status: &mut PrinterStatus,
        address: &str,
        token: Option<&str>,
    ) {
        let Some(readings) = &mut status.readings else {
            *self = Self::default();
            return;
        };
        if self.next.is_none_or(|next| Instant::now() >= next) {
            let (product, mode) = tokio::join!(
                timeout(DEADLINE, product(address, token)),
                timeout(DEADLINE, configured_mode(address, token))
            );
            self.product = product.ok().flatten();
            self.mode = mode.ok().flatten();
            self.next = Some(Instant::now() + REFRESH);
        }
        readings.details.configured_mode = self.mode;
        if let Some(product) = &self.product {
            readings.snapmaker_hardware = product.hardware;
            readings
                .details
                .firmware_version
                .clone_from(&product.firmware);
            // Fit by T label, not by position in a possibly sparse heater list.
            // Klipper settings fill gaps and temperature limits afterwards.
            status.fit_nozzles(&product.nozzles);
        }
    }
}

pub(super) async fn product(address: &str, token: Option<&str>) -> Option<Product> {
    let url = format!("{address}/machine/system_info");
    let mut response = request(direct_client()?, &url, token)
        .header("Cache-Control", "no-cache")
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > 256 * 1024 {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    let report: Value = serde_json::from_slice(&body).ok()?;
    parse(report.pointer("/result/system_info/product_info")?)
}

fn parse(info: &Value) -> Option<Product> {
    if info["machine_type"] != "Snapmaker U1" {
        return None;
    }
    let firmware = info["firmware_version"]
        .as_str()
        .filter(|v| valid_version(v))
        .map(str::to_owned);
    let hardware = info["serial_number"].as_str().and_then(identity);
    let nozzles = info["nozzle_diameter"]
        .as_array()
        .filter(|heads| heads.len() == 4)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, value)| {
            let diameter = diameter(value)?;
            let nozzle = NozzleInfo {
                diameter: Some(diameter),
                ..NozzleInfo::default()
            };
            Some((format!("T{}", index + 1), nozzle))
        })
        .collect();
    Some(Product {
        hardware,
        firmware,
        nozzles,
    })
}

pub(super) fn diameter(value: &Value) -> Option<f64> {
    value.as_f64().filter(|mm| (0.1..=2.0).contains(mm))
}

fn valid_version(version: &str) -> bool {
    let mut parts = version.split('.');
    version.len() <= 32
        && version != "0.0.0"
        && parts.clone().count() == 3
        && parts.all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// The observed product serial format is deliberately narrower than an
/// arbitrary device name. Never substitute a CPU or storage serial.
fn identity(serial: &str) -> Option<[u8; 32]> {
    if serial.len() != 20
        || !serial
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        || serial.bytes().all(|b| b == serial.as_bytes()[0])
    {
        return None;
    }
    let mut hash = Sha256::new();
    hash.update(b"prism3d:snapmaker:u1:hardware:v1\0");
    hash.update(serial.as_bytes());
    Some(hash.finalize().into())
}

// Deserialize only the configured mode. This response can also contain
// account and pairing information; never log it or persist the raw reply.
#[derive(Deserialize)]
struct Reply {
    id: u32,
    result: ModeReport,
}

#[derive(Deserialize)]
struct ModeReport {
    link_mode: Value,
}

fn mode_reply(text: &str) -> Option<ConfiguredMode> {
    let reply: Reply = serde_json::from_str(text).ok()?;
    if reply.id != 1 {
        return None;
    }
    match reply.result.link_mode {
        Value::Number(n) if n.as_u64() == Some(0) => Some(ConfiguredMode::Cloud),
        Value::Number(n) if n.as_u64() == Some(1) => Some(ConfiguredMode::Lan),
        Value::String(s) if s.eq_ignore_ascii_case("cloud") || s == "0" => {
            Some(ConfiguredMode::Cloud)
        }
        Value::String(s) if s.eq_ignore_ascii_case("lan") || s == "1" => Some(ConfiguredMode::Lan),
        _ => None,
    }
}

async fn configured_mode(address: &str, token: Option<&str>) -> Option<ConfiguredMode> {
    let mut url = url::Url::parse(address).ok()?;
    let scheme = match url.scheme() {
        "http" => "ws",
        "https" => "wss",
        _ => return None,
    };
    url.set_scheme(scheme).ok()?;
    url.set_path("/websocket");
    let mut upgrade = url.as_str().into_client_request().ok()?;
    if let Some(key) = token.map(str::trim).filter(|s| !s.is_empty()) {
        let mut value = axum::http::HeaderValue::from_str(key).ok()?;
        value.set_sensitive(true);
        upgrade.headers_mut().insert("X-Api-Key", value);
    }
    let config = WebSocketConfig::default()
        .max_message_size(Some(16 * 1024))
        .max_frame_size(Some(16 * 1024));
    let (mut socket, _) = connect_async_with_config(upgrade, Some(config), false)
        .await
        .ok()?;
    let info = r#"{"jsonrpc":"2.0","id":1,"method":"server.client_manager.info","params":{}}"#;
    socket.send(Message::text(info)).await.ok()?;
    while let Some(message) = socket.next().await {
        if let Message::Text(text) = message.ok()?
            && let Some(mode) = mode_reply(&text)
        {
            return Some(mode);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test(start_paused = true)]
    async fn the_cached_report_expires_and_never_crosses_a_lost_connection() {
        let report = json!({
            "machine_type": "Snapmaker U1",
            "serial_number": "U1TEST00000000000001",
            "firmware_version": "2.0.0",
            "nozzle_diameter": [0.4, 0.6, 0.4, 0.4]
        });
        let cached = || Cache {
            next: Some(Instant::now() + REFRESH),
            product: parse(&report),
            mode: Some(ConfiguredMode::Lan),
        };
        let poll = || PrinterStatus {
            state: "connected".to_string(),
            readings: Some(super::super::readings::parse_readings(
                &json!({"extruder1":{"nozzle_diameter":0.8}}),
                true,
            )),
            ..PrinterStatus::unavailable()
        };
        let mut cache = cached();
        let mut first = poll();
        // No network can succeed. Before expiry only the cached report can supply the mode.
        cache.fit(&mut first, "not a URL", None).await;
        let readings = first.readings.unwrap();
        assert_eq!(readings.details.configured_mode, Some(ConfiguredMode::Lan));
        assert!(readings.snapmaker_hardware.is_some());
        assert_eq!(
            readings.toolheads[0].nozzle.as_ref().unwrap().diameter,
            Some(0.8)
        );
        tokio::time::advance(REFRESH).await;
        let mut expired = poll();
        cache.fit(&mut expired, "not a URL", None).await;
        let readings = expired.readings.unwrap();
        assert!(readings.details.configured_mode.is_none());
        assert!(readings.snapmaker_hardware.is_none());
        let mut cache = cached();
        let mut missing = poll();
        missing.readings = None;
        cache.fit(&mut missing, "not a URL", None).await;
        assert!(cache.product.is_none() && cache.mode.is_none() && cache.next.is_none());
    }

    #[test]
    fn only_complete_u1_product_labels_are_identity_evidence() {
        let serial = "U1TEST00000000000001";
        let digest = identity(serial).unwrap();
        assert_ne!(Some(digest), identity("U1TEST00000000000002"));
        assert_eq!(Some(digest), identity(serial));
        for bad in [
            "",
            "unknown",
            "00000000000000000000",
            "U1TEST0000000000000?",
            "U1TEST",
        ] {
            assert!(identity(bad).is_none());
        }
        assert!(parse(&json!({"machine_type":"Other","serial_number":serial})).is_none());
    }

    #[test]
    fn partial_reports_never_renumber_toolheads_or_invent_version_defaults() {
        let mut report = json!({
            "machine_type":"Snapmaker U1","firmware_version":"0.0.0",
            "nozzle_diameter":[null,0.6,-1,0.25]
        });
        let product = parse(&report).unwrap();
        assert!(product.firmware.is_none() && product.hardware.is_none());
        assert_eq!(product.nozzles.len(), 2);
        assert_eq!(product.nozzles[0].0, "T2");
        assert_eq!(product.nozzles[1].0, "T4");
        report["nozzle_diameter"] = json!([0.6, 0.25]);
        report["firmware_version"] = json!("2.0.0\nuntrusted");
        let product = parse(&report).unwrap();
        assert!(product.nozzles.is_empty() && product.firmware.is_none());
    }

    #[test]
    fn only_the_requested_mode_reply_counts() {
        for (raw, expected) in [
            (json!(0), ConfiguredMode::Cloud),
            (json!("Cloud"), ConfiguredMode::Cloud),
            (json!(1), ConfiguredMode::Lan),
            (json!("lan"), ConfiguredMode::Lan),
        ] {
            let text = json!({"id":1,"result":{"link_mode":raw}}).to_string();
            assert_eq!(mode_reply(&text), Some(expected));
        }
        for invalid in [
            json!({"id":2,"result":{"link_mode":0}}),
            json!({"id":1,"result":{"link_mode":8}}),
            json!({"id":1,"error":{"code":-1}}),
            json!({"method":"notify_status_update"}),
        ] {
            assert!(mode_reply(&invalid.to_string()).is_none());
        }
    }
}
