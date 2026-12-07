use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct PrinterStatus {
    pub state: String,
    pub job_state: Option<String>,
    pub job_name: Option<String>,
    pub job_progress: Option<f64>,
    /// Seconds the current job has spent printing, as Klipper reports it.
    pub print_duration: Option<f64>,
    /// `None` means this poll did not read the heaters, so the stored values stay.
    pub readings: Option<Readings>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Readings {
    /// The active toolhead, or the only one.
    pub nozzle: Option<f64>,
    pub bed: Option<f64>,
    pub chamber: Option<f64>,
    pub toolheads: Vec<Toolhead>,
    /// `None` when the printer does not report what is loaded.
    pub slots: Option<Vec<Slot>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Toolhead {
    pub label: String,
    pub temperature: Option<f64>,
    pub target: Option<f64>,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub index: usize,
    pub loaded: bool,
    pub material: Option<String>,
    pub color: Option<String>,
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
    /// Authorization is on, and the API key that was sent was refused.
    BadToken,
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
    match (protected.status().as_u16(), key) {
        (401 | 403, None) => Err(ProbeError::NeedsToken),
        (401 | 403, Some(_)) => Err(ProbeError::BadToken),
        _ => Err(ProbeError::Unreachable),
    }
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
        print_duration: stats.as_ref().and_then(|stats| stats.print_duration),
        readings: readings(http, address, token).await,
    })
}

fn request(http: &reqwest::Client, url: &str, token: Option<&str>) -> reqwest::RequestBuilder {
    let request = http.get(url);
    match token.map(str::trim).filter(|token| !token.is_empty()) {
        Some(token) => request.header("X-Api-Key", token),
        None => request,
    }
}

/// `None` when a query failed. A missing object in a successful body is a real reading.
///
/// The objects are discovered on each poll, so a printer with four toolheads
/// reports four, and a chamber sensor appears only when the printer has one.
async fn readings(http: &reqwest::Client, address: &str, token: Option<&str>) -> Option<Readings> {
    let listed = request(http, &format!("{address}/printer/objects/list"), token)
        .send()
        .await
        .ok()?;
    if !listed.status().is_success() {
        return None;
    }
    let listed: Value = listed.json().await.ok()?;
    let objects: Vec<&str> = listed
        .pointer("/result/objects")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let wanted = wanted_objects(&objects);
    let query = wanted
        .iter()
        .map(|name| urlencoding::encode(name).into_owned())
        .collect::<Vec<_>>()
        .join("&");
    let response = request(
        http,
        &format!("{address}/printer/objects/query?{query}"),
        token,
    )
    .send()
    .await
    .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body: Value = response.json().await.ok()?;
    Some(parse_readings(body.pointer("/result/status")?))
}

const CHAMBER_SENSORS: [&str; 2] = ["temperature_sensor chamber", "temperature_sensor cavity"];

fn extruder_index(name: &str) -> Option<u32> {
    let suffix = name.strip_prefix("extruder")?;
    if suffix.is_empty() {
        Some(0)
    } else {
        suffix.parse().ok()
    }
}

fn wanted_objects<'a>(objects: &[&'a str]) -> Vec<&'a str> {
    let mut extruders: Vec<(u32, &str)> = objects
        .iter()
        .filter_map(|name| extruder_index(name).map(|index| (index, *name)))
        .collect();
    extruders.sort();
    let mut wanted: Vec<&str> = extruders.into_iter().map(|(_, name)| name).collect();
    for name in ["heater_bed", "toolhead", "print_task_config"] {
        if objects.contains(&name) {
            wanted.push(name);
        }
    }
    if let Some(chamber) = CHAMBER_SENSORS
        .iter()
        .find(|sensor| objects.contains(sensor))
    {
        wanted.push(chamber);
    }
    wanted
}

fn temperature(status: &Value, object: &str) -> Option<f64> {
    status.get(object)?.get("temperature")?.as_f64()
}

fn parse_readings(status: &Value) -> Readings {
    let active = status.pointer("/toolhead/extruder").and_then(Value::as_str);
    let mut extruders: Vec<(u32, &str, &Value)> = status
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| extruder_index(name).map(|index| (index, name.as_str(), value)))
        .collect();
    extruders.sort_by_key(|(index, _, _)| *index);
    let toolheads: Vec<Toolhead> = extruders
        .iter()
        .map(|(index, name, value)| Toolhead {
            label: format!("T{}", index + 1),
            temperature: value.get("temperature").and_then(Value::as_f64),
            target: value.get("target").and_then(Value::as_f64),
            active: extruders.len() > 1 && active == Some(*name),
        })
        .collect();
    let nozzle = toolheads
        .iter()
        .find(|toolhead| toolhead.active)
        .or(toolheads.first())
        .and_then(|toolhead| toolhead.temperature);
    Readings {
        nozzle,
        bed: temperature(status, "heater_bed"),
        chamber: CHAMBER_SENSORS
            .iter()
            .find_map(|sensor| temperature(status, sensor)),
        toolheads,
        slots: status.get("print_task_config").map(parse_slots),
    }
}

/// Snapmaker reports one entry per feed channel in `print_task_config`.
fn parse_slots(config: &Value) -> Vec<Slot> {
    let list = |key: &str| {
        config
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let exist = list("filament_exist");
    let kinds = list("filament_type");
    let colors = list("filament_color_rgba");
    exist
        .iter()
        .enumerate()
        .map(|(index, loaded)| {
            let loaded = loaded.as_bool().unwrap_or(false);
            let material = kinds
                .get(index)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|kind| loaded && !kind.is_empty() && !kind.eq_ignore_ascii_case("none"))
                .map(str::to_string);
            let color = colors
                .get(index)
                .and_then(Value::as_str)
                .filter(|rgba| {
                    loaded && rgba.len() >= 6 && rgba[..6].chars().all(|c| c.is_ascii_hexdigit())
                })
                .map(|rgba| format!("#{}", &rgba[..6]));
            Slot {
                index: index + 1,
                loaded,
                material,
                color,
            }
        })
        .collect()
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
}

#[derive(Deserialize)]
struct VirtualSdcard {
    progress: Option<f64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_toolchanger_reports_every_toolhead_and_marks_the_active_one() {
        let objects = [
            "extruder_offset_calibration",
            "extruder3",
            "extruder",
            "extruder1",
            "extruder2",
            "heater_bed",
            "toolhead",
            "temperature_sensor cavity",
            "print_task_config",
            "tmc2209 extruder",
        ];
        assert_eq!(
            wanted_objects(&objects),
            [
                "extruder",
                "extruder1",
                "extruder2",
                "extruder3",
                "heater_bed",
                "toolhead",
                "print_task_config",
                "temperature_sensor cavity"
            ]
        );
        let status = serde_json::json!({
            "extruder": {"temperature": 22.0, "target": 0.0},
            "extruder1": {"temperature": 23.0, "target": 0.0},
            "extruder2": {"temperature": 210.0, "target": 210.0},
            "extruder3": {"temperature": 21.0, "target": 0.0},
            "toolhead": {"extruder": "extruder2"},
            "heater_bed": {"temperature": 60.0},
            "temperature_sensor cavity": {"temperature": 35.0},
            "print_task_config": {
                "filament_exist": [true, false, true, true],
                "filament_type": ["PLA", "NONE", "NONE", "PETG"],
                "filament_color_rgba": ["FF8800FF", "FFFFFFFF", "00FF00FF", "zzzzzzzz"]
            }
        });
        let readings = parse_readings(&status);
        let labels: Vec<_> = readings
            .toolheads
            .iter()
            .map(|t| t.label.as_str())
            .collect();
        assert_eq!(labels, ["T1", "T2", "T3", "T4"]);
        assert!(readings.toolheads[2].active);
        assert_eq!(readings.toolheads.iter().filter(|t| t.active).count(), 1);
        assert_eq!(readings.nozzle, Some(210.0));
        assert_eq!(readings.bed, Some(60.0));
        assert_eq!(readings.chamber, Some(35.0));
        let slots = readings.slots.unwrap();
        assert_eq!(slots[0].material.as_deref(), Some("PLA"));
        assert_eq!(slots[0].color.as_deref(), Some("#FF8800"));
        assert!(!slots[1].loaded);
        assert_eq!(slots[1].color, None);
        assert!(slots[2].loaded);
        assert_eq!(slots[2].material, None);
        assert_eq!(slots[3].color, None);
    }

    #[test]
    fn a_single_nozzle_is_not_marked_active_and_reports_no_slots() {
        let status = serde_json::json!({
            "extruder": {"temperature": 200.0},
            "toolhead": {"extruder": "extruder"},
            "heater_bed": {"temperature": 55.0}
        });
        let readings = parse_readings(&status);
        assert_eq!(readings.toolheads.len(), 1);
        assert!(!readings.toolheads[0].active);
        assert_eq!(readings.nozzle, Some(200.0));
        assert_eq!(readings.chamber, None);
        assert_eq!(readings.slots, None);
    }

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
