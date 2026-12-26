use std::num::NonZeroU32;

use prism3d_contracts::observations::{
    capture_v1::{
        Configuration, Device, Effective, Eligibility, Origin, Phase, Preset, Profile, Purpose,
        Required, Sampling, VERSION,
    },
    measurements_v1::{Capability, Series},
};
use uuid::Uuid;

fn nozzle() -> Series {
    Series {
        source: Uuid::from_u128(1).into(),
        generation: Uuid::from_u128(2).into(),
        device: Uuid::from_u128(3).into(),
        capability: Capability::Temperature,
        channel: Uuid::from_u128(4).into(),
    }
}

fn configured() -> Configuration {
    let series = nozzle();
    let device = Device::from(series);
    let profile = Uuid::from_u128(5).into();
    let mut config = Configuration::default();
    let cell = (Phase::Print, Purpose::History);
    let sparse = Sampling::IntervalSeconds(NonZeroU32::new(60).unwrap());
    config.workshop.insert(cell, sparse);
    config
        .workshop
        .insert((Phase::Idle, Purpose::Detector), Sampling::Full);
    config.profiles.insert(
        profile,
        Profile {
            name: "Thermals".into(),
            schedule: Preset::Diagnostics.schedule(),
        },
    );
    config.assignments.insert(device, profile);
    config
        .devices
        .entry(device)
        .or_default()
        .insert(cell, Sampling::OnChange);
    config
        .series
        .entry(series)
        .or_default()
        .insert(cell, Sampling::Off);
    config
}

#[test]
fn inheritance_is_per_state_purpose_generation_capability_and_channel() {
    assert_eq!(VERSION, 1);
    let mut config = configured();
    let series = nozzle();
    let profile = Uuid::from_u128(5).into();
    let cell = (Phase::Print, Purpose::History);
    let sparse = Sampling::IntervalSeconds(NonZeroU32::new(60).unwrap());
    let history = |s, phase| config.resolve(s, phase, Purpose::History);
    assert_eq!(
        history(series, Phase::Print),
        Effective {
            sampling: Sampling::Off,
            origin: Origin::Series
        }
    );
    for peer in [
        Series {
            capability: Capability::FanSpeed,
            ..series
        },
        Series {
            channel: Uuid::from_u128(6).into(),
            ..series
        },
    ] {
        assert_eq!(
            history(peer, Phase::Print),
            Effective {
                sampling: Sampling::OnChange,
                origin: Origin::Device
            }
        );
    }
    for replacement in [
        Series {
            generation: Uuid::from_u128(7).into(),
            ..series
        },
        Series {
            source: Uuid::from_u128(8).into(),
            ..series
        },
    ] {
        assert_eq!(
            history(replacement, Phase::Print),
            Effective {
                sampling: sparse,
                origin: Origin::Workshop
            }
        );
    }
    assert_eq!(
        history(series, Phase::Idle),
        Effective {
            sampling: Sampling::Full,
            origin: Origin::Profile(profile)
        }
    );
    assert_eq!(
        config.resolve(series, Phase::Idle, Purpose::Detector),
        Effective {
            sampling: Sampling::Full,
            origin: Origin::Workshop
        }
    );
    config.series.get_mut(&series).unwrap().remove(&cell);
    assert_eq!(
        config.resolve(series, cell.0, cell.1).origin,
        Origin::Device
    );
}

#[test]
fn monitoring_never_inherits_recording_and_archival_only_selects_archives() {
    let live = Preset::MonitoringOnly.schedule();
    let archive = Preset::FullArchival.schedule();
    assert_eq!(live.len(), 24);
    assert_eq!(archive.len(), 6);
    for state in [
        Phase::Idle,
        Phase::Preparation,
        Phase::Print,
        Phase::Pause,
        Phase::Fault,
        Phase::Cooldown,
    ] {
        for purpose in [
            Purpose::History,
            Purpose::PreEvent,
            Purpose::Detector,
            Purpose::Archive,
        ] {
            assert_eq!(live[&(state, purpose)], Sampling::Off);
        }
        assert_eq!(archive[&(state, Purpose::Archive)], Sampling::Full);
    }
}

#[test]
fn periodic_evidence_and_change_edges_are_not_interchangeable() {
    let ten = NonZeroU32::new(10).unwrap();
    let eleven = NonZeroU32::new(11).unwrap();
    let periodic = Required::IntervalSeconds(ten);
    assert_eq!(periodic.check(Sampling::Off), Eligibility::Disabled);
    assert_eq!(periodic.check(Sampling::Full), Eligibility::Sufficient);
    assert_eq!(
        periodic.check(Sampling::IntervalSeconds(ten)),
        Eligibility::Sufficient
    );
    assert_eq!(
        periodic.check(Sampling::IntervalSeconds(eleven)),
        Eligibility::TooCoarse
    );
    assert_eq!(periodic.check(Sampling::OnChange), Eligibility::TooCoarse);
    assert_eq!(
        Required::EveryChange.check(Sampling::OnChange),
        Eligibility::Sufficient
    );
    assert_eq!(
        Required::EveryChange.check(Sampling::IntervalSeconds(ten)),
        Eligibility::TooCoarse
    );
    assert_eq!(
        Required::EveryReading.check(Sampling::OnChange),
        Eligibility::TooCoarse
    );
}
