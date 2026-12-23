use std::{future::Future, num::NonZeroU32, pin::Pin};

use chrono::{DateTime, Utc};
use prism3d_contracts::observations::{
    dryer_inputs_v1::{
        AuthorizedDryerInputScope, CommittedDryerInput, DryerInput, DryerInputBinding,
        DryerInputCursor, DryerInputError, DryerInputGrant, DryerInputPage, DryerInputReplay,
        DryerInputScope, DryerInputWindow, DryerReplayError, DryerScopeError, EnergyKwh,
        MeterBinding, PowerReading, VERSION, Watts, bind_dryer_reader,
    },
    measurements_v1::{Capability, Series},
};
use uuid::Uuid;

fn id<T: From<Uuid>>(number: u128) -> T {
    Uuid::from_u128(number).into()
}

fn at(second: i64) -> DateTime<Utc> {
    DateTime::from_timestamp_secs(second).unwrap()
}

fn power_meter() -> MeterBinding {
    MeterBinding {
        revision: id(2),
        series: Series {
            source: id(3),
            generation: id(4),
            device: id(5),
            capability: Capability::Power,
            channel: id(6),
        },
    }
}

fn energy_meter() -> MeterBinding {
    MeterBinding {
        revision: id(7),
        series: Series {
            device: id(8),
            capability: Capability::Energy,
            channel: id(9),
            ..power_meter().series
        },
    }
}

fn binding() -> DryerInputBinding {
    DryerInputBinding::try_new(id(1), power_meter(), Some(energy_meter())).unwrap()
}

fn scope() -> DryerInputScope {
    DryerInputScope::try_new(binding(), at(10), Some(at(30))).unwrap()
}

fn authorized() -> AuthorizedDryerInputScope {
    let (issuer, access) = bind_dryer_reader(id(10));
    access.authorize(&issuer.issue(scope())).unwrap()
}

fn window() -> DryerInputWindow {
    DryerInputWindow {
        reader: id(10),
        scope: scope(),
        history: id(11),
        timeline: id(12),
        floor: 0,
        tail: 3,
    }
}

fn cursor(position: u64) -> DryerInputCursor {
    DryerInputCursor {
        version: 1,
        reader: id(10),
        scope: scope(),
        history: id(11),
        timeline: id(12),
        position,
    }
}

fn limit(count: u32) -> NonZeroU32 {
    NonZeroU32::new(count).unwrap()
}

fn row(
    position: u64,
    second: i64,
    power: PowerReading,
    energy: Option<EnergyKwh>,
) -> CommittedDryerInput {
    CommittedDryerInput {
        position,
        version: 1,
        input: DryerInput::try_new(
            binding(),
            id(100 + u128::from(position)),
            at(second),
            power,
            energy,
        )
        .unwrap(),
    }
}

fn watts(value: f64) -> PowerReading {
    PowerReading::Available(Watts::try_new(value).unwrap())
}

#[test]
fn external_client_pins_the_versioned_pair_replay_port() {
    type CatchUp = for<'a> fn(
        &'a dyn DryerInputReplay,
        &'a DryerInputGrant,
        Option<DryerInputCursor>,
        NonZeroU32,
    ) -> Pin<
        Box<dyn Future<Output = Result<DryerInputPage, DryerReplayError>> + Send + 'a>,
    >;
    let _: CatchUp = |port, grant, after, limit| port.catch_up(grant, after, limit);
    assert_eq!(VERSION, 1_u16);
}

#[test]
fn separate_meter_assignments_keep_their_own_identity_in_the_pair() {
    let pair = row(1, 10, watts(0.0), Some(EnergyKwh::try_new(2.5).unwrap())).input;
    assert_eq!(pair.binding().place(), id(1));
    assert_eq!(pair.binding().power().revision, id(2));
    assert_eq!(pair.binding().power().series.device, id(5));
    let counter = pair.binding().energy().unwrap();
    assert_eq!(counter.revision, id(7));
    assert_eq!(counter.series.device, id(8));
    let PowerReading::Available(value) = pair.power() else {
        panic!("zero watts must be an available reading");
    };
    assert_eq!(value.get(), 0.0);
    assert_eq!(pair.energy().map(EnergyKwh::get), Some(2.5));
    assert_eq!(pair.id(), id(101));
    assert_eq!(pair.observed_at(), at(10));
}

#[test]
fn a_counter_is_optional_but_never_accepted_without_an_energy_assignment() {
    let no_meter = DryerInputBinding::try_new(id(1), power_meter(), None).unwrap();
    let unavailable = PowerReading::Unavailable;
    assert_eq!(
        DryerInput::try_new(
            no_meter,
            id(20),
            at(10),
            unavailable,
            Some(EnergyKwh::try_new(0.0).unwrap()),
        ),
        Err(DryerInputError::UnboundEnergy)
    );
    let missing = row(1, 10, watts(12.0), None).input;
    assert_eq!(missing.binding().energy(), Some(energy_meter()));
    assert_eq!(missing.energy(), None);
}

#[test]
fn unusable_values_do_not_become_measured_power_or_counter_evidence() {
    for value in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(Watts::try_new(value), Err(DryerInputError::InvalidValue));
        assert_eq!(
            EnergyKwh::try_new(value),
            Err(DryerInputError::InvalidValue)
        );
    }
}

#[test]
fn role_and_source_generation_must_match_the_projection() {
    let power = power_meter();
    let energy = energy_meter();
    assert_eq!(
        DryerInputBinding::try_new(id(1), energy, None),
        Err(DryerScopeError::PowerCapability)
    );
    assert_eq!(
        DryerInputBinding::try_new(id(1), power, Some(power)),
        Err(DryerScopeError::EnergyCapability)
    );
    for series in [
        Series {
            source: id(99),
            ..energy.series
        },
        Series {
            generation: id(99),
            ..energy.series
        },
    ] {
        assert_eq!(
            DryerInputBinding::try_new(id(1), power, Some(MeterBinding { series, ..energy })),
            Err(DryerScopeError::DifferentSource)
        );
    }
}

#[test]
fn scope_refuses_empty_or_inverted_intervals() {
    for end in [at(10), at(9)] {
        assert_eq!(
            DryerInputScope::try_new(binding(), at(10), Some(end)),
            Err(DryerScopeError::InvalidInterval)
        );
    }
}

#[test]
fn reissuing_a_reader_id_does_not_recreate_its_release_grant() {
    let (issuer, access) = bind_dryer_reader(id(10));
    let (foreign, _) = bind_dryer_reader(id(10));
    assert_eq!(
        access.authorize(&foreign.issue(scope())),
        Err(DryerReplayError::Forbidden)
    );
    let proof = access.authorize(&issuer.issue(scope())).unwrap();
    assert_eq!(proof.reader(), id(10));
    assert_eq!(proof.scope().binding().place(), id(1));
    assert_eq!(proof.scope().from(), at(10));
    assert_eq!(proof.scope().until(), Some(at(30)));
}

#[test]
fn paging_retains_an_outage_before_a_reconnect_and_does_not_sort_by_event_time() {
    let retained = DryerInputWindow {
        tail: 4,
        ..window()
    };
    let first = row(1, 10, watts(25.0), Some(EnergyKwh::try_new(3.0).unwrap()));
    let outage = row(2, 25, PowerReading::Unavailable, None);
    let restored = row(3, 26, watts(18.0), None);
    let late = row(4, 23, watts(14.0), None);
    let before =
        DryerInputPage::checked(authorized(), retained, None, limit(2), vec![first, outage])
            .unwrap();
    assert_eq!(before.next(), cursor(2));
    assert!(before.more());
    assert_eq!(before.inputs(), &[first, outage]);
    assert_eq!(before.inputs()[1].input.power(), PowerReading::Unavailable);
    let after = DryerInputPage::checked(
        authorized(),
        retained,
        Some(before.next()),
        limit(2),
        vec![restored, late],
    )
    .unwrap();
    assert_eq!(after.inputs(), &[restored, late]);
    assert_eq!(after.next(), cursor(4));
    assert!(!after.more());
}

#[test]
fn checkpoints_and_windows_cannot_be_reused_for_other_readers_or_time_scopes() {
    let other_reader = DryerInputCursor {
        reader: id(31),
        ..cursor(3)
    };
    let wider = DryerInputScope::try_new(binding(), at(9), None).unwrap();
    let other_scope = DryerInputCursor {
        scope: wider,
        ..cursor(3)
    };
    for checkpoint in [other_reader, other_scope] {
        assert_eq!(
            window().resume_after(authorized(), Some(checkpoint)),
            Err(DryerReplayError::WrongScope)
        );
    }
    let foreign_window = DryerInputWindow {
        reader: id(31),
        ..window()
    };
    assert_eq!(
        foreign_window.resume_after(authorized(), None),
        Err(DryerReplayError::WrongScope)
    );
}

#[test]
fn a_page_cannot_include_other_placements_meter_revisions_or_channels() {
    let original = binding();
    let power = original.power();
    let energy = energy_meter();
    let power_rebound = MeterBinding {
        revision: id(30),
        ..power
    };
    let energy_rebound = MeterBinding {
        revision: id(31),
        ..energy
    };
    let energy_retuned = MeterBinding {
        series: Series {
            channel: id(32),
            ..energy.series
        },
        ..energy
    };
    for (place, power, energy) in [
        (id(31), power, Some(energy)),
        (original.place(), power_rebound, Some(energy)),
        (original.place(), power, Some(energy_rebound)),
        (original.place(), power, Some(energy_retuned)),
        (original.place(), power, None),
    ] {
        let wrong = DryerInputBinding::try_new(place, power, energy).unwrap();
        let record = row(1, 10, watts(20.0), None);
        let bad = CommittedDryerInput {
            input: DryerInput::try_new(wrong, id(101), at(10), watts(20.0), None).unwrap(),
            ..record
        };
        assert_eq!(
            DryerInputPage::checked(authorized(), window(), None, limit(1), vec![bad]),
            Err(DryerReplayError::WrongScope)
        );
    }
}

#[test]
fn replay_cannot_expose_inputs_outside_the_half_open_observation_interval() {
    for second in [9, 30] {
        let bad = row(1, second, PowerReading::Unavailable, None);
        assert_eq!(
            DryerInputPage::checked(authorized(), window(), None, limit(1), vec![bad]),
            Err(DryerReplayError::WrongScope)
        );
    }
}

#[test]
fn a_restored_timeline_cannot_resume_a_checkpoint_even_at_the_same_tail() {
    let restored = DryerInputWindow {
        timeline: id(30),
        ..window()
    };
    assert_eq!(
        restored.resume_after(authorized(), Some(cursor(3))),
        Err(DryerReplayError::DifferentHistory)
    );
}

#[test]
fn retention_does_not_silently_move_a_new_or_expired_reader_to_the_floor() {
    let pruned = DryerInputWindow {
        floor: 2,
        ..window()
    };
    for after in [None, Some(cursor(1))] {
        assert_eq!(
            pruned.resume_after(authorized(), after),
            Err(DryerReplayError::Expired)
        );
    }
    assert_eq!(pruned.resume_after(authorized(), Some(cursor(2))), Ok(2));
    assert_eq!(
        pruned.resume_after(authorized(), Some(cursor(4))),
        Err(DryerReplayError::Ahead)
    );
}

#[test]
fn a_caught_up_page_preserves_the_checkpoint_and_an_unexplained_empty_page_is_a_gap() {
    assert_eq!(
        DryerInputPage::checked(
            authorized(),
            window(),
            Some(cursor(2)),
            limit(1),
            Vec::new()
        ),
        Err(DryerReplayError::Gap)
    );
    let page = DryerInputPage::checked(
        authorized(),
        window(),
        Some(cursor(3)),
        limit(1),
        Vec::new(),
    )
    .unwrap();
    assert_eq!(page.inputs(), &[]);
    assert_eq!(page.next(), cursor(3));
    assert!(!page.more());
}

#[test]
fn broken_sequences_and_duplicate_ids_fail_the_whole_page() {
    let first = row(1, 11, watts(7.0), None);
    let skipped = row(3, 12, watts(7.0), None);
    let duplicated = CommittedDryerInput {
        position: 2,
        ..first
    };
    for bad in [skipped, duplicated] {
        assert_eq!(
            DryerInputPage::checked(authorized(), window(), None, limit(2), vec![first, bad]),
            Err(DryerReplayError::Gap)
        );
    }
    assert_eq!(
        DryerInputPage::checked(
            authorized(),
            window(),
            None,
            limit(1),
            vec![first, row(2, 12, watts(7.0), None)]
        ),
        Err(DryerReplayError::Gap)
    );
}

#[test]
fn unsupported_cursor_or_record_versions_cannot_advance_replay() {
    let next_version = DryerInputCursor {
        version: 2,
        ..cursor(3)
    };
    assert_eq!(
        window().resume_after(authorized(), Some(next_version)),
        Err(DryerReplayError::CursorVersion(2))
    );
    let future = CommittedDryerInput {
        version: 2,
        ..row(2, 17, watts(5.0), None)
    };
    assert_eq!(
        DryerInputPage::checked(
            authorized(),
            window(),
            None,
            limit(2),
            vec![row(1, 15, watts(5.0), None), future]
        ),
        Err(DryerReplayError::InputVersion(2))
    );
}
