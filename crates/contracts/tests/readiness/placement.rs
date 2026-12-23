use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use prism3d_contracts::machines::Position;
use prism3d_contracts::machines::materials_v1::{Availability, ReportedTag};
use prism3d_contracts::machines::readiness_v1::{
    PlacementCheck, PlacementError, PlacementReport, PlacementRequirement, PlacementReview,
    PlacementSnapshot, PlacementState, PlacementTarget, bind_filament_placement,
};
use uuid::Uuid;

fn attached(report: PlacementReport) -> PlacementSnapshot {
    PlacementSnapshot {
        target: PlacementTarget {
            machine: Uuid::from_u128(1).into(),
            position: Position {
                holder: "ams-0".try_into().unwrap(),
                unit_serial: Some("unit-a".try_into().unwrap()),
                slot: NonZeroU32::MIN,
            },
        },
        configuration: Uuid::from_u128(2).into(),
        revision: Uuid::from_u128(3).into(),
        availability: Availability::Online,
        state: PlacementState::AttachedAms(report),
    }
}

fn tag(value: &str) -> ReportedTag {
    ReportedTag {
        kind: "invented-rfid".into(),
        value: value.into(),
    }
}

fn manual() -> PlacementSnapshot {
    PlacementSnapshot {
        target: PlacementTarget {
            machine: Uuid::from_u128(1).into(),
            position: Position {
                holder: "external".try_into().unwrap(),
                unit_serial: None,
                slot: NonZeroU32::MIN,
            },
        },
        state: PlacementState::ManualExternal,
        ..attached(PlacementReport::Unreported)
    }
}

fn unchanged(reviewed: &PlacementReview) -> PlacementCheck<'_> {
    PlacementCheck {
        destination: &reviewed.snapshot().target,
        reviewed,
        requirement: PlacementRequirement::Unchanged,
    }
}

#[test]
fn only_the_registered_filament_consumer_has_placement_access() {
    let (grant, access) = bind_filament_placement();
    let (foreign, _) = bind_filament_placement();
    assert_eq!(access.authorize(&grant), Ok(()));
    assert_eq!(access.authorize(&foreign), Err(PlacementError::Forbidden));
}

#[test]
fn same_position_facts_from_another_registration_do_not_validate() {
    let (_, original) = bind_filament_placement();
    let (_, replacement) = bind_filament_placement();
    let now = Instant::now();
    let facts = manual();
    let reviewed = original.review(facts.clone(), now).unwrap();
    let error = replacement
        .fence(unchanged(&reviewed), Some(&facts), now, ())
        .err();
    assert_eq!(error, Some(PlacementError::Changed));
}

#[test]
fn a_review_cannot_be_applied_to_a_different_destination() {
    let (_, access) = bind_filament_placement();
    let now = Instant::now();
    let facts = attached(PlacementReport::Empty);
    let reviewed = access.review(facts.clone(), now).unwrap();
    let mut other_machine = facts.target.clone();
    other_machine.machine = Uuid::from_u128(91).into();
    let mut other_slot = facts.target.clone();
    other_slot.position.slot = NonZeroU32::new(2).unwrap();
    let mut other_port = facts.target.clone();
    other_port.position.holder = "ams-1".try_into().unwrap();
    for destination in [&other_machine, &other_slot, &other_port] {
        let check = PlacementCheck {
            destination,
            ..unchanged(&reviewed)
        };
        let error = access.fence(check, Some(&facts), now, ()).err();
        assert_eq!(error, Some(PlacementError::Changed));
    }
}

#[test]
fn replacement_ams_or_reconfigured_machine_does_not_inherit_a_review() {
    let (_, access) = bind_filament_placement();
    let now = Instant::now();
    let facts = attached(PlacementReport::Empty);
    let reviewed = access.review(facts.clone(), now).unwrap();
    let mut replaced = facts.clone();
    replaced.target.position.unit_serial = Some("unit-b".try_into().unwrap());
    let reconfigured = PlacementSnapshot {
        configuration: Uuid::from_u128(12).into(),
        ..facts
    };
    for current in [Some(&replaced), Some(&reconfigured), None] {
        let error = access.fence(unchanged(&reviewed), current, now, ()).err();
        assert_eq!(error, Some(PlacementError::Changed));
    }
}

#[test]
fn a_first_report_breaks_both_unreported_and_manual_fallback_reviews() {
    let (_, access) = bind_filament_placement();
    let now = Instant::now();
    for (facts, state) in [
        (
            manual(),
            PlacementState::AttachedExternal(PlacementReport::Empty),
        ),
        (
            attached(PlacementReport::Unreported),
            PlacementState::AttachedAms(PlacementReport::Empty),
        ),
    ] {
        let current = PlacementSnapshot {
            state,
            ..facts.clone()
        };
        let reviewed = access.review(facts, now).unwrap();
        let error = access
            .fence(unchanged(&reviewed), Some(&current), now, ())
            .err();
        assert_eq!(error, Some(PlacementError::Changed));
        let reread = access.review(current.clone(), now).unwrap();
        let hold = access
            .fence(unchanged(&reread), Some(&current), now, ())
            .unwrap();
        assert_eq!(hold.check_deadline(now), Ok(()));
    }
}

#[test]
fn equal_looking_reports_do_not_revalidate_a_superseded_revision() {
    let (_, access) = bind_filament_placement();
    let now = Instant::now();
    let facts = attached(PlacementReport::Loaded { tag: None });
    let reviewed = access.review(facts.clone(), now).unwrap();
    // Material/color can change without changing the tag or Filament occupants.
    let changed = PlacementSnapshot {
        revision: Uuid::from_u128(14).into(),
        ..facts
    };
    let error = access
        .fence(unchanged(&reviewed), Some(&changed), now, ())
        .err();
    assert_eq!(error, Some(PlacementError::Changed));
}

#[test]
fn a_former_holder_transfer_requires_an_external_destination_without_a_report() {
    let (_, access) = bind_filament_placement();
    let now = Instant::now();
    for facts in [
        attached(PlacementReport::Unreported),
        PlacementSnapshot {
            state: PlacementState::AttachedExternal(PlacementReport::Empty),
            ..manual()
        },
    ] {
        let reviewed = access.review(facts.clone(), now).unwrap();
        let check = PlacementCheck {
            requirement: PlacementRequirement::UnreportedExternal,
            ..unchanged(&reviewed)
        };
        let error = access.fence(check, Some(&facts), now, ()).err();
        assert_eq!(error, Some(PlacementError::NotUnreportedExternal));
    }
    for facts in [
        manual(),
        PlacementSnapshot {
            state: PlacementState::AttachedExternal(PlacementReport::Unreported),
            ..manual()
        },
    ] {
        let reviewed = access.review(facts.clone(), now).unwrap();
        let check = PlacementCheck {
            requirement: PlacementRequirement::UnreportedExternal,
            ..unchanged(&reviewed)
        };
        let hold = access.fence(check, Some(&facts), now, ()).unwrap();
        assert_eq!(hold.check_deadline(now), Ok(()));
    }
}

#[test]
fn rfid_link_needs_the_exact_positive_tag_at_an_online_attached_slot() {
    let (_, access) = bind_filament_placement();
    let now = Instant::now();
    let expected = tag("A");
    let loaded = attached(PlacementReport::Loaded {
        tag: Some(expected.clone()),
    });
    let offline = PlacementSnapshot {
        availability: Availability::Offline,
        ..loaded.clone()
    };
    for facts in [
        manual(),
        attached(PlacementReport::Unreported),
        attached(PlacementReport::Empty),
        attached(PlacementReport::Loaded { tag: None }),
        attached(PlacementReport::Loaded {
            tag: Some(tag("B")),
        }),
        offline,
    ] {
        let reviewed = access.review(facts.clone(), now).unwrap();
        let check = PlacementCheck {
            requirement: PlacementRequirement::ReportedTag(&expected),
            ..unchanged(&reviewed)
        };
        assert_eq!(
            access.fence(check, Some(&facts), now, ()).err(),
            Some(PlacementError::TagNotReported)
        );
    }
    let reviewed = access.review(loaded.clone(), now).unwrap();
    let check = PlacementCheck {
        requirement: PlacementRequirement::ReportedTag(&expected),
        ..unchanged(&reviewed)
    };
    let hold = access.fence(check, Some(&loaded), now, ()).unwrap();
    assert_eq!(hold.check_deadline(now), Ok(()));
}

struct Guard(Arc<AtomicBool>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[test]
fn acquiring_just_before_expiry_does_not_renew_the_review_or_drop_the_fence() {
    let (_, access) = bind_filament_placement();
    let now = Instant::now();
    let facts = manual();
    let reviewed = access.review(facts.clone(), now).unwrap();
    let expires = now + Duration::from_secs(120);
    assert_eq!(reviewed.expires_at(), expires);
    let held = Arc::new(AtomicBool::new(true));
    let hold = access
        .fence(
            unchanged(&reviewed),
            Some(&facts),
            expires - Duration::from_millis(1),
            Guard(held.clone()),
        )
        .unwrap();
    assert_eq!(hold.check_deadline(expires), Err(PlacementError::Expired));
    assert!(held.load(Ordering::Acquire));
    // The Filament transaction resolves before the caller releases this guard.
    drop(hold);
    assert!(!held.load(Ordering::Acquire));
    let error = access
        .fence(unchanged(&reviewed), Some(&facts), expires, ())
        .err();
    assert_eq!(error, Some(PlacementError::Expired));
}

#[test]
fn refusing_a_changed_report_releases_the_provided_guard() {
    let (_, access) = bind_filament_placement();
    let now = Instant::now();
    let reviewed = access.review(manual(), now).unwrap();
    let held = Arc::new(AtomicBool::new(true));
    let error = access
        .fence(unchanged(&reviewed), None, now, Guard(held.clone()))
        .err();
    assert_eq!(error, Some(PlacementError::Changed));
    assert!(!held.load(Ordering::Acquire));
}
