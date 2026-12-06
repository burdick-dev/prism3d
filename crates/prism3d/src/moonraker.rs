use serde::Deserialize;

#[derive(Debug, Clone, PartialEq)]
pub struct PrinterStatus {
    pub state: String,
    pub job_state: Option<String>,
    pub job_name: Option<String>,
    pub job_progress: Option<f64>,
    /// `None` means this poll did not read temperatures, so the stored values stay.
    pub temperatures: Option<Temperatures>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Temperatures {
    pub nozzle: Option<f64>,
    pub bed: Option<f64>,
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeError {
    Unreachable,
    /// Authorization is on, and this caller was refused without an API key.
    NeedsToken,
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
        .map_err(|_| ProbeError::Unreachable)?;
    if !response.status().is_success() {
        return Err(ProbeError::Unreachable);
    }
    let body: serde_json::Value = response.json().await.map_err(|_| ProbeError::Unreachable)?;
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
    .map_err(|_| ProbeError::Unreachable)?;
    if protected.status().is_success() {
        return Ok(());
    }
    if protected.status().as_u16() == 401 && key.is_none() {
        return Err(ProbeError::NeedsToken);
    }
    Err(ProbeError::Unreachable)
}

pub async fn status(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
) -> Result<PrinterStatus, ()> {
    let response = request(
        http,
        &format!("{address}/printer/objects/query?print_stats&virtual_sdcard"),
        token,
    )
    .send()
    .await
    .map_err(|_| ())?;
    if !response.status().is_success() {
        return Err(());
    }
    let body: QueryResponse = response.json().await.map_err(|_| ())?;
    let stats = body.result.status.print_stats;
    let progress = body
        .result
        .status
        .virtual_sdcard
        .and_then(|card| card.progress);
    Ok(PrinterStatus {
        state: "connected".to_string(),
        job_state: stats.as_ref().and_then(|stats| stats.state.clone()),
        job_name: stats.as_ref().and_then(|stats| stats.filename.clone()),
        job_progress: progress,
        temperatures: heaters(http, address, token).await,
    })
}

fn request(http: &reqwest::Client, url: &str, token: Option<&str>) -> reqwest::RequestBuilder {
    let request = http.get(url);
    match token.map(str::trim).filter(|token| !token.is_empty()) {
        Some(token) => request.header("X-Api-Key", token),
        None => request,
    }
}

/// `None` when the heater query failed. A missing object in a successful body is a real reading.
async fn heaters(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
) -> Option<Temperatures> {
    let response = request(
        http,
        &format!("{address}/printer/objects/query?extruder&heater_bed"),
        token,
    )
    .send()
    .await
    .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body = response.json::<QueryResponse>().await.ok()?;
    Some(Temperatures {
        nozzle: body
            .result
            .status
            .extruder
            .and_then(|heater| heater.temperature),
        bed: body
            .result
            .status
            .heater_bed
            .and_then(|heater| heater.temperature),
    })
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
    extruder: Option<Heater>,
    heater_bed: Option<Heater>,
}

#[derive(Deserialize)]
struct Heater {
    temperature: Option<f64>,
}

#[derive(Deserialize)]
struct PrintStats {
    state: Option<String>,
    filename: Option<String>,
}

#[derive(Deserialize)]
struct VirtualSdcard {
    progress: Option<f64>,
}

#[cfg(test)]
mod tests {
    use super::normalize_address;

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
