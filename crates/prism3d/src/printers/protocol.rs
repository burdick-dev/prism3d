//! The protocols Prism3D can speak to a printer. A new protocol is a new variant and module.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::bambu;
use super::moonraker;
use super::pictures::Image;
use super::prusalink;
use super::status::PrinterStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Moonraker,
    #[serde(rename = "prusalink")]
    PrusaLink,
    Bambu,
}

/// An observation, not a permission. Only a usable Bambu report can establish On or Off.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeveloperMode {
    On,
    Off,
    #[default]
    Unverified,
}

impl DeveloperMode {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
            Self::Unverified => "unverified",
        }
    }

    pub(super) fn parse(stored: &str) -> Self {
        match stored {
            "on" => Self::On,
            "off" => Self::Off,
            _ => Self::Unverified,
        }
    }

    pub(super) fn is_conclusive(self) -> bool {
        self != Self::Unverified
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BambuControls {
    Verified,
    MonitoringOnly,
    Manual,
}

impl BambuControls {
    pub(super) fn effective(mode: DeveloperMode, manual: bool) -> Self {
        match mode {
            DeveloperMode::On => Self::Verified,
            DeveloperMode::Unverified if manual => Self::Manual,
            DeveloperMode::Off | DeveloperMode::Unverified => Self::MonitoringOnly,
        }
    }

    pub(super) fn for_setup(
        observed: DeveloperMode,
        choice: Option<Self>,
    ) -> Result<Self, ProbeError> {
        match (observed, choice) {
            (DeveloperMode::On, _) => Ok(Self::Verified),
            (DeveloperMode::Off, Some(Self::MonitoringOnly)) => Ok(Self::MonitoringOnly),
            (DeveloperMode::Off, _) => Err(ProbeError::DeveloperModeOff),
            (DeveloperMode::Unverified, Some(choice @ (Self::MonitoringOnly | Self::Manual))) => {
                Ok(choice)
            }
            (DeveloperMode::Unverified, _) => Err(ProbeError::DeveloperModeUnverified),
        }
    }

    pub(super) fn allow(self, automatic: bool) -> Result<(), ControlError> {
        match self {
            Self::MonitoringOnly => Err(ControlError::BambuMonitoringOnly),
            Self::Manual if automatic => Err(ControlError::BambuAutomatic),
            Self::Verified | Self::Manual => Ok(()),
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct BambuObservation {
    pub mode: DeveloperMode,
    /// Either On or Off cancels manual consent even if a later report is inconclusive.
    pub conclusive_seen: bool,
}

/// Where a printer is and how to sign in to it. The secret is the printer's API key. PrusaLink
/// also uses it as the Digest password when the firmware asks for Digest; `username` overrides
/// the `maker` user that sign-in uses, and is kept only for printers saved with one.
#[derive(Debug, Clone, Copy)]
pub struct Target<'a> {
    pub address: &'a str,
    pub username: Option<&'a str>,
    pub secret: Option<&'a str>,
    /// A Bambu printer's serial number, which names its MQTT topics.
    pub serial: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeError {
    Unreachable,
    /// Authorization is on, and this caller was refused without an API key.
    NeedsToken,
    /// Authorization is on, and the API key that was sent was refused.
    BadToken,
    /// The printer needs a serial number to be reached, and none was given.
    NeedsSerial,
    /// The printer answered but is not in Developer Mode, so it cannot be controlled.
    DeveloperModeOff,
    /// The printer answered, but a report did not establish whether Developer Mode is on or off.
    DeveloperModeUnverified,
    /// The printer accepted the connection but sent no status; usually a wrong serial number.
    Silent,
}

/// A control a person can send from the card.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Pause,
    Resume,
    Stop,
    LightOn,
    LightOff,
    /// A heater's target in whole degrees; 0 turns it off. Checked before it is sent.
    SetTemperature {
        heater: Heater,
        target: u16,
    },
    /// A fan's speed from 0 to 100 percent, by the id its printer reported it with. Checked
    /// before it is sent, and allowed while printing.
    SetFan {
        fan: String,
        percent: u8,
    },
    /// A Bambu air duct's mode, 0 for cooling and 1 for heating; only while idle.
    SetAirDuct {
        mode: u8,
    },
    /// A relative move of one axis, in millimeters; on E, positive extrudes. Only while idle.
    Jog {
        axis: Axis,
        distance: f64,
    },
    /// Homes every axis. Only while idle.
    Home,
}

/// An axis the toolhead moves along, or E for the extruder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
    E,
}

impl Axis {
    /// The axis in G-code, such as `X`.
    pub fn gcode(self) -> char {
        match self {
            Axis::X => 'X',
            Axis::Y => 'Y',
            Axis::Z => 'Z',
            Axis::E => 'E',
        }
    }

    /// The axis as a printer lists it among those homed, such as `x`; none for E.
    pub fn letter(self) -> char {
        self.gcode().to_ascii_lowercase()
    }

    /// X, Y, or Z's place in a position; none for E.
    pub fn index(self) -> Option<usize> {
        match self {
            Axis::X => Some(0),
            Axis::Y => Some(1),
            Axis::Z => Some(2),
            Axis::E => None,
        }
    }
}

/// A heater a temperature can be set on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heater {
    /// A nozzle by its extruder's index: 0 for the first, or for the right on a printer with
    /// left and right. `several` says whether the printer has more than one.
    Nozzle {
        index: u8,
        several: bool,
    },
    Bed,
    Chamber,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlError {
    /// The printer answered and refused, for example pausing when nothing is printing.
    Refused,
    /// The printer does not have this control, such as a light.
    Unsupported,
    /// The printer did not answer.
    Unreachable,
    /// A job is printing or paused, so a control meant for an idle printer was not sent.
    Busy,
    /// A move the printer's latest report no longer allows, for this reason.
    Motion(super::motion::Refusal),
    BambuMonitoringOnly,
    BambuAutomatic,
}

impl Protocol {
    /// The value stored in `printers.protocol`.
    pub fn as_str(self) -> &'static str {
        match self {
            Protocol::Moonraker => "moonraker",
            Protocol::PrusaLink => "prusalink",
            Protocol::Bambu => "bambu",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "moonraker" => Some(Protocol::Moonraker),
            "prusalink" => Some(Protocol::PrusaLink),
            "bambu" => Some(Protocol::Bambu),
            _ => None,
        }
    }

    pub fn normalize_address(self, input: &str) -> Result<String, &'static str> {
        match self {
            Protocol::Moonraker => moonraker::normalize_address(input),
            Protocol::PrusaLink => prusalink::normalize_address(input),
            Protocol::Bambu => bambu::normalize_address(input),
        }
    }

    /// Checks that the printer answers and accepts these credentials before anything is saved.
    pub async fn probe(
        self,
        http: &reqwest::Client,
        target: Target<'_>,
    ) -> Result<Option<DeveloperMode>, ProbeError> {
        match self {
            Protocol::Moonraker => moonraker::probe(http, target.address, target.secret)
                .await
                .map(|()| None),
            Protocol::PrusaLink => prusalink::probe(http, target).await.map(|()| None),
            Protocol::Bambu => bambu::probe(target).await.map(Some),
        }
    }

    /// The connection a printer's session keeps. HTTP protocols open nothing between polls;
    /// Bambu keeps its MQTT connection.
    pub fn live(self) -> Live {
        match self {
            Protocol::Moonraker => Live::Moonraker(moonraker::Live::default()),
            Protocol::PrusaLink => Live::PrusaLink(prusalink::Live::default()),
            Protocol::Bambu => Live::Bambu(bambu::Live::default()),
        }
    }
}

/// What a session polls and sends controls through.
pub enum Live {
    Moonraker(moonraker::Live),
    PrusaLink(prusalink::Live),
    Bambu(bambu::Live),
}

impl Live {
    pub async fn status(
        &mut self,
        http: &reqwest::Client,
        target: Target<'_>,
    ) -> Result<PrinterStatus, ()> {
        match self {
            Live::Moonraker(live) => live.status(http, target.address, target.secret).await,
            Live::PrusaLink(live) => live.status(http, target).await,
            Live::Bambu(live) => live.status(target).await,
        }
    }

    pub(super) fn bambu_observation(&self, answered: bool) -> Option<BambuObservation> {
        match self {
            Live::Bambu(live) => Some(live.observation(answered)),
            _ => None,
        }
    }

    /// Bambu needs a fresh report on its live connection. HTTP protocols have their own control
    /// checks and do not use Bambu's saved manual decision.
    pub(super) async fn refresh_before_control(
        &mut self,
        target: Target<'_>,
    ) -> Result<bool, ControlError> {
        match self {
            Live::Bambu(live) => {
                live.refresh_before_control(target).await?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    pub(super) fn publish_bambu_control(
        &self,
        control: Control,
        automatic: bool,
        manual: bool,
    ) -> Result<(), ControlError> {
        match self {
            Live::Bambu(live) => live.control(control, automatic, manual),
            _ => Err(ControlError::Unsupported),
        }
    }

    /// The slicer's plate image for the job `status` names. Bambu's comes from the job's 3MF over
    /// FTPS.
    /// The longest a plate image fetch may take. Bambu's opens three TLS connections to a printer
    /// that is slow to shake hands.
    pub fn plate_image_wait(&self) -> Duration {
        match self {
            Live::Bambu(_) => Duration::from_secs(20),
            Live::Moonraker(_) | Live::PrusaLink(_) => Duration::from_secs(5),
        }
    }

    /// Reaches a Bambu printer's files on `port` rather than 990, as a test's fake printer serves
    /// them. Other printers have no such port.
    pub fn reach_bambu_files_on(&mut self, port: u16) {
        if let Live::Bambu(live) = self {
            live.reach_files_on(port);
        }
    }

    pub async fn plate_image(
        &mut self,
        http: &reqwest::Client,
        target: Target<'_>,
        job: &str,
    ) -> Option<Image> {
        match self {
            Live::Moonraker(_) => {
                moonraker::thumbnail(http, target.address, target.secret, job).await
            }
            Live::PrusaLink(_) => prusalink::thumbnail(http, target, job).await,
            Live::Bambu(live) => live.plate_image(target, job).await,
        }
    }

    pub async fn control(
        &mut self,
        http: &reqwest::Client,
        target: Target<'_>,
        control: Control,
    ) -> Result<(), ControlError> {
        match self {
            Live::Moonraker(_) => {
                moonraker::control(http, target.address, target.secret, control).await
            }
            Live::PrusaLink(_) => prusalink::control(http, target, control).await,
            // Bambu controls use the permission-checked path in the session.
            Live::Bambu(_) => Err(ControlError::BambuMonitoringOnly),
        }
    }
}
