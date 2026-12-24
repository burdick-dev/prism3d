//! Tailscale's API, as far as the allowlist needs it: the tailnet's devices (ADR 0025). Only
//! [`super`] calls it, and only while Settings keeps a credential.

use std::net::IpAddr;
use std::time::Duration;

use chrono::DateTime;
use chrono::Utc;
use serde::Deserialize;

/// Where Tailscale's API is unless `TAILSCALE_API_URL` says otherwise.
pub const DEFAULT_API: &str = "https://api.tailscale.com";

/// A request to Tailscale's API waits this long before it counts as unreachable.
const TIMEOUT: Duration = Duration::from_secs(10);

/// What Settings keeps to read the tailnet: an API access token, or an OAuth client's secret with
/// its id.
pub struct Credential {
    pub client_id: Option<String>,
    pub secret: String,
}

/// Tailscale's API at `base`, such as `https://api.tailscale.com`.
#[derive(Clone)]
pub struct Api {
    http: reqwest::Client,
    base: String,
}

/// A device on the tailnet, as the allowlist offers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// Tailscale's node id.
    pub id: String,
    /// The first label of its MagicDNS name, such as `voron`.
    pub name: String,
    pub os: String,
    pub addresses: Vec<IpAddr>,
    pub online: bool,
    pub last_seen: Option<DateTime<Utc>>,
}

/// The tailnet's devices and its name, such as `example-tailnet.ts.net`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tailnet {
    pub name: Option<String>,
    pub devices: Vec<Device>,
}

/// Why Tailscale could not supply the tailnet. Never carries a credential or upstream body.
#[derive(Debug, thiserror::Error)]
pub enum ReadFailure {
    #[error("Tailscale's API could not be reached.")]
    Unreachable,
    #[error("Tailscale's API answered something Prism3D could not read.")]
    InvalidReply,
    #[error(
        "Tailscale refused the credential. It may have expired, been revoked, or not be \
         allowed to read devices."
    )]
    CredentialRefused,
    #[error("Tailscale's API answered {0}. Try again later.")]
    UpstreamStatus(u16),
}

impl ReadFailure {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unreachable => "tailscale_unreachable",
            Self::InvalidReply => "tailscale_invalid_reply",
            Self::CredentialRefused => "tailscale_credential_refused",
            Self::UpstreamStatus(_) => "tailscale_upstream_error",
        }
    }
}

/// A device as Tailscale's API lists it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    #[serde(default)]
    node_id: String,
    #[serde(default)]
    id: String,
    /// Its MagicDNS name, such as `voron.example-tailnet.ts.net`.
    #[serde(default)]
    name: String,
    #[serde(default)]
    hostname: String,
    #[serde(default)]
    os: String,
    #[serde(default)]
    addresses: Vec<String>,
    #[serde(default)]
    last_seen: Option<String>,
    #[serde(default)]
    connected_to_control: bool,
}

#[derive(Deserialize)]
struct Devices {
    devices: Vec<Listed>,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

impl Api {
    pub fn new(base: &str) -> Self {
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .build()
            .unwrap_or_default();
        Self {
            http,
            base: base.trim_end_matches('/').to_string(),
        }
    }

    /// The tailnet's devices, or why they could not be read.
    pub async fn tailnet(&self, credential: &Credential) -> Result<Tailnet, ReadFailure> {
        let token = match &credential.client_id {
            Some(client_id) => self.exchange(client_id, &credential.secret).await?,
            None => credential.secret.clone(),
        };
        let response = self
            .http
            .get(format!("{}/api/v2/tailnet/-/devices", self.base))
            .bearer_auth(token)
            .send()
            .await
            .map_err(unreachable_api)?;
        let devices: Devices = answered(response).await?;
        Ok(tailnet(devices.devices))
    }

    /// An access token for an OAuth client.
    async fn exchange(&self, client_id: &str, secret: &str) -> Result<String, ReadFailure> {
        let response = self
            .http
            .post(format!("{}/api/v2/oauth/token", self.base))
            .form(&[("client_id", client_id), ("client_secret", secret)])
            .send()
            .await
            .map_err(unreachable_api)?;
        let token: Token = answered(response).await?;
        Ok(token.access_token)
    }
}

/// Why goes to the log, without the address; Settings shows only that the API was not reached.
fn unreachable_api(error: reqwest::Error) -> ReadFailure {
    tracing::warn!(error = %error.without_url(), "Tailscale's API was not reached");
    ReadFailure::Unreachable
}

/// The body of a successful answer, or why the answer was not one.
async fn answered<T: for<'de> Deserialize<'de>>(
    response: reqwest::Response,
) -> Result<T, ReadFailure> {
    match response.status().as_u16() {
        200..=299 => response
            .json()
            .await
            .map_err(|_unread| ReadFailure::InvalidReply),
        401 | 403 => Err(ReadFailure::CredentialRefused),
        status => Err(ReadFailure::UpstreamStatus(status)),
    }
}

/// The devices Tailscale listed, each with a name and at least one address, and the tailnet's
/// name read from their MagicDNS names.
fn tailnet(listed: Vec<Listed>) -> Tailnet {
    let name = listed
        .iter()
        .find_map(|device| device.name.split_once('.').map(|(_, tailnet)| tailnet))
        .filter(|tailnet| !tailnet.is_empty())
        .map(|tailnet| tailnet.trim_end_matches('.').to_string());
    let devices = listed.into_iter().filter_map(device).collect();
    Tailnet { name, devices }
}

fn device(listed: Listed) -> Option<Device> {
    let id = if listed.node_id.is_empty() {
        listed.id
    } else {
        listed.node_id
    };
    let label = listed.name.split('.').next().unwrap_or_default();
    let name: String = if label.is_empty() {
        listed.hostname
    } else {
        label.to_string()
    };
    let name: String = name.trim().chars().take(80).collect();
    let addresses: Vec<IpAddr> = listed
        .addresses
        .iter()
        .filter_map(|address| address.parse().ok())
        .collect();
    if id.is_empty() || name.is_empty() || addresses.is_empty() {
        return None;
    }
    Some(Device {
        id,
        name,
        os: listed.os,
        addresses,
        online: listed.connected_to_control,
        last_seen: listed.last_seen.and_then(|seen| seen.parse().ok()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(json: serde_json::Value) -> Vec<Listed> {
        serde_json::from_value::<Devices>(json)
            .map(|devices| devices.devices)
            .unwrap_or_default()
    }

    #[test]
    fn a_device_is_named_by_its_magicdns_label_and_keeps_only_real_addresses() {
        let found = tailnet(listed(serde_json::json!({ "devices": [{
            "nodeId": "nVoron",
            "id": "123",
            "name": "voron.example-tailnet.ts.net",
            "hostname": "Voron 2.4",
            "os": "linux",
            "addresses": ["100.101.2.3", "fd7a:115c:a1e0::3", "not an address"],
            "lastSeen": "2026-12-18T09:41:00Z",
            "connectedToControl": true
        }]})));
        assert_eq!(found.name.as_deref(), Some("example-tailnet.ts.net"));
        let voron = &found.devices[0];
        assert_eq!(voron.id, "nVoron");
        assert_eq!(voron.name, "voron");
        assert_eq!(
            voron.addresses,
            [
                "100.101.2.3"
                    .parse::<IpAddr>()
                    .unwrap_or(IpAddr::from([0; 4])),
                "fd7a:115c:a1e0::3"
                    .parse::<IpAddr>()
                    .unwrap_or(IpAddr::from([0; 4]))
            ]
        );
        assert!(voron.online);
        assert!(voron.last_seen.is_some());
    }

    #[test]
    fn a_device_without_a_magicdns_name_uses_its_hostname_and_one_without_addresses_is_left_out() {
        let found = tailnet(listed(serde_json::json!({ "devices": [
            { "id": "1", "hostname": "octopi", "addresses": ["100.70.12.9"] },
            { "nodeId": "n2", "name": "printer.example-tailnet.ts.net", "addresses": [] },
            { "name": "nameless.example-tailnet.ts.net", "addresses": ["100.70.12.10"] }
        ]})));
        assert_eq!(found.devices.len(), 1);
        assert_eq!(found.devices[0].name, "octopi");
        assert_eq!(found.devices[0].id, "1");
        assert!(!found.devices[0].online);
        assert_eq!(found.name.as_deref(), Some("example-tailnet.ts.net"));
    }

    #[test]
    fn a_tailnet_with_no_magicdns_names_has_no_name() {
        let found = tailnet(listed(serde_json::json!({ "devices": [
            { "id": "1", "hostname": "octopi", "addresses": ["100.70.12.9"] }
        ]})));
        assert_eq!(found.name, None);
    }
}
