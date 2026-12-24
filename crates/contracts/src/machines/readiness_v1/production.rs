use std::future::Future;
use std::pin::Pin;
use std::str::FromStr;
use std::time::{Duration, Instant};

use super::Window;
use crate::binding::Binding;
use crate::host::identity_v1::Caller;
use crate::ids::uuid_id;
use crate::machines::MachineId;
use crate::machines::dispatch_v1::MachineBinding;
use crate::projects::protected_input_v1::{BoundInput, InputFormat, Plate};

/// Total live check budget, anchored before queuing/verification, not refreshed
/// by a late response. This is not a dispatch or bed review lifetime.
pub const PREFLIGHT_TIMEOUT: Duration = Duration::from_secs(30);

const SNAPMAKER_U1: &str = "snapmaker-u1";

uuid_id!(
    /// Machines' bed continuity token. It changes on session replacement,
    /// observed work/bed invalidation or divergent restore. Not a clearance.
    BedRevision
);

/// Saved Machines model key, not a vendor name supplied by a printer poll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineModel(String);

impl FromStr for MachineModel {
    type Err = ReadinessError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.is_empty() || value.trim() != value {
            Err(ReadinessError::Unavailable)
        } else {
            Ok(Self(value.to_owned()))
        }
    }
}

impl TryFrom<&str> for MachineModel {
    type Error = ReadinessError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl AsRef<str> for MachineModel {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// Known reasons a readiness check did not pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadinessBlocker {
    Unconfigured,
    Offline,
    Busy,
    Unsupported,
    DeviceNotReady,
    Firmware,
    ToolMapping,
    Nozzle,
    Filament,
    Limits,
    Travel,
    Hotend,
    BedHeater,
}

/// Current read failures. Neither failure nor success authorizes a start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReadinessError {
    #[error("the caller cannot use the machine readiness read")]
    Forbidden,
    #[error("Machines cannot verify the required current evidence")]
    Unavailable,
    #[error("Machines has no such current machine")]
    MachineMissing,
    #[error("the machine, reviewed input, or bed revision changed")]
    Changed,
    #[error("the live readiness check has expired or is not yet valid")]
    Expired,
    #[error("the machine did not pass readiness: {0:?}")]
    Blocked(ReadinessBlocker),
}

/// Outcome of a specific gate evaluated by Machines, never a caller's claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadinessGate {
    Passed,
    Refused,
    Unverified,
}

impl ReadinessGate {
    fn require(self, reason: ReadinessBlocker) -> Result<(), ReadinessError> {
        match self {
            Self::Passed => Ok(()),
            Self::Refused => Err(ReadinessError::Blocked(reason)),
            Self::Unverified => Err(ReadinessError::Unavailable),
        }
    }
}

/// Saved connection evidence for reservation, not a fresh device probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReservationConnection {
    Unconfigured,
    Offline,
    Connected,
    Unverified,
}

/// Facts of one consistent Machines reservation-read snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReservationFacts {
    pub target: MachineBinding,
    pub model: Option<MachineModel>,
    pub connection: ReservationConnection,
    pub standby: ReadinessGate,
    /// No Machines job is still open, independently of the standby status.
    pub no_open_job: ReadinessGate,
}

/// Saved idle and target evidence at a single read. Never a lock, reservation,
/// live device probe or persistent assertion that the machine is still idle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReservationReadiness {
    pub target: MachineBinding,
    pub model: Option<MachineModel>,
}

impl ReservationFacts {
    /// Classify the exact machine's configured connection, standby and job gates.
    ///
    /// # Errors
    /// Refuses the wrong target, unverified facts and any failed gate.
    pub fn evaluate(self, requested: MachineId) -> Result<ReservationReadiness, ReadinessError> {
        use ReadinessBlocker as Blocker;
        if self.target.machine != requested {
            return Err(ReadinessError::Changed);
        }
        match self.connection {
            ReservationConnection::Unconfigured => {
                return Err(ReadinessError::Blocked(Blocker::Unconfigured));
            }
            ReservationConnection::Offline => {
                return Err(ReadinessError::Blocked(Blocker::Offline));
            }
            ReservationConnection::Unverified => return Err(ReadinessError::Unavailable),
            ReservationConnection::Connected => {}
        }
        self.standby.require(Blocker::Busy)?;
        self.no_open_job.require(Blocker::Busy)?;
        Ok(ReservationReadiness {
            target: self.target,
            model: self.model,
        })
    }
}

/// Inspect the exact reviewed input on the exact configured machine. This
/// descriptor is neither a file read grant nor a command payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightRequest {
    pub target: MachineBinding,
    pub model: MachineModel,
    pub input: BoundInput,
}

/// A live probe's scope, including the bed continuity observed by Machines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveContext {
    pub request: PreflightRequest,
    pub bed: BedRevision,
}

/// Device-side Moonraker preflight, separate from the saved idle read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoonrakerChecks {
    pub supported_private_transport: ReadinessGate,
    pub klipper_ready: ReadinessGate,
    pub standby: ReadinessGate,
    pub virtual_sd_inactive: ReadinessGate,
}

impl MoonrakerChecks {
    fn evaluate(self) -> Result<(), ReadinessError> {
        use ReadinessBlocker as Blocker;
        self.supported_private_transport
            .require(Blocker::Unsupported)?;
        self.klipper_ready.require(Blocker::DeviceNotReady)?;
        self.standby.require(Blocker::Busy)?;
        self.virtual_sd_inactive.require(Blocker::Busy)
    }
}

/// Checks against the independently verified, supported single-tool U1
/// export. Cached monitoring data cannot supply these checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct U1Checks {
    pub fresh_product_and_firmware: ReadinessGate,
    pub direct_tool_mapping: ReadinessGate,
    pub nozzle_diameter: ReadinessGate,
    pub matching_loaded_filament: ReadinessGate,
    pub complete_limits: ReadinessGate,
    pub travel_within_limits: ReadinessGate,
    pub hotend_within_limits: ReadinessGate,
    pub bed_heater_within_limits: ReadinessGate,
}

impl U1Checks {
    fn evaluate(self) -> Result<(), ReadinessError> {
        use ReadinessBlocker as Blocker;
        self.fresh_product_and_firmware.require(Blocker::Firmware)?;
        self.direct_tool_mapping.require(Blocker::ToolMapping)?;
        self.nozzle_diameter.require(Blocker::Nozzle)?;
        self.matching_loaded_filament.require(Blocker::Filament)?;
        self.complete_limits.require(Blocker::Limits)?;
        self.travel_within_limits.require(Blocker::Travel)?;
        self.hotend_within_limits.require(Blocker::Hotend)?;
        self.bed_heater_within_limits.require(Blocker::BedHeater)
    }
}

/// Which live facts were actually evaluated. U1 never falls back to the
/// generic Moonraker gates, even though it uses the same protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveChecks {
    Moonraker(MoonrakerChecks),
    SnapmakerU1 {
        moonraker: MoonrakerChecks,
        u1: U1Checks,
    },
}

impl LiveChecks {
    fn evaluate(self, request: &PreflightRequest) -> Result<(), ReadinessError> {
        if request.input.original.format != InputFormat::Gcode
            || request.input.selection.plate != Plate::Loose
        {
            return Err(ReadinessError::Blocked(ReadinessBlocker::Unsupported));
        }
        match (request.model.as_ref() == SNAPMAKER_U1, self) {
            (false, Self::Moonraker(moonraker)) => moonraker.evaluate(),
            (true, Self::SnapmakerU1 { moonraker, u1 }) => {
                moonraker.evaluate()?;
                u1.evaluate()
            }
            (true, Self::Moonraker(_)) | (false, Self::SnapmakerU1 { .. }) => {
                Err(ReadinessError::Blocked(ReadinessBlocker::Unsupported))
            }
        }
    }
}

/// Fresh diagnostic for this request only. Contains no hold, clearance,
/// instruction, or ability to reuse evidence at a protected write/send.
#[derive(Debug, PartialEq, Eq)]
pub struct LivePreflight {
    context: LiveContext,
    window: Window,
}

impl LivePreflight {
    /// Package successful gates after the owner rechecks the exact binding,
    /// bed continuity, saved eligibility and caller after device I/O.
    ///
    /// # Errors
    /// Refuses late/inconsistent timestamps, changed scope and failed gates.
    pub fn from_checks(
        asked: &LiveContext,
        current: LiveContext,
        checks: LiveChecks,
        started_at: Instant,
        verified_at: Instant,
    ) -> Result<Self, ReadinessError> {
        if asked != &current {
            return Err(ReadinessError::Changed);
        }
        let window =
            Window::capped(started_at, PREFLIGHT_TIMEOUT).ok_or(ReadinessError::Unavailable)?;
        if !window.includes(verified_at) {
            return Err(ReadinessError::Expired);
        }
        checks.evaluate(&current.request)?;
        Ok(Self {
            context: current,
            window: Window {
                since: verified_at,
                ..window
            },
        })
    }

    /// Exact target, input and bed continuity checked by Machines.
    #[must_use]
    pub fn context(&self) -> &LiveContext {
        &self.context
    }

    /// Exclusive freshness deadline, anchored before the check began.
    #[must_use]
    pub fn expires_at(&self) -> Instant {
        self.window.until
    }

    /// Ensure this diagnostic still refers to the supplied current scope.
    /// This does not consult the device, renew evidence or establish authority.
    ///
    /// # Errors
    /// Refuses changed scope or evidence outside its original time window.
    pub fn check_current(&self, current: &LiveContext, now: Instant) -> Result<(), ReadinessError> {
        if *current != self.context {
            return Err(ReadinessError::Changed);
        }
        if !self.window.includes(now) {
            return Err(ReadinessError::Expired);
        }
        Ok(())
    }
}

/// Process-local proof for the registered Production readiness workflow only.
///
/// ```compile_fail
/// use prism3d_contracts::machines::{dispatch_v1, readiness_v1};
/// fn wrong(access: &readiness_v1::MachinesReadinessAccess,
///          grant: &dispatch_v1::ProductionDispatchGrant) {
///     let _ = access.authorize(grant);
/// }
/// ```
pub struct ProductionReadinessGrant(Binding);

/// Matching Machines verifier, independent of the dispatch status verifier.
pub struct MachinesReadinessAccess(Binding);

/// Wire the current readiness read to the registered Production workflow.
#[must_use]
pub fn bind_production_readiness() -> (ProductionReadinessGrant, MachinesReadinessAccess) {
    let binding = Binding::new();
    (
        ProductionReadinessGrant(binding.clone()),
        MachinesReadinessAccess(binding),
    )
}

impl MachinesReadinessAccess {
    /// Verify the release binding before consulting or disclosing owner state.
    ///
    /// # Errors
    /// Returns `Forbidden` for another registration. The receiver must also
    /// verify current Host caller and resource policy.
    pub fn authorize(&self, grant: &ProductionReadinessGrant) -> Result<(), ReadinessError> {
        if self.0.matches(&grant.0) {
            Ok(())
        } else {
            Err(ReadinessError::Forbidden)
        }
    }
}

/// Asynchronous operation of the release-wired readiness port.
pub type ReadinessOperation<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, ReadinessError>> + Send + 'a>>;

/// Current facts for authorized Production review; no reservation, upload,
/// clearance, start authorization, attempt, or reconciliation crosses here.
pub trait MachineReadinessReader: Send + Sync {
    /// Read one machine's saved idle/target facts. Verify the current Host
    /// caller's assignment rights before disclosing machine state.
    ///
    /// # Errors
    /// Refuses unauthorized, missing, unavailable or ineligible machines.
    fn reservation_readiness<'a>(
        &'a self,
        grant: &'a ProductionReadinessGrant,
        caller: &'a Caller,
        machine: MachineId,
    ) -> ReadinessOperation<'a, ReservationReadiness>;

    /// Check current capability and device facts for one exact reviewed input.
    /// Verify current caller and input policy; never find the file by path,
    /// digest or "latest" alone. Repeat the saved idle, binding, bed continuity
    /// and authorization checks after the bounded live probe. No device writes.
    ///
    /// # Errors
    /// Refuses unauthorized, stale, missing, unverified or unsupported input
    /// or machine facts. A positive result is not a bed or dispatch decision.
    fn live_preflight<'a>(
        &'a self,
        grant: &'a ProductionReadinessGrant,
        caller: &'a Caller,
        request: &'a PreflightRequest,
    ) -> ReadinessOperation<'a, LivePreflight>;
}
