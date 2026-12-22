//! Generated normalized inputs, not hardware traces.

use std::ops::Range;

use serde::{Deserialize, Serialize};

pub(crate) const HOUR: i64 = 3600;
pub(crate) const DAY: i64 = 24 * HOUR;
pub(crate) const END: i64 = 8 * DAY;
pub(crate) const DRY_START: i64 = END - 8 * HOUR;
pub(crate) const OUTAGE: i64 = DRY_START + 3 * HOUR + 2 * 60;
pub(crate) const RECONNECT: i64 = OUTAGE + 38 * 60;
const PRINT_START: i64 = END - 32 * HOUR;
const PRINT_END: i64 = END - 2 * HOUR;
const PRINT_OUTAGE: i64 = PRINT_START + 15 * HOUR;
const PRINTER_CHANNELS: [(&str, &str); 8] = [
    ("nozzle", "0.01 C"),
    ("nozzle_target", "0.01 C"),
    ("bed", "0.01 C"),
    ("bed_target", "0.01 C"),
    ("chamber", "0.01 C"),
    ("part_fan", "%"),
    ("aux_fan", "%"),
    ("progress", "%"),
];

#[derive(Clone, Copy, Debug)]
pub(crate) enum Workload {
    Idle,
    LongPrint,
    Fleet,
    Dryer,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Sample {
    pub(crate) second: i64,
    pub(crate) series: u32,
    pub(crate) value: Option<i32>,
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Series {
    pub(crate) id: u32,
    source: String,
    generation: u32,
    device: u32,
    channel: String,
    unit: String,
}

impl Workload {
    pub(crate) const ALL: [Self; 4] = [Self::Idle, Self::LongPrint, Self::Fleet, Self::Dryer];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::LongPrint => "long-print",
            Self::Fleet => "fleet",
            Self::Dryer => "dryer-outage",
        }
    }

    fn devices(self) -> u32 {
        match self {
            Self::Fleet => 24,
            Self::Idle | Self::LongPrint | Self::Dryer => 1,
        }
    }

    fn channels(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Idle => &PRINTER_CHANNELS[..4],
            Self::LongPrint | Self::Fleet => &PRINTER_CHANNELS,
            Self::Dryer => &[("power", "0.1 W"), ("energy", "Wh")],
        }
    }

    pub(crate) fn first_device_series(self) -> u32 {
        u32::try_from(self.channels().len()).expect("the generated channel list is small")
    }

    pub(crate) fn series(self) -> Vec<Series> {
        (0..self.devices())
            .flat_map(|device| {
                (0..self.first_device_series()).zip(self.channels()).map(
                    move |(offset, &(channel, unit))| Series {
                        id: device * self.first_device_series() + offset,
                        source: format!("generated-{}", self.name()),
                        generation: 1,
                        device,
                        channel: channel.into(),
                        unit: unit.into(),
                    },
                )
            })
            .collect()
    }

    pub(crate) fn session(self) -> Option<Range<i64>> {
        match self {
            Self::LongPrint => Some(PRINT_START..PRINT_END),
            Self::Dryer => Some(DRY_START..END),
            Self::Idle | Self::Fleet => None,
        }
    }

    /// Generate chronological rows; ties are ordered by series.
    pub(crate) fn samples(self, range: Range<i64>) -> Vec<Sample> {
        let mut output = Vec::new();
        for second in range {
            match self {
                Self::Dryer => output.extend(dryer(second)),
                Self::Idle | Self::LongPrint | Self::Fleet => self.printers(second, &mut output),
            }
        }
        output
    }

    fn printers(self, second: i64, output: &mut Vec<Sample>) {
        // All printer polling cadences are multiples of two seconds.
        if second % 2 != 0 || self.in_print_gap(second) {
            return;
        }
        let available = second != PRINT_OUTAGE || !matches!(self, Self::LongPrint);
        let job_length = match self {
            Self::LongPrint => PRINT_END - PRINT_START,
            Self::Idle | Self::Fleet | Self::Dryer => 6 * HOUR,
        };
        let channels = self.first_device_series();
        for device in 0..self.devices() {
            let (active, cadence) = self.printer_schedule(second, device);
            if second % cadence == 0 {
                output.extend(
                    (0..channels)
                        .zip(printer_values(second, device, active, job_length))
                        .map(|(offset, value)| Sample {
                            second,
                            series: device * channels + offset,
                            value: available.then_some(value),
                        }),
                );
            }
        }
    }

    fn printer_schedule(self, second: i64, device: u32) -> (Option<i64>, i64) {
        let (active, printing, standby) = match self {
            Self::Idle => (None, 60, 60),
            Self::LongPrint => {
                let elapsed = (PRINT_START..PRINT_END)
                    .contains(&second)
                    .then_some(second - PRINT_START);
                (elapsed, 2, 60)
            }
            Self::Fleet => {
                let phase = (second + i64::from(device) * HOUR) % DAY;
                ((phase < 6 * HOUR).then_some(phase), 10, 120)
            }
            Self::Dryer => unreachable!("dryer samples take the dryer path"),
        };
        (active, if active.is_some() { printing } else { standby })
    }

    fn in_print_gap(self, second: i64) -> bool {
        matches!(self, Self::LongPrint) && (PRINT_OUTAGE + 1..PRINT_OUTAGE + 240).contains(&second)
    }
}

fn printer_values(second: i64, device: u32, active: Option<i64>, job_length: i64) -> [i32; 8] {
    let drift = small((second * 17 + i64::from(device) * 31) % 41) - 20;
    match active {
        Some(elapsed) => [
            // Reach the target region in about 2.5 minutes (nozzle) and 6 minutes (bed).
            (2200 + small(elapsed * 132).min(19_800)) + drift,
            22_000,
            (2300 + small(elapsed * 10).min(3700)) + drift,
            6000,
            2800 + small(elapsed * 2).min(1800) + drift,
            35 + small(elapsed / 180 % 3) * 25,
            40 + small(elapsed / 300 % 2) * 20,
            small(elapsed * 100 / job_length),
        ],
        None => [2200 + drift, 0, 2300 + drift, 0, 2200 + drift, 0, 0, 0],
    }
}

fn dryer(second: i64) -> impl Iterator<Item = Sample> {
    let elapsed = second - DRY_START;
    let cadence = if elapsed >= 0 { 15 } else { 120 };
    let values = match second {
        OUTAGE => Some([None, None]),
        _ if (OUTAGE..RECONNECT).contains(&second) || second % cadence != 0 => None,
        _ => Some([Some(dryer_power(elapsed)), Some(dryer_energy(elapsed))]),
    };
    values
        .into_iter()
        .flatten()
        .zip(0..)
        .map(move |(value, series)| Sample {
            second,
            series,
            value,
        })
}

fn dryer_power(elapsed: i64) -> i32 {
    match elapsed {
        120 => 1600, // A single start spike before the sustained run.
        t if (15 * 60..6 * HOUR).contains(&t) && t % 240 < 150 => 850 + small(t % 57),
        _ => 18,
    }
}

fn dryer_energy(elapsed: i64) -> i32 {
    // Separate, monotonic meter register, not instantaneous power or an integral fed to a detector.
    7500 + small(elapsed.clamp(15 * 60, 6 * HOUR) - 15 * 60) / 65
}

fn small(value: i64) -> i32 {
    i32::try_from(value).expect("synthetic elapsed times and values fit in i32")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fleet_collects_printing_and_standby_devices_at_different_cadences() {
        let observed = Workload::Fleet.samples(0..21);
        // Devices 0 through 5 print in the first hour; the other 18 report once at t=0.
        let count = |second| observed.iter().filter(|row| row.second == second).count();
        assert_eq!((count(0), count(10), count(20)), (192, 48, 48));
        let nozzle = observed
            .iter()
            .filter(|row| row.series == 48)
            .collect::<Vec<_>>();
        assert_eq!(
            nozzle,
            [&Sample {
                second: 0,
                series: 48,
                value: Some(2202)
            }]
        );
    }

    #[test]
    fn long_print_resumes_its_channels_after_explicit_unavailable_and_a_gap() {
        let rows = Workload::LongPrint.samples(630_000..630_241);
        let (interrupted, resumed) = rows.split_at(8);
        assert_eq!(
            interrupted.iter().map(|row| row.value).collect::<Vec<_>>(),
            [None; 8]
        );
        assert_eq!(
            resumed.iter().map(|row| row.second).collect::<Vec<_>>(),
            [630_240; 8]
        );
        assert_eq!(resumed[0].value, Some(21_981));
        assert_eq!(resumed[7].value, Some(50));
    }

    #[test]
    fn outage_is_unavailable_then_absent_until_reconnect() {
        let power: Vec<_> = Workload::Dryer
            .samples(OUTAGE - 15..RECONNECT + 1)
            .into_iter()
            .filter(|row| row.series == 0)
            .map(|row| (row.second, row.value))
            .collect();
        assert_eq!(
            power,
            [(673_305, Some(868)), (673_320, None), (675_600, Some(883))]
        );
    }

    #[test]
    fn cumulative_energy_does_not_reset_on_reconnect() {
        let energy: Vec<_> = Workload::Dryer
            .samples(OUTAGE - 15..RECONNECT + 1)
            .into_iter()
            .filter(|row| row.series == 1)
            .map(|row| row.value)
            .collect();
        assert_eq!(energy, [Some(7653), None, Some(7689)]);
    }
}
