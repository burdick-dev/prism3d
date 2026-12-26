use std::{future::Future, num::NonZeroU32, pin::Pin, sync::Arc};

use chrono::{DateTime, Utc};
use prism3d_contracts::{
    host::identity_v1::{
        Action, Admission, AdmissionTarget, Caller, CallerAudience, Identity, IdentityError,
        bind_caller_audience,
    },
    observations::{
        capture_v1::{
            Consumer, Eligibility, Origin, Phase, PolicyError, Preset, Profile, Purpose, Required,
            Requirement, RuleImpact, Sampling, Schedule,
        },
        measurements_v1::{
            BindingScope, Capability, Finite, Observation, ProducerGrant, Quality, Reading,
            Resource, Series, WriteError, bind_producer,
        },
    },
};
use prism3d_observations::capture::{Capture, Selection};
use uuid::Uuid;

fn id<T: From<Uuid>>(n: u128) -> T {
    Uuid::from_u128(n).into()
}

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(seconds, 0).unwrap()
}

fn meter(n: u128) -> Series {
    Series {
        source: id(1),
        generation: id(2),
        device: id(n),
        capability: Capability::Power,
        channel: id(3),
    }
}

fn machine(n: u128) -> Consumer {
    Consumer {
        scope: BindingScope {
            resource: Resource::Machine(id(n)),
            revision: id(4),
            series: meter(n),
            from: at(0),
            until: None,
        },
        requirements: Vec::new(),
    }
}

struct Host(CallerAudience);

enum Session {
    Admin,
    Member,
    Offline,
}

type Decision<'a> = Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>>;

impl Identity for Host {
    fn admit<'a>(&'a self, _: &'a Caller, _: AdmissionTarget) -> Decision<'a> {
        Box::pin(async { Ok(Admission::Guest) })
    }

    fn authorize<'a>(&'a self, caller: &'a Caller, action: Action) -> Decision<'a> {
        Box::pin(async move {
            match self.0.evidence::<Session>(caller)? {
                Session::Admin if action == Action::Administer => Ok(Admission::Profile(id(7))),
                Session::Member | Session::Admin => Err(IdentityError::Forbidden),
                Session::Offline => Err(IdentityError::Unavailable),
            }
        })
    }
}

fn fixture() -> (Capture, Caller) {
    let (issuer, audience) = bind_caller_audience();
    (
        Capture::new(Arc::new(Host(audience)), 2.try_into().unwrap()),
        issuer.issue(Session::Admin),
    )
}

#[tokio::test]
async fn only_current_admin_can_inspect_preview_or_replace_even_after_a_successful_preview() {
    let (issuer, audience) = bind_caller_audience();
    let mut owner = Capture::new(Arc::new(Host(audience)), 2.try_into().unwrap());
    let admin = issuer.issue(Session::Admin);
    let saved = owner.settings(&admin).await.unwrap();
    let mut edit = saved.clone();
    edit.configuration.workshop = Preset::Diagnostics.schedule();
    assert_eq!(owner.preview(&admin, &edit).await.unwrap(), vec![]);
    let (_, other) = fixture();
    for (caller, refusal) in [
        (issuer.issue(Session::Member), IdentityError::Forbidden),
        (issuer.issue(Session::Offline), IdentityError::Unavailable),
        (other, IdentityError::NotAdmitted),
    ] {
        let error = PolicyError::Access(refusal);
        assert_eq!(owner.settings(&caller).await, Err(error));
        assert_eq!(owner.preview(&caller, &edit).await, Err(error));
        assert_eq!(owner.apply(&caller, edit.clone(), at(1)).await, Err(error));
    }
    assert_eq!(owner.settings(&admin).await.unwrap(), saved);
    let revision = owner.apply(&admin, edit.clone(), at(1)).await.unwrap();
    assert_ne!(revision, saved.revision);
    assert_eq!(
        owner.apply(&admin, saved, at(2)).await,
        Err(PolicyError::Conflict)
    );
    assert_eq!(
        owner.settings(&admin).await.unwrap().configuration,
        edit.configuration
    );
}

#[tokio::test]
async fn malformed_bulk_edits_cannot_partially_change_the_workshop() {
    let (mut owner, admin) = fixture();
    let saved = owner.settings(&admin).await.unwrap();
    let mut edit = saved.clone();
    edit.configuration.workshop = Preset::FullArchival.schedule();
    edit.configuration
        .assignments
        .insert(meter(1).into(), id(5));
    assert_eq!(
        owner.apply(&admin, edit.clone(), at(1)).await,
        Err(PolicyError::MissingProfile)
    );
    edit.configuration.profiles.insert(
        id(5),
        Profile {
            name: " \t ".into(),
            schedule: Schedule::new(),
        },
    );
    assert_eq!(
        owner.preview(&admin, &edit).await,
        Err(PolicyError::InvalidName)
    );
    assert_eq!(
        owner.apply(&admin, edit, at(1)).await,
        Err(PolicyError::InvalidName)
    );
    assert_eq!(owner.settings(&admin).await.unwrap(), saved);
}

#[tokio::test]
async fn editing_a_fleet_profile_affects_nineteen_and_unassigning_keeps_overrides() {
    let (mut owner, admin) = fixture();
    let fleet: Vec<_> = (1..=20)
        .map(|n| {
            owner
                .register(meter(n), vec![machine(n)], Phase::Print, at(0))
                .unwrap()
        })
        .collect();
    let mut edit = owner.settings(&admin).await.unwrap();
    let cell = (Phase::Print, Purpose::Archive);
    let template = Profile {
        name: "Fleet".into(),
        schedule: Schedule::from([(cell, Sampling::Off)]),
    };
    edit.configuration.profiles.insert(id(10), template);
    for n in 1..=20 {
        edit.configuration
            .assignments
            .insert(meter(n).into(), id(10));
    }
    edit.configuration
        .devices
        .insert(meter(1).into(), Schedule::from([(cell, Sampling::Off)]));
    edit.configuration.workshop.insert(cell, Sampling::OnChange);
    owner.apply(&admin, edit, at(1)).await.unwrap();

    let mut edit = owner.settings(&admin).await.unwrap();
    edit.configuration
        .profiles
        .get_mut(&id(10))
        .unwrap()
        .schedule
        .insert(cell, Sampling::Full);
    let preview = owner.preview(&admin, &edit).await.unwrap();
    assert_eq!(preview.len(), 19);
    for n in 2..=20 {
        let change = preview
            .iter()
            .find(|impact| impact.series == meter(n))
            .unwrap();
        assert_eq!(change.bindings, [machine(n).scope]);
        assert_eq!(change.changes.len(), 1);
        assert_eq!(change.changes[0].before.sampling, Sampling::Off);
        assert_eq!(change.changes[0].after.sampling, Sampling::Full);
    }
    assert_eq!(
        owner.select(&fleet[1], input(2, 2)).unwrap(),
        Selection::new()
    );
    owner.apply(&admin, edit, at(3)).await.unwrap();
    for (n, grant) in (1..=20).zip(&fleet) {
        let selection = owner.select(grant, input(n, 4)).unwrap();
        assert_eq!(selection.contains(&Purpose::Archive), n != 1);
    }
    let mut edit = owner.settings(&admin).await.unwrap();
    edit.configuration.assignments.clear();
    owner.apply(&admin, edit, at(5)).await.unwrap();
    let saved = owner.settings(&admin).await.unwrap().configuration;
    assert_eq!(
        saved.resolve(meter(1), cell.0, cell.1).origin,
        Origin::Device
    );
    assert_eq!(
        saved.resolve(meter(2), cell.0, cell.1).origin,
        Origin::Workshop
    );
    assert_eq!(
        owner.select(&fleet[0], input(1, 6)).unwrap(),
        Selection::new()
    );
    assert_eq!(
        owner.select(&fleet[1], input(2, 6)).unwrap(),
        Selection::from([Purpose::Archive])
    );
    assert_eq!(
        owner.select(&fleet[1], input(2, 7)).unwrap(),
        Selection::new()
    );
}

#[tokio::test]
async fn shared_meter_preview_identifies_only_the_rules_at_risk_and_expires_on_rebinding() {
    let (mut owner, admin) = fixture();
    let mut dryer = machine(1);
    dryer.scope.resource = Resource::Place(id(5));
    dryer.requirements.push(Requirement {
        rule: id(7),
        detail: Required::EveryReading,
    });
    let cell = (Phase::Fault, Purpose::Detector);
    let bindings = vec![machine(1), dryer.clone()];
    owner
        .register(meter(1), bindings.clone(), Phase::Idle, at(0))
        .unwrap();
    let mut edit = owner.settings(&admin).await.unwrap();
    edit.configuration.workshop.insert(cell, Sampling::Full);
    owner.apply(&admin, edit, at(1)).await.unwrap();
    let mut edit = owner.settings(&admin).await.unwrap();
    for (mode, after) in [
        (Sampling::Off, Eligibility::Disabled),
        (Sampling::OnChange, Eligibility::TooCoarse),
    ] {
        edit.configuration.workshop.insert(cell, mode);
        let impact = owner.preview(&admin, &edit).await.unwrap();
        assert_eq!(impact[0].bindings, [machine(1).scope, dryer.scope]);
        assert_eq!(
            impact[0].changes[0].rules,
            [RuleImpact {
                binding: dryer.scope,
                rule: id(7),
                before: Eligibility::Sufficient,
                after,
            }]
        );
    }
    dryer.scope.revision = id(8);
    owner
        .register(meter(1), vec![dryer], Phase::Idle, at(2))
        .unwrap();
    assert_eq!(
        owner.preview(&admin, &edit).await,
        Err(PolicyError::Conflict)
    );
    assert_eq!(
        owner.apply(&admin, edit, at(3)).await,
        Err(PolicyError::Conflict)
    );
}

fn input(n: u128, seconds: i64) -> Observation {
    Observation {
        series: meter(n),
        id: id(u128::try_from(seconds).unwrap()),
        observed_at: at(seconds),
        reading: Reading::Available {
            value: Finite::new(0.0).unwrap(),
            target: None,
            quality: Quality::Measured,
        },
    }
}

async fn running(schedule: Schedule) -> (Capture, Caller, ProducerGrant) {
    let (mut owner, admin) = fixture();
    let mut edit = owner.settings(&admin).await.unwrap();
    edit.configuration.workshop = schedule;
    owner.apply(&admin, edit, at(0)).await.unwrap();
    let grant = owner
        .register(meter(1), vec![machine(1)], Phase::Idle, at(0))
        .unwrap();
    (owner, admin, grant)
}

#[tokio::test]
async fn sparse_idle_capture_preserves_outage_and_recovery_without_suppressing_detector_inputs() {
    let interval = Sampling::IntervalSeconds(NonZeroU32::new(60).unwrap());
    let (mut owner, _, grant) = running(Schedule::from([
        ((Phase::Idle, Purpose::History), interval),
        ((Phase::Idle, Purpose::Detector), Sampling::Full),
    ]))
    .await;
    let both = Selection::from([Purpose::History, Purpose::Detector]);
    let detector = Selection::from([Purpose::Detector]);
    assert_eq!(owner.select(&grant, input(1, 1)).unwrap(), both);
    assert_eq!(owner.select(&grant, input(1, 60)).unwrap(), detector);
    assert_eq!(owner.select(&grant, input(1, 61)).unwrap(), both);
    let outage = Observation {
        reading: Reading::Unavailable,
        ..input(1, 62)
    };
    assert_eq!(owner.select(&grant, outage).unwrap(), both);
    assert_eq!(owner.select(&grant, input(1, 63)).unwrap(), both);
    assert_eq!(owner.select(&grant, input(1, 64)).unwrap(), detector);
}

#[tokio::test]
async fn late_changes_cannot_replace_a_newer_baseline_even_after_an_unchanged_reading() {
    let (mut owner, _, grant) = running(Schedule::from([(
        (Phase::Idle, Purpose::History),
        Sampling::OnChange,
    )]))
    .await;
    let history = Selection::from([Purpose::History]);
    let changed = |t| Observation {
        reading: Reading::Available {
            value: Finite::new(4.0).unwrap(),
            target: None,
            quality: Quality::Measured,
        },
        ..input(1, t)
    };
    assert_eq!(owner.select(&grant, input(1, 90)).unwrap(), history);
    assert_eq!(
        owner.select(&grant, input(1, 100)).unwrap(),
        Selection::new()
    );
    assert_eq!(owner.select(&grant, changed(99)).unwrap(), history);
    assert_eq!(owner.select(&grant, changed(101)).unwrap(), history);
}

#[tokio::test]
async fn delayed_batches_preserve_both_availability_edges_without_rewinding_the_timer() {
    let interval = Sampling::IntervalSeconds(NonZeroU32::new(60).unwrap());
    let outage = |t| Observation {
        reading: Reading::Unavailable,
        ..input(1, t)
    };
    for (first, second, third) in [
        (input(1, 100), outage(90), input(1, 91)),
        (outage(100), input(1, 90), outage(91)),
    ] {
        let (mut owner, _, grant) = running(Schedule::from([
            ((Phase::Idle, Purpose::History), interval),
            ((Phase::Idle, Purpose::Detector), Sampling::OnChange),
        ]))
        .await;
        for sample in [first, second, third] {
            assert_eq!(
                owner.select(&grant, sample).unwrap(),
                Selection::from([Purpose::History, Purpose::Detector])
            );
        }
        let repeated = Observation {
            reading: first.reading,
            ..input(1, 159)
        };
        assert_eq!(owner.select(&grant, repeated).unwrap(), Selection::new());
        let due = Observation {
            reading: first.reading,
            ..input(1, 160)
        };
        assert_eq!(
            owner.select(&grant, due).unwrap(),
            Selection::from([Purpose::History])
        );
    }
}

fn change_consumer(from: i64) -> Consumer {
    let mut consumer = machine(1);
    consumer.scope.from = at(from);
    consumer.scope.revision = id(u128::try_from(from).unwrap());
    consumer.requirements.push(Requirement {
        rule: id(5),
        detail: Required::EveryChange,
    });
    consumer
}

#[tokio::test]
async fn a_late_outage_after_a_suppressed_recovery_breaks_continuity_and_keeps_the_next_edge() {
    let (mut owner, _, _) = running(Schedule::from([(
        (Phase::Idle, Purpose::Detector),
        Sampling::OnChange,
    )]))
    .await;
    let grant = owner
        .register(meter(1), vec![change_consumer(0)], Phase::Idle, at(0))
        .unwrap();
    let detector = Selection::from([Purpose::Detector]);
    assert_eq!(owner.select(&grant, input(1, 1)).unwrap(), detector);
    assert_eq!(
        owner.select(&grant, input(1, 100)).unwrap(),
        Selection::new()
    );
    let down = Observation {
        reading: Reading::Unavailable,
        ..input(1, 90)
    };
    assert_eq!(owner.select(&grant, down).unwrap(), detector);
    assert!(owner.rule_inputs(meter(1)).unwrap()[0].interrupted);
    assert_eq!(owner.select(&grant, input(1, 101)).unwrap(), detector);
    assert_eq!(
        owner.select(&grant, input(1, 102)).unwrap(),
        Selection::new()
    );
}

#[tokio::test]
async fn a_loss_before_a_second_binding_started_only_interrupts_the_first() {
    let (mut owner, _, _) = running(Schedule::from([(
        (Phase::Idle, Purpose::Detector),
        Sampling::OnChange,
    )]))
    .await;
    let mut second = change_consumer(10);
    second.scope.resource = Resource::Place(id(8));
    let grant = owner
        .register(
            meter(1),
            vec![change_consumer(0), second],
            Phase::Idle,
            at(10),
        )
        .unwrap();
    assert_eq!(owner.select(&grant, input(1, 9)).unwrap(), Selection::new());
    assert_eq!(
        owner.select(&grant, input(1, 11)).unwrap(),
        Selection::from([Purpose::Detector])
    );
    assert_eq!(
        owner.select(&grant, input(1, 12)).unwrap(),
        Selection::new()
    );
    let rules = owner.rule_inputs(meter(1)).unwrap();
    assert!(rules[0].interrupted);
    assert!(!rules[1].interrupted);
}

#[tokio::test]
async fn a_late_sample_does_not_hide_recovery_after_a_newer_outage() {
    let interval = Sampling::IntervalSeconds(NonZeroU32::new(60).unwrap());
    let (mut owner, _, grant) = running(Schedule::from([(
        (Phase::Idle, Purpose::History),
        interval,
    )]))
    .await;
    let history = Selection::from([Purpose::History]);
    let down = Observation {
        reading: Reading::Unavailable,
        ..input(1, 100)
    };
    assert_eq!(owner.select(&grant, down).unwrap(), history);
    assert_eq!(owner.select(&grant, input(1, 99)).unwrap(), history);
    assert_eq!(owner.select(&grant, input(1, 101)).unwrap(), history);
    assert_eq!(
        owner.select(&grant, input(1, 160)).unwrap(),
        Selection::new()
    );
    assert_eq!(owner.select(&grant, input(1, 161)).unwrap(), history);
}

#[tokio::test]
async fn on_change_includes_target_quality_and_explicit_unavailability() {
    let (mut owner, admin, grant) = running(Schedule::from([(
        (Phase::Idle, Purpose::History),
        Sampling::OnChange,
    )]))
    .await;
    let history = Selection::from([Purpose::History]);
    assert_eq!(owner.select(&grant, input(1, 1)).unwrap(), history);
    let mut edit = owner.settings(&admin).await.unwrap();
    edit.configuration
        .workshop
        .insert((Phase::Fault, Purpose::Archive), Sampling::Full);
    owner.apply(&admin, edit, at(2)).await.unwrap();
    assert_eq!(owner.select(&grant, input(1, 3)).unwrap(), Selection::new());
    for (seconds, quality) in [(4, Quality::Measured), (5, Quality::Estimated)] {
        let reading = Reading::Available {
            value: Finite::new(0.0).unwrap(),
            target: Finite::new(15.0),
            quality,
        };
        assert_eq!(
            owner
                .select(
                    &grant,
                    Observation {
                        reading,
                        ..input(1, seconds)
                    }
                )
                .unwrap(),
            history
        );
    }
    let outage = Observation {
        reading: Reading::Unavailable,
        ..input(1, 6)
    };
    assert_eq!(owner.select(&grant, outage).unwrap(), history);
    assert_eq!(owner.select(&grant, input(1, 7)).unwrap(), history);
}

#[tokio::test]
async fn disabling_only_the_buffer_retains_a_bounded_prefix_and_never_backfills() {
    let cell = (Phase::Idle, Purpose::PreEvent);
    let (mut owner, admin, grant) = running(Schedule::from([
        (cell, Sampling::Full),
        ((Phase::Idle, Purpose::Detector), Sampling::Full),
    ]))
    .await;
    for t in 1..=3 {
        assert_eq!(
            owner.select(&grant, input(1, t)).unwrap(),
            Selection::from([Purpose::PreEvent, Purpose::Detector])
        );
    }
    let buffered = |owner: &Capture| {
        owner
            .buffered(meter(1))
            .unwrap()
            .copied()
            .collect::<Vec<_>>()
    };
    assert_eq!(buffered(&owner), [input(1, 2), input(1, 3)]);
    let mut edit = owner.settings(&admin).await.unwrap();
    edit.configuration.workshop.insert(cell, Sampling::Off);
    owner.apply(&admin, edit, at(4)).await.unwrap();
    assert_eq!(
        owner.select(&grant, input(1, 5)).unwrap(),
        Selection::from([Purpose::Detector])
    );
    let mut edit = owner.settings(&admin).await.unwrap();
    edit.configuration.workshop.insert(cell, Sampling::Full);
    owner.apply(&admin, edit, at(7)).await.unwrap();
    assert_eq!(
        owner.select(&grant, input(1, 6)).unwrap(),
        Selection::from([Purpose::Detector])
    );
    assert_eq!(buffered(&owner), [input(1, 2), input(1, 3)]);
    assert_eq!(owner.interrupted(meter(1), Purpose::Detector), Some(false));
    assert_eq!(owner.interrupted(meter(1), Purpose::PreEvent), Some(true));
    assert_eq!(owner.interrupted(meter(1), Purpose::History), Some(true));
    assert!(
        owner
            .select(&grant, input(1, 7))
            .unwrap()
            .contains(&Purpose::PreEvent)
    );
    assert_eq!(buffered(&owner), [input(1, 3), input(1, 7)]);
}

#[tokio::test]
async fn a_pause_without_a_reading_still_interrupts_an_archive() {
    let mut schedule = Preset::FullArchival.schedule();
    schedule.insert((Phase::Pause, Purpose::Archive), Sampling::Off);
    schedule.insert((Phase::Fault, Purpose::Detector), Sampling::Full);
    let (mut owner, admin, grant) = running(schedule).await;
    for (t, phase) in [(1, Phase::Preparation), (2, Phase::Print)] {
        owner.transition(&grant, meter(1), phase, at(t)).unwrap();
        assert_eq!(
            owner.select(&grant, input(1, t)).unwrap(),
            Selection::from([Purpose::Archive])
        );
    }
    assert_eq!(owner.interrupted(meter(1), Purpose::Archive), Some(false));
    owner
        .transition(&grant, meter(1), Phase::Pause, at(3))
        .unwrap();
    owner
        .transition(&grant, meter(1), Phase::Fault, at(4))
        .unwrap();
    assert_eq!(owner.interrupted(meter(1), Purpose::Archive), Some(true));
    assert_eq!(
        owner.transition(&grant, meter(1), Phase::Idle, at(2)),
        Err(WriteError::Conflict)
    );
    let edit = owner.settings(&admin).await.unwrap();
    assert_eq!(
        owner.apply(&admin, edit, at(2)).await,
        Err(PolicyError::Conflict)
    );
    assert_eq!(
        owner.select(&grant, input(1, 4)).unwrap(),
        Selection::from([Purpose::Detector, Purpose::Archive])
    );
    owner
        .transition(&grant, meter(1), Phase::Cooldown, at(5))
        .unwrap();
    assert_eq!(
        owner.select(&grant, input(1, 5)).unwrap(),
        Selection::from([Purpose::Archive])
    );
    assert_eq!(owner.interrupted(meter(1), Purpose::Archive), Some(true));
}

#[tokio::test]
async fn detector_rules_remember_lost_detail_even_when_a_phase_has_no_inputs() {
    let (mut owner, admin) = fixture();
    let mut edit = owner.settings(&admin).await.unwrap();
    edit.configuration.workshop = Schedule::from([
        ((Phase::Print, Purpose::Detector), Sampling::Full),
        ((Phase::Pause, Purpose::Detector), Sampling::OnChange),
    ]);
    owner.apply(&admin, edit, at(2)).await.unwrap();
    let mut machine = machine(1);
    machine.requirements = vec![
        Requirement {
            rule: id(1),
            detail: Required::EveryReading,
        },
        Requirement {
            rule: id(2),
            detail: Required::EveryChange,
        },
    ];
    assert!(matches!(
        owner.register(meter(1), vec![machine.clone()], Phase::Idle, at(1)),
        Err(WriteError::Conflict)
    ));
    let grant = owner
        .register(meter(1), vec![machine], Phase::Print, at(2))
        .unwrap();
    let status = |owner: &Capture| {
        owner
            .rule_inputs(meter(1))
            .unwrap()
            .iter()
            .map(|r| (r.requirement.rule, r.eligibility, r.interrupted))
            .collect::<Vec<_>>()
    };
    let changes = (id(2), Eligibility::Sufficient, false);
    assert_eq!(
        status(&owner),
        [(id(1), Eligibility::Sufficient, false), changes]
    );
    owner
        .transition(&grant, meter(1), Phase::Pause, at(4))
        .unwrap();
    assert_eq!(
        status(&owner),
        [(id(1), Eligibility::TooCoarse, true), changes]
    );
    owner
        .transition(&grant, meter(1), Phase::Print, at(6))
        .unwrap();
    assert_eq!(
        status(&owner),
        [(id(1), Eligibility::Sufficient, true), changes]
    );
    owner
        .transition(&grant, meter(1), Phase::Idle, at(8))
        .unwrap();
    assert_eq!(
        status(&owner),
        [
            (id(1), Eligibility::Disabled, true),
            (id(2), Eligibility::Disabled, true)
        ]
    );
    assert_eq!(owner.select(&grant, input(1, 9)).unwrap(), Selection::new());
}

#[tokio::test]
async fn a_late_outage_outside_the_current_mode_interrupts_an_otherwise_eligible_rule() {
    let (mut owner, admin) = fixture();
    let mut machine = machine(1);
    machine.requirements.push(Requirement {
        rule: id(3),
        detail: Required::EveryChange,
    });
    let cell = (Phase::Idle, Purpose::Detector);
    let mut edit = owner.settings(&admin).await.unwrap();
    edit.configuration.workshop.insert(cell, Sampling::Full);
    owner.apply(&admin, edit, at(0)).await.unwrap();
    let grant = owner
        .register(meter(1), vec![machine], Phase::Idle, at(0))
        .unwrap();
    let mut edit = owner.settings(&admin).await.unwrap();
    edit.configuration.workshop.insert(cell, Sampling::OnChange);
    owner.apply(&admin, edit, at(10)).await.unwrap();
    assert!(!owner.rule_inputs(meter(1)).unwrap()[0].interrupted);
    let outage = Observation {
        reading: Reading::Unavailable,
        ..input(1, 9)
    };
    assert_eq!(owner.select(&grant, outage).unwrap(), Selection::new());
    assert_eq!(owner.interrupted(meter(1), Purpose::Detector), Some(true));
    let rule = owner.rule_inputs(meter(1)).unwrap()[0];
    assert_eq!(rule.eligibility, Eligibility::Sufficient);
    assert!(rule.interrupted);
}

#[tokio::test]
async fn a_policy_edit_or_transition_cannot_predate_a_selected_reading() {
    let (mut owner, admin, grant) = running(Schedule::from([(
        (Phase::Idle, Purpose::Archive),
        Sampling::Full,
    )]))
    .await;
    let archive = Selection::from([Purpose::Archive]);
    assert_eq!(owner.select(&grant, input(1, 100)).unwrap(), archive);
    assert_eq!(owner.select(&grant, input(1, 20)).unwrap(), archive);
    let saved = owner.settings(&admin).await.unwrap();
    let mut edit = saved.clone();
    edit.configuration.workshop.clear();
    assert_eq!(
        owner.apply(&admin, edit.clone(), at(50)).await,
        Err(PolicyError::Conflict)
    );
    assert_eq!(owner.settings(&admin).await.unwrap(), saved);
    assert!(matches!(
        owner.register(meter(1), vec![machine(1)], Phase::Print, at(50)),
        Err(WriteError::Conflict)
    ));
    assert_eq!(owner.settings(&admin).await.unwrap(), saved);
    assert_eq!(
        owner.transition(&grant, meter(1), Phase::Print, at(50)),
        Err(WriteError::Conflict)
    );
    assert_eq!(owner.interrupted(meter(1), Purpose::Archive), Some(false));
    owner.apply(&admin, edit, at(101)).await.unwrap();
    assert_eq!(
        owner.select(&grant, input(1, 102)).unwrap(),
        Selection::new()
    );
}

#[tokio::test]
async fn monitoring_only_does_not_retain_even_an_available_zero() {
    let (mut owner, _, grant) = running(Preset::MonitoringOnly.schedule()).await;
    let live = input(1, 1);
    assert_eq!(owner.select(&grant, live).unwrap(), Selection::new());
    assert_eq!(owner.buffered(meter(1)).unwrap().next(), None);
    assert_eq!(owner.interrupted(meter(1), Purpose::Detector), Some(true));
}

#[tokio::test]
async fn repeated_values_dropped_by_archive_sampling_are_not_lossless() {
    let (mut owner, _, grant) = running(Schedule::from([(
        (Phase::Idle, Purpose::Archive),
        Sampling::OnChange,
    )]))
    .await;
    assert_eq!(
        owner.select(&grant, input(1, 1)).unwrap(),
        Selection::from([Purpose::Archive])
    );
    assert_eq!(owner.interrupted(meter(1), Purpose::Archive), Some(false));
    assert_eq!(owner.select(&grant, input(1, 2)).unwrap(), Selection::new());
    assert_eq!(owner.interrupted(meter(1), Purpose::Archive), Some(true));
}

#[tokio::test]
async fn a_replacement_cannot_borrow_the_old_buffer_or_use_the_old_grant() {
    let (mut owner, _, old) = running(Schedule::from([(
        (Phase::Idle, Purpose::PreEvent),
        Sampling::Full,
    )]))
    .await;
    assert_eq!(
        owner.select(&old, input(1, 1)).unwrap(),
        Selection::from([Purpose::PreEvent])
    );
    let mut replacement = machine(1);
    replacement.scope.revision = id(9);
    replacement.scope.from = at(2);
    replacement.scope.until = Some(at(4));
    assert!(matches!(
        owner.register(meter(1), vec![machine(2)], Phase::Idle, at(2)),
        Err(WriteError::Forbidden)
    ));
    assert_eq!(owner.buffered(meter(1)).unwrap().next(), Some(&input(1, 1)));
    let new = owner
        .register(meter(1), vec![replacement], Phase::Idle, at(2))
        .unwrap();
    let (other, _) = bind_producer(meter(1));
    for grant in [&old, &other] {
        assert_eq!(
            owner.transition(grant, meter(1), Phase::Print, at(3)),
            Err(WriteError::Forbidden)
        );
        assert_eq!(owner.select(grant, input(1, 3)), Err(WriteError::Forbidden));
    }
    for t in [1, 4] {
        assert_eq!(owner.select(&new, input(1, t)), Err(WriteError::Forbidden));
    }
    assert_eq!(owner.buffered(meter(1)).unwrap().next(), None);
    assert_eq!(
        owner.select(&new, input(1, 2)).unwrap(),
        Selection::from([Purpose::PreEvent])
    );
    owner.retire(meter(1));
    assert_eq!(owner.select(&new, input(1, 3)), Err(WriteError::Forbidden));
    assert_eq!(owner.interrupted(meter(1), Purpose::PreEvent), None);
}
