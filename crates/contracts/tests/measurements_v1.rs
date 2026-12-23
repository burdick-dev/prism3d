use std::{
    future::Future,
    num::{NonZeroU32, NonZeroU64},
    pin::Pin,
};

use chrono::{DateTime, Utc};
use prism3d_contracts::observations::measurements_v1::{
    BindingScope, Capability, ChannelId, CommittedInput, CoverageGap, Cursor, DeviceId, Finite,
    GapReason, HistoryGrant, HistoryPoint, HistoryReader, HistorySlice, Latest, MeasurementWriter,
    Observation, ObservationId, ProducerGrant, Quality, ReadError, ReadPurpose, Reading,
    ReplayError, ReplayPage, ReplayReader, ReplayWindow, Resource, ResourceOwner, Series,
    SourceGeneration, SourceId, Summary, TimeRange, Unit, VERSION, WriteError, WriteOutcome,
    bind_producer, bind_reader,
};
use uuid::Uuid;

fn id<T: From<Uuid>>(number: u128) -> T {
    Uuid::from_u128(number).into()
}

fn at(second: i64) -> DateTime<Utc> {
    DateTime::from_timestamp_secs(second).unwrap()
}

fn scope() -> BindingScope {
    BindingScope {
        resource: Resource::Place(id(1)),
        revision: id(2),
        series: Series {
            source: id(3),
            generation: id(4),
            device: id(5),
            capability: Capability::Power,
            channel: id(6),
        },
        from: at(10),
        until: Some(at(30)),
    }
}

fn window() -> ReplayWindow {
    ReplayWindow {
        scope: scope(),
        history: id(7),
        timeline: id(8),
        floor: 0,
        tail: 2,
    }
}

fn cursor(position: u64) -> Cursor {
    Cursor {
        version: 1,
        scope: scope(),
        history: id(7),
        timeline: id(8),
        position,
    }
}

fn limit(count: u32) -> NonZeroU32 {
    NonZeroU32::new(count).unwrap()
}

fn row(position: u64, second: i64, reading: Reading) -> CommittedInput {
    CommittedInput {
        position,
        version: 1,
        observation: Observation {
            series: scope().series,
            id: id(10 + u128::from(position)),
            observed_at: at(second),
            reading,
        },
    }
}

fn watts(value: f64) -> Reading {
    Reading::Available {
        value: Finite::new(value).unwrap(),
        target: None,
        quality: Quality::Measured,
    }
}

type Reply<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

#[test]
fn external_client_pins_v1_port_signatures() {
    type Write = for<'a> fn(
        &'a dyn MeasurementWriter,
        &'a ProducerGrant,
        Observation,
    ) -> Reply<'a, WriteOutcome, WriteError>;
    type LatestRead =
        for<'a> fn(&'a dyn HistoryReader, &'a HistoryGrant) -> Reply<'a, Latest, ReadError>;
    type RangeRead = for<'a> fn(
        &'a dyn HistoryReader,
        &'a HistoryGrant,
        TimeRange,
        NonZeroU32,
    ) -> Reply<'a, HistorySlice, ReadError>;
    type CatchUp = for<'a> fn(
        &'a dyn ReplayReader,
        &'a HistoryGrant,
        Option<Cursor>,
        NonZeroU32,
    ) -> Reply<'a, ReplayPage, ReplayError>;
    let _: Write = |writer, grant, observation| writer.submit(grant, observation);
    let _: LatestRead = |reader, grant| reader.latest(grant);
    let _: RangeRead = |reader, grant, range, budget| reader.range(grant, range, budget);
    let _: CatchUp = |reader, grant, after, limit| reader.catch_up(grant, after, limit);
    assert_eq!(VERSION, 1_u16);
}

#[test]
fn external_client_pins_v1_measurement_shape_and_units() {
    let CommittedInput {
        position,
        version,
        observation,
    } = row(1, 20, watts(0.0));
    let Observation {
        series,
        id,
        observed_at,
        reading,
    } = observation;
    let Series {
        source,
        generation,
        device,
        capability,
        channel,
    } = series;
    let _: (u64, u16, ObservationId, DateTime<Utc>) = (position, version, id, observed_at);
    let _: (SourceId, SourceGeneration, DeviceId, ChannelId) =
        (source, generation, device, channel);
    let unit = match capability {
        Capability::Temperature => Unit::Celsius,
        Capability::RelativeHumidity | Capability::FanSpeed => Unit::Percent,
        Capability::Power => Unit::Watts,
        Capability::Energy => Unit::KilowattHours,
    };
    assert_eq!(capability.unit(), unit);
    let is_watts = match unit {
        Unit::Celsius | Unit::Percent | Unit::KilowattHours => false,
        Unit::Watts => true,
    };
    assert!(is_watts);
    let evidence = match reading {
        Reading::Available {
            value,
            target,
            quality,
        } => Some((value.get(), target, quality)),
        Reading::Unavailable => None,
    };
    assert_eq!(evidence, Some((0.0, None::<Finite>, Quality::Measured)));
    for (capability, unit) in [
        (Capability::Temperature, Unit::Celsius),
        (Capability::RelativeHumidity, Unit::Percent),
        (Capability::FanSpeed, Unit::Percent),
        (Capability::Energy, Unit::KilowattHours),
    ] {
        assert_eq!(capability.unit(), unit);
    }
}

#[test]
fn external_client_pins_history_shape_without_synthesizing_values() {
    let Latest { as_of, observation } = Latest {
        as_of: at(21),
        observation: None,
    };
    assert_eq!((as_of, observation), (at(21), None::<Observation>));
    let over = TimeRange::new(at(10), at(30)).unwrap();
    let HistorySlice {
        points,
        gaps,
        summary,
    } = HistorySlice {
        points: vec![HistoryPoint::Sample(
            row(1, 20, Reading::Unavailable).observation,
        )],
        gaps: vec![CoverageGap {
            over,
            reason: GapReason::Outage,
        }],
        summary: None,
    };
    let point = match points[0] {
        HistoryPoint::Sample(sample) => Some(sample.reading),
        HistoryPoint::Mean {
            over,
            value,
            last_target,
        } => {
            let _: (TimeRange, Finite, Option<Finite>) = (over, value, last_target);
            None
        }
    };
    let CoverageGap { over: gap, reason } = gaps[0];
    let summary = summary.map(
        |Summary {
             count,
             mean,
             min,
             max,
         }| {
            let _: NonZeroU64 = count;
            (count, mean.get(), min.get(), max.get())
        },
    );
    assert_eq!(point, Some(Reading::Unavailable));
    assert_eq!((gap, reason, summary), (over, GapReason::Outage, None));
}

#[test]
fn only_the_assigned_producer_can_submit_to_the_exact_series() {
    let series = scope().series;
    let (grant, access) = bind_producer(series);
    let (other, _) = bind_producer(series);
    assert_eq!(access.authorize(&grant, series), Ok(()));
    assert_eq!(access.authorize(&other, series), Err(WriteError::Forbidden));
    for wrong in [
        Series {
            source: id(90),
            ..series
        },
        Series {
            generation: id(90),
            ..series
        },
        Series {
            device: id(90),
            ..series
        },
        Series {
            capability: Capability::Energy,
            ..series
        },
        Series {
            channel: id(90),
            ..series
        },
    ] {
        assert_eq!(access.authorize(&grant, wrong), Err(WriteError::Forbidden));
    }
}

#[test]
fn a_registered_issuer_cannot_delegate_another_owners_resource_or_a_different_operation() {
    let (filament, access) = bind_reader(ResourceOwner::Filament);
    let (other, _) = bind_reader(ResourceOwner::Filament);
    let grant = filament.issue(scope(), ReadPurpose::History).unwrap();
    assert_eq!(access.authorize(&grant, ReadPurpose::History), Ok(scope()));
    assert_eq!(
        access.authorize(&grant, ReadPurpose::Recovery),
        Err(ReadError::Forbidden)
    );
    let foreign = other.issue(scope(), ReadPurpose::History).unwrap();
    assert_eq!(
        access.authorize(&foreign, ReadPurpose::History),
        Err(ReadError::Forbidden)
    );
    let machine = BindingScope {
        resource: Resource::Machine(id(1)),
        ..scope()
    };
    assert_eq!(
        filament.issue(machine, ReadPurpose::History).err(),
        Some(ReadError::Forbidden)
    );
    let (machines, access) = bind_reader(ResourceOwner::Machines);
    let grant = machines.issue(machine, ReadPurpose::History).unwrap();
    assert_eq!(access.authorize(&grant, ReadPurpose::History), Ok(machine));
    assert_eq!(
        machines.issue(scope(), ReadPurpose::History).err(),
        Some(ReadError::Forbidden)
    );
}

#[test]
fn range_grants_include_the_start_and_exclude_the_end_without_rounding() {
    let scope = scope();
    assert_eq!(TimeRange::new(at(10), at(10)), None);
    assert!(!scope.contains(at(9)));
    assert!(scope.contains(at(10)));
    assert!(scope.contains(at(29)));
    assert!(!scope.contains(at(30)));
    assert!(scope.covers(TimeRange::new(at(10), at(30)).unwrap()));
    assert!(!scope.covers(TimeRange::new(at(9), at(30)).unwrap()));
    assert!(!scope.covers(TimeRange::new(at(10), at(31)).unwrap()));
    let open = BindingScope {
        until: None,
        ..scope
    };
    assert!(open.covers(TimeRange::new(at(30), at(31)).unwrap()));
}

#[test]
fn a_narrow_history_grant_refuses_a_range_that_would_include_predecessor_data() {
    let narrow = BindingScope {
        from: at(20),
        ..scope()
    };
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let grant = issuer.issue(narrow, ReadPurpose::History).unwrap();
    assert_eq!(
        access.authorize_range(&grant, TimeRange::new(at(20), at(30)).unwrap()),
        Ok(narrow)
    );
    assert_eq!(
        access.authorize_range(&grant, TimeRange::new(at(19), at(30)).unwrap()),
        Err(ReadError::Forbidden)
    );
    let recovery = issuer.issue(narrow, ReadPurpose::Recovery).unwrap();
    assert_eq!(
        access.authorize_range(&recovery, TimeRange::new(at(20), at(30)).unwrap()),
        Err(ReadError::Forbidden)
    );
}

#[test]
fn a_nonfinite_value_cannot_enter_an_observation_or_summary() {
    for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(Finite::new(invalid), None);
    }
}

#[test]
fn retry_requires_the_exact_evidence_including_time_quality_and_target() {
    let reading = Reading::Available {
        value: Finite::new(20.0).unwrap(),
        target: Finite::new(22.0),
        quality: Quality::Measured,
    };
    let first = row(1, 20, reading).observation;
    assert_eq!(first.check_retry(first), Ok(WriteOutcome::Duplicate));
    for changed in [
        row(1, 21, reading).observation,
        row(1, 20, watts(20.0)).observation,
        row(1, 20, Reading::Unavailable).observation,
        row(
            1,
            20,
            Reading::Available {
                value: Finite::new(20.0).unwrap(),
                target: Finite::new(22.0),
                quality: Quality::Estimated,
            },
        )
        .observation,
    ] {
        assert_eq!(changed.check_retry(first), Err(WriteError::Conflict));
    }
}

#[test]
fn catch_up_delivers_late_inputs_by_commit_position_with_outage_distinct_from_zero() {
    let outage = row(1, 25, Reading::Unavailable);
    let observed_zero = row(2, 24, watts(0.0));
    let first = ReplayPage::checked(scope(), window(), None, limit(8), vec![outage]).unwrap();
    assert_eq!(first.inputs(), &[outage]);
    assert_eq!(first.next(), cursor(1));
    assert!(first.more());
    let next = ReplayPage::checked(
        scope(),
        window(),
        Some(first.next()),
        limit(1),
        vec![observed_zero],
    )
    .unwrap();
    assert_eq!(next.inputs(), &[observed_zero]);
    assert_eq!(next.next(), cursor(2));
    assert!(!next.more());
}

#[test]
fn an_empty_page_is_healthy_only_at_the_tail_and_does_not_move_the_cursor() {
    let empty = ReplayPage::checked(scope(), window(), Some(cursor(2)), limit(1), vec![]).unwrap();
    assert_eq!(empty.inputs(), &[]);
    assert_eq!(empty.next(), cursor(2));
    assert!(!empty.more());
    assert_eq!(
        ReplayPage::checked(scope(), window(), None, limit(1), vec![]),
        Err(ReplayError::Gap)
    );
}

#[test]
fn a_later_narrow_rebind_never_reads_or_resumes_predecessor_evidence() {
    let narrow = BindingScope {
        revision: id(99),
        from: at(20),
        ..scope()
    };
    let new = ReplayWindow {
        scope: narrow,
        ..window()
    };
    assert_eq!(
        ReplayPage::checked(
            narrow,
            window(),
            None,
            limit(1),
            vec![row(1, 19, watts(2.0))]
        ),
        Err(ReplayError::WrongScope)
    );
    assert_eq!(
        new.resume_after(Some(cursor(1))),
        Err(ReplayError::WrongScope)
    );
    // Even keeping the revision cannot turn a wider checkpoint into a narrow one.
    let same_revision = ReplayWindow {
        scope: BindingScope {
            revision: scope().revision,
            ..narrow
        },
        ..new
    };
    assert_eq!(
        same_revision.resume_after(Some(cursor(1))),
        Err(ReplayError::WrongScope)
    );
    for predecessor in [row(1, 19, watts(0.0)), row(1, 30, Reading::Unavailable)] {
        assert_eq!(
            ReplayPage::checked(narrow, new, None, limit(1), vec![predecessor]),
            Err(ReplayError::WrongScope)
        );
    }
    let new_first = row(1, 20, watts(3.0));
    let page = ReplayPage::checked(narrow, new, None, limit(1), vec![new_first]).unwrap();
    assert_eq!(
        page.next(),
        Cursor {
            scope: narrow,
            ..cursor(1)
        }
    );
    assert_eq!(page.inputs(), &[new_first]);
}

#[test]
fn unsupported_inputs_and_checkpoints_fail_before_a_page_can_advance() {
    let bad_checkpoint = Cursor {
        version: 2,
        ..cursor(1)
    };
    let bad_input = CommittedInput {
        version: 2,
        ..row(2, 21, Reading::Unavailable)
    };
    assert_eq!(
        window().resume_after(Some(bad_checkpoint)),
        Err(ReplayError::CursorVersion(2))
    );
    assert_eq!(
        ReplayPage::checked(
            scope(),
            window(),
            None,
            limit(2),
            vec![row(1, 20, watts(2.0)), bad_input]
        ),
        Err(ReplayError::InputVersion(2))
    );
}

#[test]
fn replay_distinguishes_expiry_ahead_and_divergent_restore_even_at_the_same_tail() {
    let pruned = ReplayWindow {
        floor: 1,
        ..window()
    };
    assert_eq!(pruned.resume_after(None), Err(ReplayError::Expired));
    assert_eq!(pruned.resume_after(Some(cursor(1))), Ok(1));
    assert_eq!(
        pruned.resume_after(Some(cursor(3))),
        Err(ReplayError::Ahead)
    );
    for foreign in [
        ReplayWindow {
            history: id(99),
            ..pruned
        },
        ReplayWindow {
            timeline: id(99),
            ..pruned
        },
    ] {
        assert_eq!(
            foreign.resume_after(Some(cursor(2))),
            Err(ReplayError::DifferentHistory)
        );
    }
    assert_eq!(
        ReplayWindow {
            floor: 3,
            ..window()
        }
        .resume_after(None),
        Err(ReplayError::Gap)
    );
}

#[test]
fn duplicate_identities_nonconsecutive_positions_and_oversized_pages_do_not_advance() {
    let first = row(1, 20, watts(2.0));
    let second = row(2, 21, watts(3.0));
    let duplicate = CommittedInput {
        position: 2,
        ..first
    };
    assert_eq!(
        ReplayPage::checked(scope(), window(), None, limit(2), vec![first, duplicate]),
        Err(ReplayError::Gap)
    );
    assert_eq!(
        ReplayPage::checked(scope(), window(), None, limit(2), vec![second]),
        Err(ReplayError::Gap)
    );
    assert_eq!(
        ReplayPage::checked(scope(), window(), None, limit(1), vec![first, second]),
        Err(ReplayError::Gap)
    );
    let wrong_series = CommittedInput {
        observation: Observation {
            series: Series {
                channel: id(98),
                ..scope().series
            },
            ..first.observation
        },
        ..first
    };
    assert_eq!(
        ReplayPage::checked(scope(), window(), None, limit(1), vec![wrong_series]),
        Err(ReplayError::WrongScope)
    );
}
