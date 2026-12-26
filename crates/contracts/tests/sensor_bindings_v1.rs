use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use chrono::{DateTime, Utc};
use prism3d_contracts::{
    filament::sensor_bindings_v1::{
        SensorBindingError, SensorBindingGrant, SensorBindingHold, SensorBindingSnapshot,
        SensorBindings, SensorSource, VERSION, bind_sensor_source,
    },
    observations::{
        dryer_inputs_v1::{
            DryerInput, DryerInputBinding, DryerInputScope, DryerInputWriteGrant, DryerInputWriter,
            DryerWriteError, DryerWriteOutcome, EnergyKwh, MeterBinding, PowerReading, Watts,
            bind_dryer_writer,
        },
        measurements_v1::{BindingScope, Capability, Resource, Series},
    },
};
use uuid::Uuid;

fn id<T: From<Uuid>>(number: u128) -> T {
    Uuid::from_u128(number).into()
}

fn at(second: i64) -> DateTime<Utc> {
    DateTime::from_timestamp_secs(second).unwrap()
}

fn source() -> SensorSource {
    SensorSource {
        id: id(1),
        generation: id(2),
    }
}

fn meter(capability: Capability, revision: u128) -> BindingScope {
    BindingScope {
        resource: Resource::Place(id(30)),
        revision: id(revision),
        series: Series {
            source: source().id,
            generation: source().generation,
            device: id(revision + 10),
            capability,
            channel: id(revision + 20),
        },
        from: at(3),
        until: None,
    }
}

fn dryer(energy: Option<BindingScope>) -> DryerInputScope {
    fn assigned(scope: BindingScope) -> MeterBinding {
        MeterBinding {
            revision: scope.revision,
            series: scope.series,
        }
    }
    let binding = DryerInputBinding::try_new(
        id(30),
        assigned(meter(Capability::Power, 1)),
        energy.map(assigned),
    )
    .unwrap();
    DryerInputScope::try_new(binding, at(5), None).unwrap()
}

fn input(
    scope: DryerInputScope,
    second: i64,
    power: PowerReading,
    energy: Option<f64>,
) -> DryerInput {
    DryerInput::try_new(
        scope.binding(),
        id(7),
        at(second),
        power,
        energy.map(|value| EnergyKwh::try_new(value).unwrap()),
    )
    .unwrap()
}

type Operation<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

#[test]
fn external_client_pins_both_versioned_ports() {
    type Current = for<'a> fn(
        &'a dyn SensorBindings,
        &'a SensorBindingGrant,
    ) -> Operation<'a, SensorBindingSnapshot, SensorBindingError>;
    type Hold = for<'a> fn(
        &'a dyn SensorBindings,
        &'a SensorBindingGrant,
        &'a SensorBindingSnapshot,
    ) -> Operation<'a, SensorBindingHold, SensorBindingError>;
    type Write = for<'a> fn(
        &'a dyn DryerInputWriter,
        &'a DryerInputWriteGrant,
        &'a SensorBindingHold,
        DryerInput,
    ) -> Operation<'a, DryerWriteOutcome, DryerWriteError>;
    let _: Current = |port, grant| port.current(grant);
    let _: Hold = |port, grant, before| port.hold_unchanged(grant, before);
    let _: Write = |port, grant, hold, input| port.submit(grant, hold, input);
    assert_eq!(VERSION, 1_u16);
}

#[test]
fn a_foreign_registration_cannot_read_or_hold_the_same_sources_assignments() {
    let (grant, owner) = bind_sensor_source(source());
    let (foreign, foreign_owner) = bind_sensor_source(source());
    assert_eq!(
        owner.authorize(&foreign),
        Err(SensorBindingError::Forbidden)
    );
    let before = foreign_owner.snapshot(&foreign, vec![], vec![]).unwrap();
    assert_eq!(
        owner.authorize_snapshot(&grant, &before),
        Err(SensorBindingError::Forbidden)
    );
}

#[test]
fn a_source_snapshot_refuses_a_foreign_namespace_or_a_non_place_role() {
    let (grant, owner) = bind_sensor_source(source());
    let power = meter(Capability::Power, 1);
    for invalid in [
        BindingScope {
            series: Series {
                source: id(99),
                ..power.series
            },
            ..power
        },
        BindingScope {
            series: Series {
                generation: id(99),
                ..power.series
            },
            ..power
        },
        BindingScope {
            resource: Resource::Machine(id(99)),
            ..power
        },
        meter(Capability::FanSpeed, 2),
    ] {
        assert_eq!(
            owner.snapshot(&grant, vec![invalid], vec![]).err(),
            Some(SensorBindingError::Unavailable)
        );
    }
}

#[test]
fn a_dryer_scope_cannot_claim_an_unassigned_counter_or_hide_an_assigned_counter() {
    let (grant, owner) = bind_sensor_source(source());
    let energy = meter(Capability::Energy, 2);
    let power = meter(Capability::Power, 1);
    for (channels, scope) in [
        (vec![power], dryer(Some(energy))),
        (vec![power, energy], dryer(None)),
    ] {
        assert_eq!(
            owner.snapshot(&grant, channels, vec![scope]).err(),
            Some(SensorBindingError::Unavailable)
        );
    }
}

#[test]
fn a_rebound_role_and_newly_assigned_role_do_not_survive_provider_io_intersection() {
    let (grant, owner) = bind_sensor_source(source());
    let power = meter(Capability::Power, 1);
    let old_energy = meter(Capability::Energy, 2);
    let new_energy = meter(Capability::Energy, 3);
    let humidity = meter(Capability::RelativeHumidity, 4);
    let before = owner
        .snapshot(
            &grant,
            vec![power, old_energy],
            vec![dryer(Some(old_energy))],
        )
        .unwrap();
    let current = owner
        .snapshot(
            &grant,
            vec![power, new_energy, humidity],
            vec![dryer(Some(new_energy))],
        )
        .unwrap();
    let hold = owner
        .intersect_under_hold(&grant, &before, current, ())
        .unwrap();
    assert_eq!(hold.unchanged().channels(), &[power]);
    assert_eq!(hold.unchanged().dryers(), &[]);
}

struct Guard(Arc<AtomicBool>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

#[test]
fn an_unchanged_pair_is_usable_while_the_commit_guard_is_held() {
    let (grant, owner) = bind_sensor_source(source());
    let (producer, writer) = bind_dryer_writer(&grant);
    let power = meter(Capability::Power, 1);
    let scope = dryer(None);
    let view = || owner.snapshot(&grant, vec![power], vec![scope]).unwrap();
    let released = Arc::new(AtomicBool::new(false));
    let hold = owner
        .intersect_under_hold(&grant, &view(), view(), Guard(Arc::clone(&released)))
        .unwrap();
    let write = producer.issue(&hold, scope).unwrap();
    let outage = input(scope, 5, PowerReading::Unavailable, None);
    assert_eq!(writer.authorize(&write, &hold, outage), Ok(()));
    let dispatched = hold.retain_for_commit();
    assert!(!released.load(Ordering::Relaxed));
    drop(hold);
    assert!(!released.load(Ordering::Relaxed));
    drop(dispatched);
    assert!(released.load(Ordering::Relaxed));
}

#[test]
fn a_previously_authorized_write_cannot_cross_disable_or_backdate_its_input() {
    let (grant, owner) = bind_sensor_source(source());
    let (producer, writer) = bind_dryer_writer(&grant);
    let power = meter(Capability::Power, 1);
    let scope = dryer(None);
    let view = || owner.snapshot(&grant, vec![power], vec![scope]).unwrap();
    let hold = owner
        .intersect_under_hold(&grant, &view(), view(), ())
        .unwrap();
    let write = producer.issue(&hold, scope).unwrap();
    let before_enable = input(scope, 4, PowerReading::Unavailable, None);
    assert_eq!(
        writer.authorize(&write, &hold, before_enable),
        Err(DryerWriteError::Forbidden)
    );
    let disabled = owner.snapshot(&grant, vec![power], vec![]).unwrap();
    let hold = owner
        .intersect_under_hold(&grant, &view(), disabled, ())
        .unwrap();
    assert_eq!(
        producer.issue(&hold, scope).err(),
        Some(DryerWriteError::StaleBinding)
    );
    assert_eq!(
        writer.authorize(
            &write,
            &hold,
            input(scope, 6, PowerReading::Unavailable, None)
        ),
        Err(DryerWriteError::StaleBinding)
    );
}

#[test]
fn reminting_a_writer_or_filament_sensor_hold_does_not_grant_submission() {
    let (grant, owner) = bind_sensor_source(source());
    let (producer, writer) = bind_dryer_writer(&grant);
    let (foreign_producer, _) = bind_dryer_writer(&grant);
    let (foreign_grant, foreign_owner) = bind_sensor_source(source());
    let power = meter(Capability::Power, 1);
    let scope = dryer(None);
    let view = || owner.snapshot(&grant, vec![power], vec![scope]).unwrap();
    let foreign_view = || {
        foreign_owner
            .snapshot(&foreign_grant, vec![power], vec![scope])
            .unwrap()
    };
    let hold = owner
        .intersect_under_hold(&grant, &view(), view(), ())
        .unwrap();
    let other_hold = foreign_owner
        .intersect_under_hold(&foreign_grant, &foreign_view(), foreign_view(), ())
        .unwrap();
    let write = producer.issue(&hold, scope).unwrap();
    let other_write = foreign_producer.issue(&hold, scope).unwrap();
    let outage = input(scope, 5, PowerReading::Unavailable, None);
    assert_eq!(
        writer.authorize(&write, &other_hold, outage),
        Err(DryerWriteError::Forbidden)
    );
    assert_eq!(
        writer.authorize(&other_write, &hold, outage),
        Err(DryerWriteError::Forbidden)
    );
}

#[test]
fn retry_cannot_replace_an_outage_or_fill_in_a_counter_under_the_same_id() {
    let scope = dryer(Some(meter(Capability::Energy, 2)));
    let accepted = input(scope, 7, PowerReading::Unavailable, None);
    assert_eq!(
        accepted.check_retry(accepted),
        Ok(DryerWriteOutcome::Duplicate)
    );
    for replacement in [
        input(
            scope,
            7,
            PowerReading::Available(Watts::try_new(0.0).unwrap()),
            None,
        ),
        input(scope, 7, PowerReading::Unavailable, Some(4.0)),
        input(scope, 8, PowerReading::Unavailable, None),
    ] {
        assert_eq!(
            replacement.check_retry(accepted),
            Err(DryerWriteError::Conflict)
        );
    }
}
