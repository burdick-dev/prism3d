//! The nozzle configured on each extruder: Klipper's `nozzle_diameter` and `max_temp`. The
//! configuration changes only when Klipper restarts, so a session reads it once per connection.

use serde_json::Value;

use super::request;
use crate::printers::nozzle_cache::Labelled;
use crate::printers::status::NozzleInfo;

/// Each extruder's nozzle, by the label its heater has: `T1` for `extruder`, `T2` for
/// `extruder1`, and so on.
pub(super) async fn nozzles(
    http: &reqwest::Client,
    address: &str,
    token: Option<&str>,
) -> Option<Labelled> {
    let url = format!("{address}/printer/objects/query?configfile=settings");
    let response = request(http, &url, token).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body: Value = response.json().await.ok()?;
    Some(parse(body.pointer("/result/status/configfile/settings")?))
}

fn parse(settings: &Value) -> Labelled {
    let mut extruders: Vec<(u32, &Value)> = settings
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, section)| {
            let suffix = name.strip_prefix("extruder")?;
            let index = if suffix.is_empty() {
                0
            } else {
                suffix.parse().ok()?
            };
            Some((index, section))
        })
        .collect();
    extruders.sort_by_key(|(index, _)| *index);
    extruders
        .into_iter()
        .map(|(index, section)| {
            let nozzle = NozzleInfo {
                diameter: section.get("nozzle_diameter").and_then(Value::as_f64),
                max_temp: section.get("max_temp").and_then(Value::as_f64),
                ..NozzleInfo::default()
            };
            (format!("T{}", index + 1), nozzle)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_extruder_gives_its_nozzle_size_and_limit_in_order() {
        let settings = serde_json::json!({
            "extruder1": {"nozzle_diameter": 0.6, "max_temp": 300.0},
            "extruder": {"nozzle_diameter": 0.4, "max_temp": 300.0},
            "extruder_stepper belt": {"nozzle_diameter": 9.9},
            "heater_bed": {"max_temp": 120.0}
        });
        let nozzles = parse(&settings);
        let sizes: Vec<_> = nozzles
            .iter()
            .map(|(label, n)| (label.as_str(), n.diameter, n.max_temp))
            .collect();
        assert_eq!(
            sizes,
            [
                ("T1", Some(0.4), Some(300.0)),
                ("T2", Some(0.6), Some(300.0))
            ]
        );
    }
}
