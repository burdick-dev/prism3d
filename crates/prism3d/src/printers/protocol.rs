//! The protocols Prism3D can speak to a printer. A new protocol is a new variant and module.

use serde::Deserialize;
use serde::Serialize;

use super::moonraker;
use super::prusalink;
use super::status::PrinterStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Moonraker,
    #[serde(rename = "prusalink")]
    PrusaLink,
}

/// Where a printer is and how to sign in to it. The secret is the printer's API key. PrusaLink
/// also uses it as the Digest password when the firmware asks for Digest; `username` overrides
/// the `maker` user that sign-in uses, and is kept only for printers saved with one.
#[derive(Debug, Clone, Copy)]
pub struct Target<'a> {
    pub address: &'a str,
    pub username: Option<&'a str>,
    pub secret: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeError {
    Unreachable,
    /// Authorization is on, and this caller was refused without an API key.
    NeedsToken,
    /// Authorization is on, and the API key that was sent was refused.
    BadToken,
}

/// A simple control a person can send from the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    Pause,
    Resume,
    Stop,
    LightOn,
    LightOff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlError {
    /// The printer answered and refused, for example pausing when nothing is printing.
    Refused,
    /// The printer does not have this control, such as a light.
    Unsupported,
    /// The printer did not answer.
    Unreachable,
}

impl Protocol {
    /// The value stored in `printers.protocol`.
    pub fn as_str(self) -> &'static str {
        match self {
            Protocol::Moonraker => "moonraker",
            Protocol::PrusaLink => "prusalink",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "moonraker" => Some(Protocol::Moonraker),
            "prusalink" => Some(Protocol::PrusaLink),
            _ => None,
        }
    }

    pub fn normalize_address(self, input: &str) -> Result<String, &'static str> {
        match self {
            Protocol::Moonraker => moonraker::normalize_address(input),
            Protocol::PrusaLink => prusalink::normalize_address(input),
        }
    }

    /// Checks that the printer answers and accepts these credentials before anything is saved.
    pub async fn probe(self, http: &reqwest::Client, target: Target<'_>) -> Result<(), ProbeError> {
        match self {
            Protocol::Moonraker => moonraker::probe(http, target.address, target.secret).await,
            Protocol::PrusaLink => prusalink::probe(http, target).await,
        }
    }

    pub async fn control(
        self,
        http: &reqwest::Client,
        target: Target<'_>,
        control: Control,
    ) -> Result<(), ControlError> {
        match self {
            Protocol::Moonraker => {
                moonraker::control(http, target.address, target.secret, control).await
            }
            Protocol::PrusaLink => prusalink::control(http, target, control).await,
        }
    }

    pub async fn status(
        self,
        http: &reqwest::Client,
        target: Target<'_>,
    ) -> Result<PrinterStatus, ()> {
        match self {
            Protocol::Moonraker => moonraker::status(http, target.address, target.secret).await,
            Protocol::PrusaLink => prusalink::status(http, target).await,
        }
    }
}
