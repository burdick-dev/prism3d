use serde::Deserialize;

#[derive(Debug, Clone, PartialEq)]
pub struct PrinterStatus {
    pub state: String,
    pub job_state: Option<String>,
    pub job_name: Option<String>,
    pub job_progress: Option<f64>,
    pub nozzle_temp: Option<f64>,
    pub bed_temp: Option<f64>,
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

pub async fn probe(http: &reqwest::Client, address: &str, token: &str) -> Result<(), ()> {
    let response = http
        .get(format!("{address}/server/info"))
        .header("X-Api-Key", token)
        .send()
        .await
        .map_err(|_| ())?;
    if !response.status().is_success() {
        return Err(());
    }
    let body: serde_json::Value = response.json().await.map_err(|_| ())?;
    if body.get("result").is_some() {
        Ok(())
    } else {
        Err(())
    }
}

pub async fn status(
    http: &reqwest::Client,
    address: &str,
    token: &str,
) -> Result<PrinterStatus, ()> {
    let response = http
        .get(format!(
            "{address}/printer/objects/query?print_stats&virtual_sdcard"
        ))
        .header("X-Api-Key", token)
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
    let heaters = heaters(http, address, token).await;
    Ok(PrinterStatus {
        state: "connected".to_string(),
        job_state: stats.as_ref().and_then(|stats| stats.state.clone()),
        job_name: stats.as_ref().and_then(|stats| stats.filename.clone()),
        job_progress: progress,
        nozzle_temp: heaters.nozzle,
        bed_temp: heaters.bed,
    })
}

struct Heaters {
    nozzle: Option<f64>,
    bed: Option<f64>,
}

/// Temperatures are optional. A printer that does not report them stays connected.
async fn heaters(http: &reqwest::Client, address: &str, token: &str) -> Heaters {
    let Ok(response) = http
        .get(format!(
            "{address}/printer/objects/query?extruder&heater_bed"
        ))
        .header("X-Api-Key", token)
        .send()
        .await
    else {
        return Heaters {
            nozzle: None,
            bed: None,
        };
    };
    if !response.status().is_success() {
        return Heaters {
            nozzle: None,
            bed: None,
        };
    }
    let Ok(body) = response.json::<QueryResponse>().await else {
        return Heaters {
            nozzle: None,
            bed: None,
        };
    };
    Heaters {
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
