use std::num::NonZeroU32;

use chrono::DateTime;
use prism3d_contracts::filament::sensor_bindings_v1::{SensorSource, bind_sensor_source};
use prism3d_contracts::observations::dryer_inputs_v1::{
    CommittedDryerInput, DryerInput, DryerInputBinding, DryerInputReplay, DryerInputScope,
    DryerInputWriter, DryerWriteOutcome, EnergyKwh, MeterBinding, PowerReading, VERSION, Watts,
    bind_dryer_reader, bind_dryer_writer,
};
use prism3d_contracts::observations::measurements_v1::{
    BindingScope, Capability, Resource, Series,
};
use prism3d_observations::Observations;
use uuid::Uuid;

fn scope() -> DryerInputScope {
    let meter = |revision, channel, capability| MeterBinding {
        revision: Uuid::from_u128(revision).into(),
        series: Series {
            channel: Uuid::from_u128(channel).into(),
            capability,
            ..super::series()
        },
    };
    let binding = DryerInputBinding::try_new(
        Uuid::from_u128(17).into(),
        meter(18, 19, Capability::Power),
        Some(meter(20, 21, Capability::Energy)),
    )
    .unwrap();
    DryerInputScope::try_new(binding, DateTime::from_timestamp(100, 0).unwrap(), None).unwrap()
}

pub(super) fn at_capture() -> CommittedDryerInput {
    CommittedDryerInput {
        position: 1,
        version: VERSION,
        input: DryerInput::try_new(
            scope().binding(),
            Uuid::from_u128(22).into(),
            DateTime::from_timestamp(100, 0).unwrap(),
            PowerReading::Available(Watts::try_new(145.5).unwrap()),
            Some(EnergyKwh::try_new(2.75).unwrap()),
        )
        .unwrap(),
    }
}

pub(super) fn after_capture() -> CommittedDryerInput {
    CommittedDryerInput {
        position: 2,
        version: VERSION,
        input: DryerInput::try_new(
            scope().binding(),
            Uuid::from_u128(23).into(),
            DateTime::from_timestamp(101, 0).unwrap(),
            PowerReading::Unavailable,
            None,
        )
        .unwrap(),
    }
}

pub(super) async fn submit(owner: &Observations, input: DryerInput) {
    let scope = scope();
    let binding = scope.binding();
    let power = binding.power().series;
    let (source, assignments) = bind_sensor_source(SensorSource {
        id: power.source,
        generation: power.generation,
    });
    let channel = |meter: MeterBinding| BindingScope {
        resource: Resource::Place(binding.place()),
        revision: meter.revision,
        series: meter.series,
        from: scope.from(),
        until: scope.until(),
    };
    let snapshot = || {
        let channels = vec![channel(binding.power()), channel(binding.energy().unwrap())];
        assignments
            .snapshot(&source, channels, vec![scope])
            .unwrap()
    };
    let hold = assignments
        .intersect_under_hold(&source, &snapshot(), snapshot(), ())
        .unwrap();
    let (producer, access) = bind_dryer_writer(&source);
    let grant = producer.issue(&hold, scope).unwrap();
    assert_eq!(
        owner
            .dryer_writer(access)
            .submit(&grant, &hold, input)
            .await,
        Ok(DryerWriteOutcome::Committed)
    );
}

pub(super) async fn check_replay(owner: &Observations, expected: &[CommittedDryerInput]) {
    let (issuer, access) = bind_dryer_reader(Uuid::from_u128(24).into());
    let grant = issuer.issue(scope());
    let page = owner
        .dryer_reader(access)
        .catch_up(&grant, None, NonZeroU32::MAX)
        .await
        .unwrap();
    assert_eq!(page.inputs(), expected);
    assert_eq!(page.next().position, expected.last().unwrap().position);
    assert!(!page.more());
}
