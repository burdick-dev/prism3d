//! Bambu Lab printers over their local MQTT broker, reached with an address, serial number, and
//! LAN access code. Telemetry uses the same read-only status even when controls are unavailable.

mod ams;
mod archive;
mod bypass;
mod device;
mod drying;
mod errors;
mod fans;
mod ftps;
mod heaters;
mod link;
mod motion;
mod nozzle;
mod plate_image;
mod positions;
mod report;
mod requests;
mod slicer;
mod stage;

#[cfg(test)]
pub(crate) use report::parse as parse_report;
pub(super) mod tls;

use std::time::Duration;

use self::link::Link;
use self::link::LinkError;
use self::requests::request;
use super::protocol::{
    BambuControls, BambuObservation, Control, ControlError, DeveloperMode, ProbeError, Target,
};
use super::status::PrinterStatus;
use crate::printers::pictures::Image;

/// How long a new connection waits for the printer's full report.
const FIRST_REPORT: Duration = Duration::from_secs(10);
/// Push reports cover changes. Refresh the full report on a quiet printer, but do not let rapid
/// controls repeatedly request a potentially costly `pushall`.
const REFRESH_REPORT: Duration = Duration::from_secs(5 * 60);

/// A host, or a host and port. Bambu's MQTT broker has no path or scheme to give.
pub fn normalize_address(input: &str) -> Result<String, &'static str> {
    let host = input.trim().trim_end_matches('/');
    if host.is_empty() {
        return Err("address is required");
    }
    if host.contains("://") || host.contains(['/', ' ', '@', '?', '#', '\\']) {
        return Err("address must be the printer's host");
    }
    if link::split_port(host).1.is_none() {
        return Err("port must be a number");
    }
    Ok(host.to_string())
}

/// Connects and classifies the mode from a usable report, without publishing any control.
pub async fn probe(target: Target<'_>) -> Result<DeveloperMode, ProbeError> {
    let link = open(target).await?;
    link.report(FIRST_REPORT).await.ok_or(ProbeError::Silent)?;
    Ok(link.observation().mode)
}

async fn open(target: Target<'_>) -> Result<Link, ProbeError> {
    let serial = target.serial.ok_or(ProbeError::NeedsSerial)?;
    let code = target.secret.ok_or(ProbeError::NeedsToken)?;
    Link::open(target.address, serial, code)
        .await
        .map_err(|error| match error {
            LinkError::Refused => ProbeError::BadToken,
            LinkError::Unreachable => ProbeError::Unreachable,
        })
}

/// A session's connection to one printer, opened on first use and again after it drops.
pub struct Live {
    link: Option<Link>,
    /// Carries a revoked manual confirmation through MQTT reconnects within this session.
    conclusive_on_previous_link: bool,
    files_port: u16,
    /// What the slicer planned the last job read from its 3MF to use.
    planned: Option<slicer::Planned>,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            link: None,
            conclusive_on_previous_link: false,
            files_port: ftps::PORT,
            planned: None,
        }
    }
}

impl Live {
    /// Reaches the printer's files on `port` rather than 990, as a test's fake printer serves them.
    pub fn reach_files_on(&mut self, port: u16) {
        self.files_port = port;
    }

    /// The slicer's plate image for `job`, from the job's 3MF on the printer. What the slicer
    /// planned the job to use is read with it, and kept for the job's later reports.
    pub async fn plate_image(&mut self, target: Target<'_>, job: &str) -> Option<Image> {
        let report = self.link(target).await?.report(FIRST_REPORT).await?;
        let read = plate_image::plate_image(&report, target, self.files_port, job).await;
        if read.planned.is_some() {
            self.planned = read.planned;
        }
        read.image
    }

    async fn link(&mut self, target: Target<'_>) -> Option<&Link> {
        if !self.link.as_ref().is_some_and(Link::is_alive) {
            self.reset_link();
            self.link = open(target).await.ok();
        }
        self.link.as_ref()
    }

    pub async fn status(&mut self, target: Target<'_>) -> Result<PrinterStatus, ()> {
        self.ensure_status(target).await?;
        let link = self.link.as_ref().ok_or(())?;
        let report = link.report(FIRST_REPORT).await.ok_or(())?;
        let mut status = report::parse(&report);
        if let Some(print) = report.get("print") {
            let plate = plate_image::plate(print);
            // Another job's plan is dropped, so it is never taken for this one's.
            self.planned = self.planned.take().filter(|p| p.fits(&status, plate));
            if let Some(planned) = &self.planned {
                slicer::attach(&mut status, print, plate, planned);
            }
        }
        Ok(status)
    }

    pub(super) fn observation(&self, answered: bool) -> BambuObservation {
        let mut observed = self
            .link
            .as_ref()
            .map_or_else(BambuObservation::default, Link::observation);
        observed.conclusive_seen |= self.conclusive_on_previous_link;
        if !answered || !self.link.as_ref().is_some_and(Link::is_alive) {
            observed.mode = DeveloperMode::Unverified;
        }
        observed
    }

    fn reset_link(&mut self) {
        if let Some(link) = self.link.take() {
            self.conclusive_on_previous_link |= link.observation().conclusive_seen;
        }
    }

    async fn ensure_status(&mut self, target: Target<'_>) -> Result<(), ()> {
        let link = self.link(target).await.ok_or(())?;
        let refreshed = link.refresh_if_stale(REFRESH_REPORT, FIRST_REPORT).await;
        if refreshed.is_err() {
            self.reset_link();
        }
        refreshed
    }

    pub async fn refresh_before_control(&mut self, target: Target<'_>) -> Result<(), ControlError> {
        self.ensure_status(target)
            .await
            .map_err(|()| ControlError::Unreachable)
    }

    pub fn control(
        &self,
        control: Control,
        automatic: bool,
        manual: bool,
    ) -> Result<(), ControlError> {
        let link = self.link.as_ref().ok_or(ControlError::Unreachable)?;
        link.publish_control(REFRESH_REPORT, |report, observed| {
            let manual = manual && !observed.conclusive_seen && !self.conclusive_on_previous_link;
            BambuControls::effective(observed.mode, manual).allow(automatic)?;
            request(report, control)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_a_host_and_optional_port() {
        assert_eq!(normalize_address(" 192.168.1.60 ").unwrap(), "192.168.1.60");
        assert_eq!(
            normalize_address("x1c.local:8883").unwrap(),
            "x1c.local:8883"
        );
        assert!(normalize_address("mqtts://x1c.local").is_err());
        assert!(normalize_address("x1c.local:1883x").is_err());
        assert!(normalize_address("x1c.local:").is_err());
        assert!(normalize_address("").is_err());
    }
}
