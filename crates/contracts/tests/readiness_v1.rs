#[path = "readiness/placement.rs"]
mod placement;
#[path = "readiness/production.rs"]
mod production;

use std::future::Future;
use std::pin::Pin;

use prism3d_contracts::host::identity_v1::Caller;
use prism3d_contracts::machines::MachineId;
use prism3d_contracts::machines::readiness_v1::{
    FilamentPlacementGrant, LivePreflight, MachineReadinessReader, PlacementCheck, PlacementError,
    PlacementHold, PlacementReader, PlacementReport, PlacementReview, PlacementState,
    PlacementTarget, PreflightRequest, ProductionReadinessGrant, ReadinessBlocker, ReadinessError,
    ReservationReadiness, VERSION,
};

type Op<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

#[test]
fn v1_keeps_all_four_reads_exact_authorized_and_object_safe() {
    assert_eq!(VERSION, 1_u16);
    let _: for<'a> fn(
        &'a dyn PlacementReader,
        &'a FilamentPlacementGrant,
        &'a Caller,
        &'a PlacementTarget,
    ) -> Op<'a, PlacementReview, PlacementError> =
        |reader, grant, caller, target| reader.current_placement(grant, caller, target);
    let _: for<'a> fn(
        &'a dyn PlacementReader,
        &'a FilamentPlacementGrant,
        &'a Caller,
        PlacementCheck<'a>,
    ) -> Op<'a, PlacementHold, PlacementError> =
        |reader, grant, caller, check| reader.hold_placement(grant, caller, check);
    let _: for<'a> fn(
        &'a dyn MachineReadinessReader,
        &'a ProductionReadinessGrant,
        &'a Caller,
        MachineId,
    ) -> Op<'a, ReservationReadiness, ReadinessError> =
        |reader, grant, caller, machine| reader.reservation_readiness(grant, caller, machine);
    let _: for<'a> fn(
        &'a dyn MachineReadinessReader,
        &'a ProductionReadinessGrant,
        &'a Caller,
        &'a PreflightRequest,
    ) -> Op<'a, LivePreflight, ReadinessError> =
        |reader, grant, caller, request| reader.live_preflight(grant, caller, request);
}

#[test]
fn v1_placement_and_readiness_answers_are_exhaustive() {
    let _: fn(PlacementState) -> Option<PlacementReport> = |state| match state {
        PlacementState::ManualExternal => None,
        PlacementState::AttachedAms(report) | PlacementState::AttachedExternal(report) => {
            Some(report)
        }
    };
    let _: fn(PlacementReport) -> Option<bool> = |report| match report {
        PlacementReport::Unreported => None,
        PlacementReport::Empty => Some(false),
        PlacementReport::Loaded { tag: _ } => Some(true),
    };
    let _: fn(PlacementError) -> bool = |error| match error {
        PlacementError::Forbidden | PlacementError::Unavailable | PlacementError::TargetMissing => {
            false
        }
        PlacementError::Changed
        | PlacementError::Expired
        | PlacementError::NotUnreportedExternal
        | PlacementError::TagNotReported => true,
    };
    let _: fn(ReadinessError) -> bool = |error| match error {
        ReadinessError::Forbidden
        | ReadinessError::Unavailable
        | ReadinessError::MachineMissing => false,
        ReadinessError::Changed | ReadinessError::Expired => true,
        ReadinessError::Blocked(blocker) => match blocker {
            ReadinessBlocker::Unconfigured
            | ReadinessBlocker::Offline
            | ReadinessBlocker::Busy
            | ReadinessBlocker::Unsupported
            | ReadinessBlocker::DeviceNotReady
            | ReadinessBlocker::Firmware
            | ReadinessBlocker::ToolMapping
            | ReadinessBlocker::Nozzle
            | ReadinessBlocker::Filament
            | ReadinessBlocker::Limits
            | ReadinessBlocker::Travel
            | ReadinessBlocker::Hotend
            | ReadinessBlocker::BedHeater => false,
        },
    };
}
