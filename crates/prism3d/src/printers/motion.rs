//! Jogging and homing, only while idle. Until the printer reports an axis homed only Home moves
//! it; a move is one of the steps the printer takes, and stays inside the build volume when the
//! printer reports where the toolhead is; extruding and retracting need a hot nozzle.

use super::protocol::Axis;
use super::protocol::Control;
use super::status::Motion;
use super::temperatures::idle;

/// The steps, in millimetres, a printer that takes any G-code move is offered.
pub const STEPS: [f64; 3] = [1.0, 10.0, 50.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The printer cannot be jogged or homed through Prism3D.
    Unsupported,
    /// A job is printing or paused, or the printer has not said which.
    Printing,
    /// The axis has not been homed since the printer started.
    NotHomed,
    /// The nozzle is too cold to extrude or retract.
    Cold,
    /// Not one of the printer's steps, or past the build volume.
    OutOfRange,
}

/// Checks a move of `distance` millimetres along `axis` against the printer's last report.
pub fn check_jog(
    motion: Option<&Motion>,
    job_state: Option<&str>,
    axis: Axis,
    distance: f64,
) -> Result<Control, Refusal> {
    let motion = motion.ok_or(Refusal::Unsupported)?;
    if !idle(job_state) {
        return Err(Refusal::Printing);
    }
    if !motion.steps.contains(&distance.abs()) {
        return Err(Refusal::OutOfRange);
    }
    let Some(index) = axis.index() else {
        return if motion.can_extrude {
            Ok(Control::Jog { axis, distance })
        } else {
            Err(Refusal::Cold)
        };
    };
    if !motion.homed.contains(axis.letter()) {
        return Err(Refusal::NotHomed);
    }
    if let (Some(position), Some(minimum), Some(maximum)) =
        (motion.position, motion.minimum, motion.maximum)
    {
        let to = position[index] + distance;
        if to < minimum[index] || to > maximum[index] {
            return Err(Refusal::OutOfRange);
        }
    }
    Ok(Control::Jog { axis, distance })
}

/// Checks homing against the printer's last report.
pub fn check_home(motion: Option<&Motion>, job_state: Option<&str>) -> Result<Control, Refusal> {
    motion.ok_or(Refusal::Unsupported)?;
    if !idle(job_state) {
        return Err(Refusal::Printing);
    }
    Ok(Control::Home)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn homed() -> Motion {
        Motion {
            homed: "xyz".to_string(),
            position: Some([10.0, 100.0, 5.0]),
            minimum: Some([0.0, 0.0, -2.0]),
            maximum: Some([270.0, 270.0, 250.0]),
            can_extrude: true,
            steps: STEPS.to_vec(),
            ..Motion::default()
        }
    }

    #[test]
    fn an_idle_homed_printer_moves_each_axis_by_a_step() {
        for axis in [Axis::X, Axis::Y, Axis::Z, Axis::E] {
            assert_eq!(
                check_jog(Some(&homed()), Some("standby"), axis, -1.0),
                Ok(Control::Jog {
                    axis,
                    distance: -1.0
                })
            );
        }
        assert_eq!(
            check_home(Some(&homed()), Some("complete")),
            Ok(Control::Home)
        );
    }

    #[test]
    fn nothing_moves_while_printing_or_paused_or_when_the_state_is_unknown() {
        for state in [Some("printing"), Some("paused"), None] {
            assert_eq!(
                check_jog(Some(&homed()), state, Axis::X, 10.0),
                Err(Refusal::Printing)
            );
            assert_eq!(check_home(Some(&homed()), state), Err(Refusal::Printing));
        }
    }

    #[test]
    fn until_an_axis_is_homed_only_home_is_allowed() {
        let unhomed = Motion {
            homed: "xy".to_string(),
            ..homed()
        };
        assert_eq!(
            check_jog(Some(&unhomed), Some("standby"), Axis::Z, 1.0),
            Err(Refusal::NotHomed)
        );
        assert!(check_jog(Some(&unhomed), Some("standby"), Axis::X, 1.0).is_ok());
        assert_eq!(
            check_home(Some(&unhomed), Some("standby")),
            Ok(Control::Home)
        );
    }

    #[test]
    fn a_move_past_the_build_volume_or_not_one_of_the_printers_steps_is_refused() {
        let at = |axis, distance| check_jog(Some(&homed()), Some("standby"), axis, distance);
        assert_eq!(at(Axis::X, -50.0), Err(Refusal::OutOfRange));
        assert!(at(Axis::X, -10.0).is_ok());
        assert_eq!(at(Axis::Z, -10.0), Err(Refusal::OutOfRange));
        assert_eq!(at(Axis::Y, 51.0), Err(Refusal::OutOfRange));
        assert_eq!(at(Axis::Y, 5.0), Err(Refusal::OutOfRange));
        assert_eq!(at(Axis::Y, 0.0), Err(Refusal::OutOfRange));
        assert_eq!(at(Axis::Y, f64::NAN), Err(Refusal::OutOfRange));
        let unknown = Motion {
            position: None,
            ..homed()
        };
        assert!(check_jog(Some(&unknown), Some("standby"), Axis::X, -50.0).is_ok());
    }

    #[test]
    fn extruding_needs_a_hot_nozzle_but_not_homing() {
        let cold = Motion {
            homed: String::new(),
            can_extrude: false,
            ..homed()
        };
        assert_eq!(
            check_jog(Some(&cold), Some("standby"), Axis::E, 10.0),
            Err(Refusal::Cold)
        );
        let hot = Motion {
            can_extrude: true,
            ..cold
        };
        assert!(check_jog(Some(&hot), Some("standby"), Axis::E, -10.0).is_ok());
    }

    #[test]
    fn a_printer_that_reports_no_motion_cannot_be_jogged_or_homed() {
        assert_eq!(
            check_jog(None, Some("standby"), Axis::X, 1.0),
            Err(Refusal::Unsupported)
        );
        assert_eq!(check_home(None, Some("standby")), Err(Refusal::Unsupported));
    }
}
