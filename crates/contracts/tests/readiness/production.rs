use std::num::{NonZeroU32, NonZeroU64};
use std::time::{Duration, Instant};

use prism3d_contracts::machines::dispatch_v1::MachineBinding;
use prism3d_contracts::machines::readiness_v1::{
    BedRevision, LiveChecks, LiveContext, LivePreflight, MachineModel, MoonrakerChecks,
    PREFLIGHT_TIMEOUT, PreflightRequest, ReadinessBlocker, ReadinessError, ReadinessGate,
    ReservationConnection, ReservationFacts, ReservationReadiness, U1Checks,
    bind_production_readiness,
};
use prism3d_contracts::projects::protected_input_v1::{
    BoundInput, ByteCount, InputFormat, InputSelection, Original, Plate, ProjectsHistory,
    Sha256Digest, Source,
};
use uuid::Uuid;

fn context() -> LiveContext {
    LiveContext {
        bed: Uuid::from_u128(1).into(),
        request: PreflightRequest {
            target: MachineBinding {
                machine: Uuid::from_u128(2).into(),
                revision: Uuid::from_u128(3).into(),
            },
            model: "snapmaker-u1".try_into().unwrap(),
            input: BoundInput {
                history: ProjectsHistory {
                    store: Uuid::from_u128(4).into(),
                    generation: Uuid::from_u128(5).into(),
                },
                submitter: Uuid::from_u128(6).into(),
                selection: InputSelection {
                    source: Source::Artifact(Uuid::from_u128(7).into()),
                    plate: Plate::Loose,
                },
                original: Original {
                    id: Uuid::from_u128(8).into(),
                    digest: Sha256Digest([9; 32]),
                    size: ByteCount(NonZeroU64::MIN),
                    format: InputFormat::Gcode,
                },
            },
        },
    }
}

fn moonraker() -> MoonrakerChecks {
    MoonrakerChecks {
        supported_private_transport: ReadinessGate::Passed,
        klipper_ready: ReadinessGate::Passed,
        standby: ReadinessGate::Passed,
        virtual_sd_inactive: ReadinessGate::Passed,
    }
}

fn u1() -> U1Checks {
    U1Checks {
        fresh_product_and_firmware: ReadinessGate::Passed,
        direct_tool_mapping: ReadinessGate::Passed,
        nozzle_diameter: ReadinessGate::Passed,
        matching_loaded_filament: ReadinessGate::Passed,
        complete_limits: ReadinessGate::Passed,
        travel_within_limits: ReadinessGate::Passed,
        hotend_within_limits: ReadinessGate::Passed,
        bed_heater_within_limits: ReadinessGate::Passed,
    }
}

fn idle() -> ReservationFacts {
    let request = context().request;
    ReservationFacts {
        target: request.target,
        model: Some(request.model),
        connection: ReservationConnection::Connected,
        standby: ReadinessGate::Passed,
        no_open_job: ReadinessGate::Passed,
    }
}

#[test]
fn only_the_registered_production_workflow_can_read_readiness() {
    let (grant, access) = bind_production_readiness();
    let (foreign, _) = bind_production_readiness();
    assert_eq!(access.authorize(&grant), Ok(()));
    assert_eq!(access.authorize(&foreign), Err(ReadinessError::Forbidden));
}

#[test]
fn reservation_reads_the_exact_machine_and_returns_its_saved_binding() {
    let facts = idle();
    let target = facts.target;
    let model = facts.model.clone();
    assert_eq!(
        facts.clone().evaluate(target.machine),
        Ok(ReservationReadiness { target, model })
    );
    assert_eq!(
        facts.evaluate(Uuid::from_u128(97).into()),
        Err(ReadinessError::Changed)
    );
}

#[test]
fn saved_model_keys_reject_empty_and_surrounding_whitespace() {
    for invalid in ["", "\n", " snapmaker-u1", "snapmaker-u1\u{a0}"] {
        assert_eq!(
            invalid.parse::<MachineModel>(),
            Err(ReadinessError::Unavailable)
        );
        assert_eq!(
            MachineModel::try_from(invalid),
            Err(ReadinessError::Unavailable)
        );
    }
}

#[test]
fn saved_model_keys_preserve_nonempty_values_without_surrounding_whitespace() {
    for key in ["snapmaker-u1", "Custom Model"] {
        assert_eq!(key.parse::<MachineModel>().unwrap().as_ref(), key);
        assert_eq!(MachineModel::try_from(key).unwrap().as_ref(), key);
    }
}

#[test]
fn saved_standby_cannot_hide_an_open_or_unverified_job() {
    let target = idle().target;
    let busy = Err(ReadinessError::Blocked(ReadinessBlocker::Busy));
    for (facts, expected) in [
        (
            ReservationFacts {
                no_open_job: ReadinessGate::Refused,
                ..idle()
            },
            busy.clone(),
        ),
        (
            ReservationFacts {
                standby: ReadinessGate::Refused,
                ..idle()
            },
            busy,
        ),
        (
            ReservationFacts {
                no_open_job: ReadinessGate::Unverified,
                ..idle()
            },
            Err(ReadinessError::Unavailable),
        ),
    ] {
        assert_eq!(facts.evaluate(target.machine), expected);
    }
}

#[test]
fn an_unverifiable_owner_is_not_a_known_offline_or_unconfigured_machine() {
    let target = idle().target;
    for (connection, error) in [
        (
            ReservationConnection::Unconfigured,
            ReadinessError::Blocked(ReadinessBlocker::Unconfigured),
        ),
        (
            ReservationConnection::Offline,
            ReadinessError::Blocked(ReadinessBlocker::Offline),
        ),
        (
            ReservationConnection::Unverified,
            ReadinessError::Unavailable,
        ),
    ] {
        assert_eq!(
            ReservationFacts {
                connection,
                ..idle()
            }
            .evaluate(target.machine),
            Err(error)
        );
    }
}

#[test]
fn every_moonraker_gate_must_pass_even_if_saved_readiness_was_idle() {
    let now = Instant::now();
    let mut current = context();
    current.request.model = "other-moonraker".try_into().unwrap();
    for (checks, error) in [
        (
            MoonrakerChecks {
                supported_private_transport: ReadinessGate::Refused,
                ..moonraker()
            },
            ReadinessError::Blocked(ReadinessBlocker::Unsupported),
        ),
        (
            MoonrakerChecks {
                klipper_ready: ReadinessGate::Refused,
                ..moonraker()
            },
            ReadinessError::Blocked(ReadinessBlocker::DeviceNotReady),
        ),
        (
            MoonrakerChecks {
                standby: ReadinessGate::Refused,
                ..moonraker()
            },
            ReadinessError::Blocked(ReadinessBlocker::Busy),
        ),
        (
            MoonrakerChecks {
                virtual_sd_inactive: ReadinessGate::Unverified,
                ..moonraker()
            },
            ReadinessError::Unavailable,
        ),
    ] {
        let result = LivePreflight::from_checks(
            &current,
            current.clone(),
            LiveChecks::Moonraker(checks),
            now,
            now,
        );
        assert_eq!(result, Err(error));
    }
    let fresh = LivePreflight::from_checks(
        &current,
        current.clone(),
        LiveChecks::Moonraker(moonraker()),
        now,
        now,
    )
    .unwrap();
    assert_eq!(fresh.context(), &current);
}

#[test]
fn u1_never_passes_with_generic_moonraker_evidence_or_another_format() {
    let now = Instant::now();
    let current = context();
    let generic = LivePreflight::from_checks(
        &current,
        current.clone(),
        LiveChecks::Moonraker(moonraker()),
        now,
        now,
    );
    let unsupported = Err(ReadinessError::Blocked(ReadinessBlocker::Unsupported));
    assert_eq!(generic, unsupported);
    let mut unsupported_input = current;
    unsupported_input.request.input.original.format = InputFormat::Sliced3mf;
    unsupported_input.request.input.selection.plate = Plate::Numbered(NonZeroU32::MIN);
    let checks = LiveChecks::SnapmakerU1 {
        moonraker: moonraker(),
        u1: u1(),
    };
    let result = LivePreflight::from_checks(
        &unsupported_input,
        unsupported_input.clone(),
        checks,
        now,
        now,
    );
    assert_eq!(result, unsupported);
}

#[test]
fn a_u1_preflight_refuses_wrong_or_unverifiable_hardware_and_limits() {
    let now = Instant::now();
    let current = context();
    let refused = ReadinessGate::Refused;
    let cases = [
        (
            U1Checks {
                fresh_product_and_firmware: refused,
                ..u1()
            },
            ReadinessBlocker::Firmware,
        ),
        (
            U1Checks {
                direct_tool_mapping: refused,
                ..u1()
            },
            ReadinessBlocker::ToolMapping,
        ),
        (
            U1Checks {
                nozzle_diameter: refused,
                ..u1()
            },
            ReadinessBlocker::Nozzle,
        ),
        (
            U1Checks {
                matching_loaded_filament: refused,
                ..u1()
            },
            ReadinessBlocker::Filament,
        ),
        (
            U1Checks {
                complete_limits: refused,
                ..u1()
            },
            ReadinessBlocker::Limits,
        ),
        (
            U1Checks {
                travel_within_limits: refused,
                ..u1()
            },
            ReadinessBlocker::Travel,
        ),
        (
            U1Checks {
                hotend_within_limits: refused,
                ..u1()
            },
            ReadinessBlocker::Hotend,
        ),
        (
            U1Checks {
                bed_heater_within_limits: refused,
                ..u1()
            },
            ReadinessBlocker::BedHeater,
        ),
    ];
    for (u1, blocker) in cases {
        let checks = LiveChecks::SnapmakerU1 {
            moonraker: moonraker(),
            u1,
        };
        assert_eq!(
            LivePreflight::from_checks(&current, current.clone(), checks, now, now),
            Err(ReadinessError::Blocked(blocker))
        );
    }
}

fn u1_checks() -> LiveChecks {
    LiveChecks::SnapmakerU1 {
        moonraker: moonraker(),
        u1: u1(),
    }
}

#[test]
fn preflight_cannot_retarget_or_survive_changes_during_or_after_the_probe() {
    let now = Instant::now();
    let current = context();
    let preflight =
        LivePreflight::from_checks(&current, current.clone(), u1_checks(), now, now).unwrap();
    let LiveContext { request, bed } = preflight.context();
    let PreflightRequest {
        target,
        model,
        input,
    } = request;
    let _: (&BedRevision, &MachineBinding, &MachineModel, &BoundInput) =
        (bed, target, model, input);

    // Even the same digest and machine ID cannot hide another input/source,
    // a new configuration, a divergent restore, or an invalidated bed.
    for change in [
        |c: &mut LiveContext| c.request.target.revision = Uuid::from_u128(10).into(),
        |c: &mut LiveContext| c.request.target.machine = Uuid::from_u128(11).into(),
        |c: &mut LiveContext| {
            c.request.input.selection.source = Source::Artifact(Uuid::from_u128(12).into())
        },
        |c: &mut LiveContext| c.request.input.history.generation = Uuid::from_u128(13).into(),
        |c: &mut LiveContext| c.bed = Uuid::from_u128(14).into(),
    ] {
        let mut changed = current.clone();
        change(&mut changed);
        assert_eq!(
            LivePreflight::from_checks(&current, changed.clone(), u1_checks(), now, now),
            Err(ReadinessError::Changed)
        );
        assert_eq!(
            preflight.check_current(&changed, now),
            Err(ReadinessError::Changed)
        );
    }
}

#[test]
fn late_device_replies_never_refresh_or_win_at_the_preflight_deadline() {
    let start = Instant::now();
    let current = context();
    let expires = start + Duration::from_secs(30);
    let almost_late = expires - Duration::from_millis(1);
    let verified =
        LivePreflight::from_checks(&current, current.clone(), u1_checks(), start, almost_late)
            .unwrap();
    assert_eq!(PREFLIGHT_TIMEOUT, Duration::from_secs(30));
    assert_eq!(verified.expires_at(), expires);
    assert_eq!(
        verified.check_current(&current, start),
        Err(ReadinessError::Expired)
    );
    assert_eq!(verified.check_current(&current, almost_late), Ok(()));
    assert_eq!(
        verified.check_current(&current, expires),
        Err(ReadinessError::Expired)
    );
    assert_eq!(
        LivePreflight::from_checks(&current, current.clone(), u1_checks(), start, expires),
        Err(ReadinessError::Expired)
    );
}
