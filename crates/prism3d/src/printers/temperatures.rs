//! Which heaters a person may set, and to what. A temperature is set only while the printer is
//! idle, and never above the heater's limit; Off is always allowed then. A heater with a fault
//! raised can only be turned off. The printer's reported maximum for a nozzle wins over the
//! default limit.

use super::Model;
use super::Protocol;
use super::protocol::Control;
use super::protocol::Heater;
use super::status::Toolhead;
use crate::numbers;

/// Limits when the printer reports none, in degrees. A chamber's limit is its model's.
const NOZZLE_LIMIT: f64 = 300.0;
const BED_LIMIT: f64 = 120.0;

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A job is printing or paused, or the printer has not said which.
    Printing,
    /// No such heater on this printer, or one Prism3D cannot set on it.
    Unknown,
    /// Below zero or above the heater's limit.
    OutOfRange,
    /// Anything but Off for a heater the printer reports a fault on.
    Fault,
}

/// Whether a job state is idle. An unknown state is not: a heater is set only when the printer
/// is known not to be printing.
pub fn idle(job_state: Option<&str>) -> bool {
    job_state.is_some_and(|state| !matches!(state, "printing" | "paused"))
}

/// The heaters a person can set on this printer: its toolheads by label, `bed`, and `chamber`.
pub fn settable(model: &Model, toolheads: &[Toolhead], bed: bool) -> Vec<String> {
    if model.protocol == Protocol::PrusaLink {
        return Vec::new();
    }
    let mut heaters: Vec<String> = toolheads
        .iter()
        .map(|toolhead| toolhead.label.clone())
        .collect();
    if bed {
        heaters.push("bed".to_string());
    }
    if model.protocol == Protocol::Bambu && model.chamber_limit.is_some() {
        heaters.push("chamber".to_string());
    }
    heaters
}

/// Checks a requested temperature and turns it into the control to send.
pub fn check(
    model: &Model,
    toolheads: &[Toolhead],
    bed: bool,
    job_state: Option<&str>,
    heater: &str,
    target: f64,
) -> Result<Control, Refusal> {
    if !idle(job_state) {
        return Err(Refusal::Printing);
    }
    if !settable(model, toolheads, bed)
        .iter()
        .any(|name| name == heater)
    {
        return Err(Refusal::Unknown);
    }
    let (which, limit) = match heater {
        "bed" => (Heater::Bed, BED_LIMIT),
        "chamber" => (Heater::Chamber, model.chamber_limit.map_or(0.0, f64::from)),
        label => nozzle(toolheads, label).ok_or(Refusal::Unknown)?,
    };
    // Whole degrees, which every printer takes, checked after rounding so 280.6 cannot pass a
    // limit of 280 and be sent as 281.
    let rounded = target.round();
    if !rounded.is_finite() || rounded < 0.0 || rounded > limit {
        return Err(Refusal::OutOfRange);
    }
    let target = numbers::truncated::<u16>(rounded).ok_or(Refusal::OutOfRange)?;
    Ok(Control::SetTemperature {
        heater: which,
        target,
    })
}

/// `control` if it may be sent to a heater the printer reports a fault on, when `fault`: only Off.
pub fn off_only(control: Control, fault: bool) -> Result<Control, Refusal> {
    match control {
        Control::SetTemperature { target, .. } if fault && target != 0 => Err(Refusal::Fault),
        control => Ok(control),
    }
}

/// A toolhead's nozzle by its label: `T1` to `Tn` by number, or `Left` and `Right`.
fn nozzle(toolheads: &[Toolhead], label: &str) -> Option<(Heater, f64)> {
    let toolhead = toolheads.iter().find(|toolhead| toolhead.label == label)?;
    let index = match label {
        "Right" => 0,
        "Left" => 1,
        numbered => numbered
            .strip_prefix('T')?
            .parse::<u8>()
            .ok()?
            .checked_sub(1)?,
    };
    let limit = toolhead
        .nozzle
        .as_ref()
        .and_then(|nozzle| nozzle.max_temp)
        .unwrap_or(NOZZLE_LIMIT);
    let heater = Heater::Nozzle {
        index,
        // Left and Right always name their extruder, even when one reading is missing.
        several: toolheads.len() > 1 || matches!(label, "Left" | "Right"),
    };
    Some((heater, limit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printers::models;
    use crate::printers::status::NozzleInfo;

    fn toolhead(label: &str, max: Option<f64>) -> Toolhead {
        Toolhead {
            label: label.to_string(),
            nozzle: max.map(|max| NozzleInfo {
                max_temp: Some(max),
                ..NozzleInfo::default()
            }),
            ..Toolhead::default()
        }
    }

    #[test]
    fn klipper_toolheads_and_the_bed_can_be_set_but_not_while_printing() {
        let u1 = models::find("snapmaker-u1").unwrap();
        let heads = [toolhead("T1", None), toolhead("T2", Some(280.0))];
        assert_eq!(settable(u1, &heads, true), ["T1", "T2", "bed"]);
        assert_eq!(
            check(u1, &heads, true, Some("standby"), "T2", 220.4),
            Ok(Control::SetTemperature {
                heater: Heater::Nozzle {
                    index: 1,
                    several: true
                },
                target: 220
            })
        );
        assert_eq!(
            check(u1, &heads, true, Some("printing"), "T1", 220.0),
            Err(Refusal::Printing)
        );
        assert_eq!(
            check(u1, &heads, true, Some("paused"), "bed", 0.0),
            Err(Refusal::Printing)
        );
        assert_eq!(
            check(u1, &heads, true, Some("standby"), "chamber", 40.0),
            Err(Refusal::Unknown)
        );
    }

    #[test]
    fn a_target_above_the_nozzles_own_limit_or_below_zero_is_refused_and_off_is_fine() {
        let u1 = models::find("snapmaker-u1").unwrap();
        let heads = [toolhead("T1", None), toolhead("T2", Some(280.0))];
        assert_eq!(
            check(u1, &heads, true, Some("standby"), "T2", 290.0),
            Err(Refusal::OutOfRange)
        );
        assert_eq!(
            check(u1, &heads, true, Some("standby"), "T1", 300.0).map(|_| ()),
            Ok(())
        );
        assert_eq!(
            check(u1, &heads, true, Some("standby"), "bed", -5.0),
            Err(Refusal::OutOfRange)
        );
        assert_eq!(
            check(u1, &heads, true, Some("standby"), "bed", f64::NAN),
            Err(Refusal::OutOfRange)
        );
        assert_eq!(
            check(u1, &heads, true, Some("standby"), "bed", 0.0),
            Ok(Control::SetTemperature {
                heater: Heater::Bed,
                target: 0
            })
        );
    }

    #[test]
    fn bambu_left_and_right_and_a_heated_chamber_but_nothing_on_prusalink() {
        let h2d = models::find("bambu-h2d").unwrap();
        let heads = [
            toolhead("Left", Some(350.0)),
            toolhead("Right", Some(350.0)),
        ];
        assert_eq!(
            settable(h2d, &heads, true),
            ["Left", "Right", "bed", "chamber"]
        );
        assert_eq!(
            check(h2d, &heads, true, Some("standby"), "Left", 330.0),
            Ok(Control::SetTemperature {
                heater: Heater::Nozzle {
                    index: 1,
                    several: true
                },
                target: 330
            })
        );
        assert_eq!(
            check(h2d, &heads, true, Some("standby"), "chamber", 70.0),
            Err(Refusal::OutOfRange)
        );
        let x1c = models::find("bambu-x1c").unwrap();
        assert!(!settable(x1c, &[toolhead("T1", None)], true).contains(&"chamber".to_string()));
        let core = models::find("prusa-core-one").unwrap();
        assert!(settable(core, &[toolhead("T1", None)], true).is_empty());
    }

    #[test]
    fn an_unknown_job_state_a_rounded_target_over_the_limit_and_a_lone_left_are_handled() {
        let u1 = models::find("snapmaker-u1").unwrap();
        let heads = [toolhead("T1", Some(280.0))];
        assert_eq!(
            check(u1, &heads, true, None, "T1", 200.0),
            Err(Refusal::Printing)
        );
        assert_eq!(
            check(u1, &heads, true, Some("standby"), "T1", 280.6),
            Err(Refusal::OutOfRange)
        );
        assert_eq!(
            check(u1, &heads, true, Some("standby"), "T1", 280.4).map(|_| ()),
            Ok(())
        );
        let h2d = models::find("bambu-h2d").unwrap();
        assert_eq!(
            check(
                h2d,
                &[toolhead("Left", None)],
                true,
                Some("standby"),
                "Left",
                220.0
            ),
            Ok(Control::SetTemperature {
                heater: Heater::Nozzle {
                    index: 1,
                    several: true
                },
                target: 220
            })
        );
    }

    #[test]
    fn an_x1e_chamber_stops_at_60_where_the_h2_printers_go_to_65() {
        let x1e = models::find("bambu-x1e").unwrap();
        let heads = [toolhead("T1", None)];
        assert_eq!(
            check(x1e, &heads, true, Some("standby"), "chamber", 62.0),
            Err(Refusal::OutOfRange)
        );
        let h2c = models::find("bambu-h2c").unwrap();
        assert_eq!(
            check(h2c, &heads, true, Some("standby"), "chamber", 62.0).map(|_| ()),
            Ok(())
        );
    }

    #[test]
    fn a_heater_with_a_fault_can_only_be_turned_off() {
        let u1 = models::find("snapmaker-u1").unwrap();
        let heads = [toolhead("T1", None)];
        let set = |target| check(u1, &heads, true, Some("standby"), "bed", target).unwrap();
        assert_eq!(off_only(set(60.0), true), Err(Refusal::Fault));
        assert_eq!(off_only(set(0.0), true), Ok(set(0.0)));
        assert_eq!(off_only(set(60.0), false), Ok(set(60.0)));
    }
}
