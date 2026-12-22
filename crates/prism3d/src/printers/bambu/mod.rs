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
mod recovery;
mod report;
mod requests;
mod slicer;
mod stage;
pub(in crate::printers) mod timelapse;

#[cfg(test)]
mod transport_tests;
#[cfg(test)]
pub(crate) use report::parse as parse_report;
pub(super) mod tls;

use std::time::Duration;

use self::link::Link;
use self::link::LinkError;
pub(super) use self::recovery::Attempt as RecoveryAttempt;
use self::requests::request;
use super::protocol::{
    BambuControls, Control, ControlError, DeveloperMode, JobScope, ProbeError, RecordBambuMode,
    StatusError, Target,
};
use super::status::PrinterStatus;
use super::{models::Model, recovery as actions};
use crate::BambuTrust;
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
pub async fn probe(target: Target<'_>, trust: &BambuTrust) -> Result<DeveloperMode, ProbeError> {
    let link = open(target, trust, None, false).await?;
    link.report(FIRST_REPORT).await.ok_or(ProbeError::Silent)?;
    Ok(link.observation().mode)
}

async fn open(
    target: Target<'_>,
    trust: &BambuTrust,
    record: Option<RecordBambuMode>,
    conclusive_seen: bool,
) -> Result<Link, ProbeError> {
    let serial = target.serial.ok_or(ProbeError::NeedsSerial)?;
    let code = target.secret.ok_or(ProbeError::NeedsToken)?;
    Link::open(
        target.address,
        serial,
        code,
        trust.config(serial),
        record,
        conclusive_seen,
    )
    .await
    .map_err(|error| match error {
        LinkError::Refused => ProbeError::BadToken,
        LinkError::Certificate => ProbeError::BambuCertificate,
        LinkError::Unreachable => ProbeError::Unreachable,
    })
}

/// A session's connection to one printer, opened on first use and again after it drops.
pub struct Live {
    trust: BambuTrust,
    link: Option<Link>,
    record: Option<RecordBambuMode>,
    /// Carries a revoked manual confirmation through MQTT reconnects within this session.
    conclusive_on_previous_link: bool,
    files_port: u16,
    /// What the slicer planned the last job read from its 3MF to use.
    planned: Option<slicer::Planned>,
    /// An uncertain attempt still blocks the same prompt after reconnecting.
    interrupted_recovery: Option<recovery::Attempt>,
}

impl Live {
    pub(super) fn new(trust: BambuTrust) -> Self {
        Self {
            trust,
            link: None,
            record: None,
            conclusive_on_previous_link: false,
            files_port: ftps::PORT,
            planned: None,
            interrupted_recovery: None,
        }
    }

    pub(super) fn record_mode_with(&mut self, record: RecordBambuMode) {
        self.record = Some(record);
    }

    /// Reaches the printer's files on `port` rather than 990, as a test's fake printer serves them.
    pub fn reach_files_on(&mut self, port: u16) {
        self.files_port = port;
    }

    /// The slicer's plate image for `job`, from the job's 3MF on the printer. What the slicer
    /// planned the job to use is read with it, and kept for the job's later reports.
    pub async fn plate_image(&mut self, target: Target<'_>, job: &str) -> Option<Image> {
        let report = self.link(target).await.ok()?.report(FIRST_REPORT).await?;
        let read =
            plate_image::plate_image(&report, target, &self.trust, self.files_port, job).await;
        if read.planned.is_some() {
            self.planned = read.planned;
        }
        read.image
    }

    async fn link(&mut self, target: Target<'_>) -> Result<&Link, StatusError> {
        if !self.link.as_ref().is_some_and(Link::is_alive) {
            self.reset_link();
            let link = open(
                target,
                &self.trust,
                self.record.clone(),
                self.conclusive_on_previous_link,
            )
            .await
            .map_err(|error| match error {
                ProbeError::BambuCertificate => StatusError::BambuCertificate,
                _ => StatusError::Unreachable,
            })?;
            link.restore_recovery(self.interrupted_recovery.take());
            self.link = Some(link);
        }
        self.link.as_ref().ok_or(StatusError::Unreachable)
    }

    pub(super) async fn status(
        &mut self,
        target: Target<'_>,
    ) -> Result<PrinterStatus, StatusError> {
        self.ensure_status(target).await?;
        let link = self.link.as_ref().ok_or(StatusError::Unreachable)?;
        let report = link
            .report(FIRST_REPORT)
            .await
            .ok_or(StatusError::Unreachable)?;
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

    fn reset_link(&mut self) {
        if let Some(link) = self.link.take() {
            self.conclusive_on_previous_link |= link.observation().conclusive_seen;
            self.interrupted_recovery = link.take_recovery();
        }
    }

    async fn ensure_status(&mut self, target: Target<'_>) -> Result<(), StatusError> {
        let link = self.link(target).await?;
        let refreshed = link.refresh_if_stale(REFRESH_REPORT, FIRST_REPORT).await;
        if refreshed.is_err() {
            self.reset_link();
        }
        refreshed.map_err(|()| StatusError::Unreachable)
    }

    pub async fn refresh_before_control(&mut self, target: Target<'_>) -> Result<(), ControlError> {
        self.ensure_status(target)
            .await
            .map_err(|error| match error {
                StatusError::BambuCertificate => ControlError::BambuCertificate,
                StatusError::Unreachable => ControlError::Unreachable,
            })
    }

    pub fn control(
        &self,
        control: Control,
        automatic: bool,
        manual: bool,
        scope: JobScope,
    ) -> Result<(), ControlError> {
        let link = self.link.as_ref().ok_or(ControlError::Unreachable)?;
        link.publish_control(REFRESH_REPORT, |report, observed| {
            // This report stays locked through enqueue. A newer push may
            // already show a job that is absent from the saved snapshot.
            if scope == JobScope::IdleOnly && !report::confirmed_idle(report) {
                return Err(ControlError::Forbidden);
            }
            let manual = manual && !observed.conclusive_seen;
            BambuControls::effective(observed.mode, manual).allow(automatic)?;
            request(report, control)
        })
    }

    pub(super) async fn refresh_recovery(&self) -> Result<(), actions::Error> {
        let link = self.link.as_ref().ok_or(actions::Error::Unreachable)?;
        tokio::time::timeout(
            FIRST_REPORT,
            link.refresh_if_stale(Duration::ZERO, FIRST_REPORT),
        )
        .await
        .map_err(|_elapsed| actions::Error::Unreachable)?
        .map_err(|()| actions::Error::Unreachable)
    }

    pub(super) fn recovery(&self, model: &Model) -> actions::View {
        self.link.as_ref().map_or_else(
            || recovery::Recovery::disconnected(self.interrupted_recovery.as_ref()),
            |link| link.recovery(model, REFRESH_REPORT),
        )
    }

    pub(super) fn recover(
        &self,
        model: &Model,
        request: actions::Request,
    ) -> Result<(actions::View, RecoveryAttempt), actions::Error> {
        self.link
            .as_ref()
            .ok_or(actions::Error::Unreachable)?
            .recover(model, request)
    }

    pub(super) fn continue_recovery(&mut self, attempt: RecoveryAttempt) {
        self.interrupted_recovery = Some(attempt.interrupt());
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
