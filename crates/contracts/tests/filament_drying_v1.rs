mod support;

use std::{
    future::Future,
    num::{NonZeroU32, NonZeroU64},
    pin::Pin,
    sync::atomic::AtomicBool,
};

use chrono::{DateTime, Utc};
use prism3d_contracts::{
    filament::drying_v1::{
        Conditions, DryingEvidenceError, DryingReadError, DryingReader, DryingResult,
        DryingResultId, DryingSource, DryingSubject, Participation, ParticipationEnd, ReviewReason,
        VERSION,
    },
    host::identity_v1::{Caller, CallerAudience, IdentityError, bind_caller_audience},
    machines::materials_v1::{AmsDryingInterval, DryingState, Position},
};
use uuid::Uuid;

use support::resolve;

fn id(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(seconds, 0).unwrap()
}

fn interval(state: DryingState) -> AmsDryingInterval {
    AmsDryingInterval {
        id: id(1).into(),
        revision: NonZeroU64::MIN,
        run: id(2).into(),
        machine: id(3).into(),
        position: Position {
            holder: "ams:0".try_into().unwrap(),
            unit_serial: None,
            slot: NonZeroU32::MIN,
        },
        unit_name: "AMS".into(),
        tag: None,
        present_from: at(100),
        state,
        target_celsius: Some(55.try_into().unwrap()),
    }
}

#[test]
fn an_outage_marks_uncertainty_not_a_completed_spool_visit() {
    let open = interval(DryingState::Open);
    assert_eq!(
        Participation::from_ams(&open),
        Ok(Participation {
            started_at: at(100),
            end: ParticipationEnd::Ongoing
        })
    );
    let interrupted = AmsDryingInterval {
        revision: NonZeroU64::new(2).unwrap(),
        state: DryingState::UncertainAfter(at(120)),
        ..open
    };
    assert_eq!(
        Participation::from_ams(&interrupted),
        Ok(Participation {
            started_at: at(100),
            end: ParticipationEnd::InterruptedAfter(at(120))
        })
    );
    let with_end_evidence = AmsDryingInterval {
        revision: NonZeroU64::new(3).unwrap(),
        state: DryingState::EndedAt(at(125)),
        ..interrupted
    };
    assert_eq!(with_end_evidence.id, id(1).into());
    assert_eq!(
        Participation::from_ams(&with_end_evidence),
        Ok(Participation {
            started_at: at(100),
            end: ParticipationEnd::CompletedAt(at(125))
        })
    );
}

#[test]
fn evidence_before_a_visit_cannot_end_or_bound_it() {
    for evidence in [
        DryingState::EndedAt(at(99)),
        DryingState::UncertainAfter(at(99)),
    ] {
        assert_eq!(
            Participation::from_ams(&interval(evidence)),
            Err(DryingEvidenceError::ReversedInterval)
        );
    }
}

struct History {
    audience: CallerAudience,
    subject: DryingSubject,
    entry: DryingResult,
    unavailable: AtomicBool,
}

impl DryingReader for History {
    fn result<'a>(
        &'a self,
        caller: &'a Caller,
        subject: DryingSubject,
        entry: DryingResultId,
    ) -> Pin<Box<dyn Future<Output = Result<Option<DryingResult>, DryingReadError>> + Send + 'a>>
    {
        Box::pin(async move {
            use std::sync::atomic::Ordering::Relaxed;

            self.audience.evidence::<()>(caller)?;
            if self.unavailable.load(Relaxed) {
                return Err(DryingReadError::Unavailable);
            }
            Ok((subject == self.subject && entry == self.entry.id).then(|| self.entry.clone()))
        })
    }
}

#[test]
fn read_recovery_preserves_the_result_identity_and_does_not_expose_other_subjects() {
    let (issuer, audience) = bind_caller_audience();
    let (foreign, _) = bind_caller_audience();
    let caller = issuer.issue(());
    let subject = DryingSubject::Place(id(5).into());
    let entry = DryingResultId::Entry(id(9).into());
    let history = History {
        audience,
        subject,
        entry: DryingResult {
            id: entry,
            revision: id(10).into(),
            source: DryingSource::Ams {
                source: id(11).into(),
                run: id(2).into(),
                interval: id(1).into(),
                revision: NonZeroU64::MIN,
            },
            place: Some(id(5).into()),
            participation: Participation {
                started_at: at(100),
                end: ParticipationEnd::InterruptedAfter(at(120)),
            },
            conditions: Conditions {
                target_celsius: Some(55.try_into().unwrap()),
                target_seconds: None,
                manual_celsius: None,
                measured_peak_celsius: None,
                measured_peak_watts: None,
                measured_energy_kwh: None,
            },
            review: Some(ReviewReason::Interrupted),
        },
        unavailable: true.into(),
    };
    assert_eq!(
        resolve(history.result(&foreign.issue(()), subject, entry)),
        Err(DryingReadError::Identity(IdentityError::NotAdmitted))
    );
    assert_eq!(
        resolve(history.result(&caller, subject, entry)),
        Err(DryingReadError::Unavailable)
    );
    history
        .unavailable
        .store(false, std::sync::atomic::Ordering::Relaxed);
    let result = resolve(history.result(&caller, subject, entry))
        .unwrap()
        .unwrap();
    assert_eq!(result.id, entry);
    assert_eq!(result.revision, id(10).into());
    assert_eq!(result.conditions.target_celsius.map(u32::from), Some(55));
    assert_eq!(result.conditions.measured_peak_celsius, None);
    assert_eq!(result.review, Some(ReviewReason::Interrupted));
    assert_eq!(
        resolve(history.result(&caller, DryingSubject::Spool(id(12).into()), entry)),
        Ok(None)
    );
}

#[test]
fn v1_distinguishes_ams_intervals_from_local_sessions_and_manual_entries() {
    let source = DryingSource::Ams {
        source: id(10).into(),
        run: id(2).into(),
        interval: id(1).into(),
        revision: NonZeroU64::MIN,
    };
    match source {
        DryingSource::Manual | DryingSource::Automatic(_) | DryingSource::Assisted(_) => {
            panic!("the entry must retain its AMS interval provenance")
        }
        DryingSource::Ams {
            source,
            run,
            interval,
            revision,
        } => {
            assert_eq!(source, id(10).into());
            assert_eq!(run, id(2).into());
            assert_eq!(interval, id(1).into());
            assert_eq!(revision.get(), 1);
        }
    }
    assert_eq!(VERSION, 1);
}
