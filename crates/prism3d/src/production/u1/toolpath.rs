//! Interpret only the direct, linear subset of an Orca U1 export. Never use
//! thumbnail, first-layer or bounding-box comments as evidence of the path.
use std::str::SplitAsciiWhitespace;

use rust_decimal::Decimal;

use super::Blocker;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub low: Decimal,
    pub high: Decimal,
}

impl Span {
    fn record(range: &mut Option<Self>, value: Decimal) {
        let span = range.get_or_insert(Self {
            low: value,
            high: value,
        });
        span.low = span.low.min(value);
        span.high = span.high.max(value);
    }

    pub(crate) fn fits(&self, min: f64, max: f64) -> Result<bool, Blocker> {
        if min >= max {
            return Err(Blocker::Limits);
        }
        let min = Decimal::try_from(min).map_err(|_invalid| Blocker::Limits)?;
        let max = Decimal::try_from(max).map_err(|_invalid| Blocker::Limits)?;
        Ok(self.low >= min && self.high <= max)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Envelope {
    /// Explicit travel and extrusion endpoints, in millimetres.
    pub xyz: [Span; 3],
    /// Positive Celsius targets, including preheat. Zero means off.
    pub nozzles: [Option<Span>; 4],
    pub bed: Option<Span>,
    pub extrusion: Span,
}

#[derive(Default)]
pub(super) struct Toolpath {
    tool: Option<usize>,
    motion: Motion,
    heat: Heating,
}

type Words<'a> = SplitAsciiWhitespace<'a>;

impl Toolpath {
    pub(super) fn command(&mut self, line: &str) -> Result<(), Blocker> {
        let mut words = line.split_ascii_whitespace();
        let command = words.next().ok_or(Blocker::Motion)?.to_ascii_uppercase();
        match command.as_str() {
            "T0" | "T1" | "T2" | "T3" => {
                let tool = usize::from(command.as_bytes()[1] - b'0');
                if words.next().is_some() || self.tool.is_some_and(|prior| prior != tool) {
                    return Err(Blocker::Tool);
                }
                self.tool = Some(tool);
            }
            "G0" | "G00" | "G1" | "G01" => self.linear(words)?,
            "G90" | "G91" | "M82" | "M83" | "G92" | "G28" => self.motion.mode(&command, words)?,
            "M104" | "M109" => self.heat.nozzle(words, self.tool)?,
            "M140" | "M190" => self.heat.bed(words)?,
            "SM_PRINT_EXTRUDER_PREHEAT" => self.heat.preheat(words)?,
            _ => auxiliary(&command, words)?,
        }
        Ok(())
    }

    fn linear(&mut self, words: Words<'_>) -> Result<(), Blocker> {
        let known_start = !self.motion.position.contains(&None);
        if self.motion.linear(words)? {
            self.heat.extrude(self.tool.ok_or(Blocker::Tool)?)?;
            if !known_start {
                return Err(Blocker::Motion);
            }
        }
        Ok(())
    }

    pub(super) fn finish(self) -> Result<(usize, Envelope), Blocker> {
        let tool = self.tool.ok_or(Blocker::Tool)?;
        if !self.motion.deposited {
            return Err(Blocker::Tool);
        }
        if self.heat.requested != Some(tool) {
            return Err(Blocker::Tool);
        }
        let [Some(x), Some(y), Some(z)] = self.motion.travel else {
            return Err(Blocker::Motion);
        };
        // The profile origin is offset. Maintenance travel (e.g. docking)
        // reported by Klipper is not extra printable space.
        if !x.fits(0.5, 270.5)? || !y.fits(1.0, 271.0)? || !z.fits(0.0, 270.0)? {
            return Err(Blocker::Volume);
        }
        let envelope = Envelope {
            xyz: [x, y, z],
            nozzles: self.heat.nozzles,
            bed: self.heat.bed,
            extrusion: self.heat.extrusion.ok_or(Blocker::Heating)?,
        };
        Ok((tool, envelope))
    }
}

// Known profile operations only. A macro's internal movements and heat
// remain opaque; this check cannot authorize executing the file.
fn auxiliary(command: &str, mut words: Words<'_>) -> Result<(), Blocker> {
    match command {
        "PRINT_START" | "PRINT_END" | "G21" if words.next().is_none() => Ok(()),
        "G4"
        | "M73"
        | "M106"
        | "M107"
        | "M204"
        | "M205"
        | "M400"
        | "SET_VELOCITY_LIMIT"
        | "SET_PRESSURE_ADVANCE"
        | "SET_PRINT_STATS_INFO"
        | "EXCLUDE_OBJECT_DEFINE"
        | "EXCLUDE_OBJECT_START"
        | "EXCLUDE_OBJECT_END"
        | "TIMELAPSE_START"
        | "TIMELAPSE_STOP"
        | "TIMELAPSE_TAKE_FRAME"
        | "SET_PRINT_AUTO_BED_LEVELING"
        | "SET_TIME_LAPSE_CAMERA"
        | "SET_PURIFIER_MODE"
        | "DEFECT_DETECTION_START"
        | "DEFECT_DETECT_NOODLE_FIRST"
        | "DEFECT_DETECTION_DETECT_BED"
        | "DEFECT_DETECTION_DETECT"
        | "SM_PRINT_CHECK_SWITCH_EXTRUDER"
        | "SM_PRINT_AUTO_FEED"
        | "SM_PRINT_FLOW_CALIBRATE"
        | "SM_PRINT_PREEXTRUDE_FILAMENT"
        | "MOVE_TO_DISCARD_FILAMENT_POSITION"
        | "ROUGHLY_CLEAN_NOZZLE_WITH_DISCARD"
        | "MOVE_TO_XY_IDLE_POSITION_EXTRUDER"
        | "DETECT_BED_PLATE"
        | "ROUGHLY_CLEAN_NOZZLE"
        | "FINELY_CLEAN_NOZZLE_STAGE_1"
        | "FINELY_CLEAN_NOZZLE_STAGE_2"
        | "WAIT_CHAMBER_TEMP"
        | "BED_MESH_CALIBRATE" => Ok(()),
        "ACTIVATE_EXTRUDER"
        | "SET_PRINT_EXTRUDER_MAP"
        | "RESET_PRINT_TASK_CONFIG"
        | "SET_PRINT_FILAMENT_CONFIG"
        | "SET_PRINT_TASK_PARAMETERS"
        | "SET_PRINT_USED_EXTRUDERS"
        | "M6"
        | "M06" => Err(Blocker::Tool),
        other if other.starts_with(['T', 'N']) => Err(Blocker::Tool),
        other if other.starts_with('M') || other.contains("HEAT") => Err(Blocker::Heating),
        _ => Err(Blocker::Motion),
    }
}

// Reject exponents, duplicate fields, compact commands and unsupported
// parameters rather than ignoring a possible second target on the line.
fn number(value: &str) -> Option<Decimal> {
    if value.len() > 16
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+'))
    {
        return None;
    }
    Decimal::from_str_exact(value).ok()
}

fn fields<const N: usize>(words: Words<'_>, keys: &[u8; N]) -> Option<[Option<Decimal>; N]> {
    let mut values = [None; N];
    for word in words {
        let (key, value) = word.split_at_checked(1)?;
        let index = keys
            .iter()
            .position(|k| *k == key.as_bytes()[0].to_ascii_uppercase())?;
        if values[index].replace(number(value)?).is_some() {
            return None;
        }
    }
    Some(values)
}

#[derive(Default)]
struct Motion {
    relative: Option<bool>,
    relative_e: Option<bool>,
    position: [Option<Decimal>; 3],
    travel: [Option<Span>; 3],
    e: Option<Decimal>,
    deposited: bool,
}

impl Motion {
    fn mode(&mut self, command: &str, mut words: Words<'_>) -> Result<(), Blocker> {
        match command {
            "G28" => {
                // A home does not establish a known G-code position.
                if !words.all(|w| matches!(w, "X" | "Y" | "Z" | "I140" | "J140")) {
                    return Err(Blocker::Motion);
                }
                self.position = [None; 3];
            }
            "G92" => {
                let [Some(value)] = fields(words, b"E").ok_or(Blocker::Motion)? else {
                    return Err(Blocker::Motion);
                };
                self.e = Some(value);
            }
            _ if words.next().is_some() => return Err(Blocker::Motion),
            "G90" | "G91" => self.relative = Some(command == "G91"),
            _ => self.relative_e = Some(command == "M83"),
        }
        Ok(())
    }

    fn linear(&mut self, words: Words<'_>) -> Result<bool, Blocker> {
        let [x, y, z, e, speed] = fields(words, b"XYZEF").ok_or(Blocker::Motion)?;
        if speed.is_some_and(|f| f <= Decimal::ZERO) {
            return Err(Blocker::Motion);
        }
        self.travel_to([x, y, z])?;
        let Some(e) = e else { return Ok(false) };
        let delta = self.extrusion(e)?;
        if delta > Decimal::ZERO && (x.is_some() || y.is_some()) {
            self.deposited = true;
        }
        Ok(!delta.is_zero())
    }

    fn travel_to(&mut self, targets: [Option<Decimal>; 3]) -> Result<(), Blocker> {
        for (axis, target) in targets.into_iter().enumerate() {
            let Some(value) = target else { continue };
            let next = if self.relative.ok_or(Blocker::Motion)? {
                self.position[axis]
                    .ok_or(Blocker::Motion)?
                    .checked_add(value)
                    .ok_or(Blocker::Motion)?
            } else {
                value
            };
            self.position[axis] = Some(next);
            Span::record(&mut self.travel[axis], next);
        }
        Ok(())
    }

    fn extrusion(&mut self, e: Decimal) -> Result<Decimal, Blocker> {
        // Klipper makes E relative under G91 even with M82.
        if self.relative.ok_or(Blocker::Motion)? || self.relative_e.ok_or(Blocker::Motion)? {
            self.e = self.e.and_then(|old| old.checked_add(e));
            Ok(e)
        } else {
            let old = self.e.replace(e).ok_or(Blocker::Motion)?;
            e.checked_sub(old).ok_or(Blocker::Motion)
        }
    }
}

#[derive(Default)]
struct Heating {
    requested: Option<usize>,
    current: [Decimal; 4],
    nozzles: [Option<Span>; 4],
    extrusion: Option<Span>,
    bed: Option<Span>,
    bed_set: bool,
}

impl Heating {
    fn nozzle(&mut self, words: Words<'_>, active: Option<usize>) -> Result<(), Blocker> {
        let [Some(target), tool, mapping] = fields(words, b"STA").ok_or(Blocker::Heating)? else {
            return Err(Blocker::Heating);
        };
        if mapping.is_some_and(|a| a != Decimal::ZERO && a != Decimal::ONE) {
            return Err(Blocker::Heating);
        }
        let index = match tool {
            Some(id) => (0..4)
                .find(|i| Decimal::from(*i) == id)
                .ok_or(Blocker::Tool)?,
            None => active.ok_or(Blocker::Tool)?,
        };
        if !target.is_zero()
            && self
                .requested
                .replace(index)
                .is_some_and(|old| old != index)
        {
            return Err(Blocker::Tool);
        }
        self.set(index, target)
    }

    fn set(&mut self, index: usize, target: Decimal) -> Result<(), Blocker> {
        if !(Decimal::ZERO..=Decimal::from(300)).contains(&target) {
            return Err(Blocker::Hotend);
        }
        self.current[index] = target;
        if !target.is_zero() {
            Span::record(&mut self.nozzles[index], target);
        }
        Ok(())
    }

    fn preheat(&mut self, mut words: Words<'_>) -> Result<(), Blocker> {
        let index = words
            .next()
            .and_then(|w| w.strip_prefix("EXTRUDER="))
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|i| *i < 4)
            .ok_or(Blocker::Heating)?;
        let target = words
            .next()
            .and_then(|w| w.strip_prefix("TEMP="))
            .and_then(number)
            .ok_or(Blocker::Heating)?;
        if words.next().is_some() || target != Decimal::from(140) {
            return Err(Blocker::Heating);
        }
        self.set(index, target)
    }

    fn bed(&mut self, words: Words<'_>) -> Result<(), Blocker> {
        let [Some(target)] = fields(words, b"S").ok_or(Blocker::Heating)? else {
            return Err(Blocker::Heating);
        };
        if !(Decimal::ZERO..=Decimal::from(100)).contains(&target) {
            return Err(Blocker::Bed);
        }
        self.bed_set = true;
        if !target.is_zero() {
            Span::record(&mut self.bed, target);
        }
        Ok(())
    }

    fn extrude(&mut self, tool: usize) -> Result<(), Blocker> {
        if !self.bed_set || self.current[tool].is_zero() {
            return Err(Blocker::Heating);
        }
        Span::record(&mut self.extrusion, self.current[tool]);
        Ok(())
    }
}
