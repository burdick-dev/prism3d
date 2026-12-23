//! Which fans a person may set, and to what: any fan the printer reported with an id, from 0
//! to 100 percent, whether or not it is printing. And the air duct's mode, only while idle.

use super::protocol::Control;
use super::status::AirDuct;
use super::status::Fan;
use super::temperatures::idle;
use crate::numbers;

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No fan with this id, or one the firmware runs itself.
    Unknown,
    /// Below 0 or above 100 percent.
    OutOfRange,
    /// A job is printing or paused, or the printer has not said which.
    Printing,
}

/// Checks a requested fan speed against the fans the printer last reported.
pub fn check(fans: &[Fan], fan: &str, percent: f64) -> Result<Control, Refusal> {
    if !fans.iter().any(|known| known.id.as_deref() == Some(fan)) {
        return Err(Refusal::Unknown);
    }
    if !(0.0..=100.0).contains(&percent) {
        return Err(Refusal::OutOfRange);
    }
    let percent = numbers::truncated(percent.round()).ok_or(Refusal::OutOfRange)?;
    Ok(Control::SetFan {
        fan: fan.to_string(),
        percent,
    })
}

/// Checks a requested air duct mode against the duct the printer last reported.
pub fn check_air_duct(
    duct: Option<&AirDuct>,
    job_state: Option<&str>,
    mode: u8,
) -> Result<Control, Refusal> {
    if !duct.is_some_and(|duct| duct.modes.contains(&mode)) {
        return Err(Refusal::Unknown);
    }
    if !idle(job_state) {
        return Err(Refusal::Printing);
    }
    Ok(Control::SetAirDuct { mode })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_air_duct_switches_to_a_mode_it_offers_only_while_idle() {
        let duct = AirDuct {
            mode: 0,
            modes: vec![0, 1],
        };
        assert_eq!(
            check_air_duct(Some(&duct), Some("idle"), 1),
            Ok(Control::SetAirDuct { mode: 1 })
        );
        assert_eq!(
            check_air_duct(Some(&duct), Some("printing"), 1),
            Err(Refusal::Printing)
        );
        assert_eq!(check_air_duct(Some(&duct), None, 1), Err(Refusal::Printing));
        assert_eq!(
            check_air_duct(Some(&duct), Some("idle"), 2),
            Err(Refusal::Unknown)
        );
        assert_eq!(check_air_duct(None, Some("idle"), 0), Err(Refusal::Unknown));
    }

    fn fans() -> Vec<Fan> {
        vec![
            Fan {
                label: "Part".to_string(),
                percent: 0.0,
                id: Some("fan".to_string()),
            },
            Fan {
                label: "Hotend".to_string(),
                percent: 100.0,
                id: None,
            },
        ]
    }

    #[test]
    fn a_reported_fan_is_set_to_a_whole_percent() {
        assert_eq!(
            check(&fans(), "fan", 49.6),
            Ok(Control::SetFan {
                fan: "fan".to_string(),
                percent: 50
            })
        );
        assert!(check(&fans(), "fan", 0.0).is_ok());
        assert!(check(&fans(), "fan", 100.0).is_ok());
    }

    #[test]
    fn a_speed_outside_0_to_100_is_refused() {
        assert_eq!(check(&fans(), "fan", 100.4), Err(Refusal::OutOfRange));
        assert_eq!(check(&fans(), "fan", -0.4), Err(Refusal::OutOfRange));
        assert_eq!(check(&fans(), "fan", f64::NAN), Err(Refusal::OutOfRange));
    }

    #[test]
    fn a_fan_the_firmware_runs_or_the_printer_never_reported_is_refused() {
        assert_eq!(check(&fans(), "Hotend", 50.0), Err(Refusal::Unknown));
        assert_eq!(
            check(&fans(), "fan_generic exhaust", 50.0),
            Err(Refusal::Unknown)
        );
    }
}
