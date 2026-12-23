//! Moonraker, the API in front of Klipper. Used by the Snapmaker U1 and other Klipper printers.

mod config;
mod control;
mod details;
mod feed_channels;
mod file_transfer;
mod job_id;
mod readings;
mod snapmaker_u1;
mod thumbnail;
mod u1_metadata;
pub(super) mod webcams;

pub use control::control;
pub(super) use file_transfer::FileTransfer;
pub use thumbnail::thumbnail;

use serde::Deserialize;
use serde_json::Value;

use super::errors::Raised;
use super::models::Model;
use super::nozzle_cache::NozzleCache;
use super::protocol::ProbeError;
use super::status::PrinterStatus;

/// Accepts a host or an origin. A missing port uses Moonraker's 7125.
pub fn normalize_address(input: &str) -> Result<String, &'static str> {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("address is required");
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let Some((scheme, rest)) = with_scheme.split_once("://") else {
        return Err("address must be http or https");
    };
    if scheme != "http" && scheme != "https" {
        return Err("address must be http or https");
    }
    if rest.is_empty() || rest.contains([' ', '@', '#', '?', '\\']) || rest.contains('/') {
        return Err("address must be the Moonraker host");
    }
    let has_port = if let Some(host) = rest.strip_prefix('[') {
        host.contains("]:")
    } else {
        rest.contains(':')
    };
    if has_port {
        Ok(with_scheme)
    } else {
        Ok(format!("{with_scheme}:7125"))
    }
}

/// `/server/info` is open even when Moonraker authorization is on. A key is
/// required only when that component is loaded and a protected request is refused.
pub async fn probe(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
) -> Result<(), ProbeError> {
    let response = request(http, &format!("{address}/server/info"), None)
        .send()
        .await
        .map_err(|_transport| ProbeError::Unreachable)?;
    if !response.status().is_success() {
        return Err(ProbeError::Unreachable);
    }
    let body: serde_json::Value = response
        .json()
        .await
        .map_err(|_unreadable| ProbeError::Unreachable)?;
    let Some(result) = body.get("result") else {
        return Err(ProbeError::Unreachable);
    };
    let authorization = result
        .get("components")
        .and_then(|components| components.as_array())
        .is_some_and(|components| {
            components
                .iter()
                .any(|component| component.as_str() == Some("authorization"))
        });
    if !authorization {
        return Ok(());
    }
    let key = token.map(str::trim).filter(|token| !token.is_empty());
    let protected = request(
        http,
        &format!("{address}/printer/objects/query?print_stats"),
        key,
    )
    .send()
    .await
    .or(Err(ProbeError::Unreachable))?;
    if protected.status().is_success() {
        return Ok(());
    }
    match (protected.status().as_u16(), key) {
        (401 | 403, None) => Err(ProbeError::NeedsToken),
        (401 | 403, Some(_)) => Err(ProbeError::BadToken),
        _ => Err(ProbeError::Unreachable),
    }
}

/// A session's view of one Moonraker printer: its configured nozzles, read once per connection,
/// and its id for the current job.
#[derive(Default)]
pub struct Live {
    nozzles: NozzleCache,
    jobs: job_id::JobIds,
    u1: u1_metadata::Cache,
}

impl Live {
    pub async fn status(
        &mut self,
        http: &reqwest::Client,
        address: &str,
        token: Option<&str>,
        model: &Model,
    ) -> Result<PrinterStatus, ()> {
        let Ok(mut status) = status(http, address, token, model).await else {
            // Klipper may have restarted with a new configuration by the time it answers again.
            self.nozzles.forget();
            self.jobs.forget();
            self.u1 = u1_metadata::Cache::default();
            return Err(());
        };
        if model.is_snapmaker_u1() {
            self.u1.fit(&mut status, address, token).await;
        }
        self.nozzles
            .fit(&mut status, config::nozzles(http, address, token))
            .await;
        status.job_id = self.jobs.id(http, address, token, &status).await;
        Ok(status)
    }
}

async fn status(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
    model: &Model,
) -> Result<PrinterStatus, ()> {
    let response = request(
        http,
        &format!("{address}/printer/objects/query?print_stats&virtual_sdcard"),
        token,
    )
    .send()
    .await
    .map_err(|_transport| ())?;
    if !response.status().is_success() {
        return Err(());
    }
    let body: QueryResponse = response.json().await.map_err(|_unreadable| ())?;
    let stats = body.result.status.print_stats;
    let progress = body
        .result
        .status
        .virtual_sdcard
        .and_then(|card| card.progress);
    let mut readings = readings::readings(http, address, token, model.is_snapmaker_u1()).await;
    // A pause or job change during the readings query must not pair its layer with this job.
    if let (Some(stats), Some(readings)) = (&stats, &mut readings) {
        details::read_layers(&stats.info, &mut readings.details);
    }
    Ok(PrinterStatus {
        state: "connected".to_string(),
        errors: stats
            .as_ref()
            .map(|stats| errors(stats, model))
            .unwrap_or_default(),
        job_state: stats.as_ref().and_then(|stats| stats.state.clone()),
        job_name: stats.as_ref().and_then(|stats| stats.filename.clone()),
        job_id: None,
        job_progress: progress,
        filament_flowed: stats
            .as_ref()
            .and_then(|stats| stats.filament_used.as_f64())
            .is_some_and(|mm| mm > 0.0),
        print_duration: stats.as_ref().and_then(|stats| stats.print_duration),
        remaining_seconds: None,
        readings,
    })
}

pub(super) fn request(
    http: &reqwest::Client,
    url: &str,
    token: Option<&str>,
) -> reqwest::RequestBuilder {
    with_key(http.get(url), token)
}

pub(super) fn with_key(
    request: reqwest::RequestBuilder,
    token: Option<&str>,
) -> reqwest::RequestBuilder {
    match token.map(str::trim).filter(|token| !token.is_empty()) {
        Some(token) => request.header("X-Api-Key", token),
        None => request,
    }
}

#[derive(Deserialize)]
struct QueryResponse {
    result: QueryResult,
}

#[derive(Deserialize)]
struct QueryResult {
    status: QueryStatus,
}

#[derive(Deserialize)]
struct QueryStatus {
    print_stats: Option<PrintStats>,
    virtual_sdcard: Option<VirtualSdcard>,
}

#[derive(Deserialize)]
struct PrintStats {
    state: Option<String>,
    filename: Option<String>,
    print_duration: Option<f64>,
    // A malformed optional counter must not break the entire device poll.
    #[serde(default)]
    filament_used: Value,
    #[serde(default)]
    info: Value,
    /// Klipper's words for why a print ended on an error.
    message: Option<String>,
    /// A Snapmaker extension. Unexpected shapes must not break the ordinary Moonraker poll.
    exception: Option<Value>,
}

fn errors(stats: &PrintStats, model: &Model) -> Vec<Raised> {
    if model.is_snapmaker_u1()
        && let Some(raised) =
            snapmaker_u1::job_fault(stats.state.as_deref(), stats.exception.as_ref())
    {
        return vec![raised];
    }
    if stats.state.as_deref() != Some("error") {
        return Vec::new();
    }
    // Preserve ordinary Klipper's failure text when there is no supported structured fault.
    // Postgres cannot store a NUL.
    let said = stats.message.as_deref().map(|text| text.replace('\0', ""));
    let failed = Raised::new("printer.failed");
    vec![match said
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        Some(said) => failed.saying(said.to_string()),
        None => failed,
    }]
}

#[derive(Deserialize)]
struct VirtualSdcard {
    progress: Option<f64>,
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_job_klipper_ended_on_an_error_is_a_failed_print_in_klippers_words() {
        let stats = |state: &str, message: &str| super::PrintStats {
            state: Some(state.to_string()),
            filename: None,
            print_duration: None,
            filament_used: serde_json::Value::Null,
            info: serde_json::Value::Null,
            message: Some(message.to_string()),
            exception: None,
        };
        let generic = crate::printers::models::resolve(None);
        let failed = super::errors(&stats("error", " Heater extruder\0 not heating "), generic);
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].message, "printer.failed");
        assert_eq!(
            failed[0].said.as_deref(),
            Some("Heater extruder not heating")
        );
        assert_eq!(super::errors(&stats("error", "  "), generic)[0].said, None);
        assert!(super::errors(&stats("printing", ""), generic).is_empty());
    }

    use super::*;

    #[test]
    fn missing_port_uses_moonraker_default() {
        assert_eq!(
            normalize_address("snapmaker.local").unwrap(),
            "http://snapmaker.local:7125"
        );
        assert_eq!(
            normalize_address("http://snapmaker.local:4408").unwrap(),
            "http://snapmaker.local:4408"
        );
        assert_eq!(
            normalize_address("http://[::1]").unwrap(),
            "http://[::1]:7125"
        );
        assert!(normalize_address("http://printer.example/printer").is_err());
        assert!(normalize_address("").is_err());
    }
}
