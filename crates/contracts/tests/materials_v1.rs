mod support;

use std::future::{Future, ready};
use std::num::NonZeroU32;
use std::pin::Pin;

use chrono::{DateTime, Utc};
use prism3d_contracts::machines::materials_v1::{
    ActivePrint, AmsPort, AmsSerial, Availability, ChangePage, CurrentMachine, Cursor,
    EmptyPositionIdentifier, FdmHolder, FilamentMaterialsGrant, HolderKey, HolderKind,
    HolderPresence, InvalidProportion, JobProgress, JobState, JobSummary, LoadedSlot,
    MachinesMaterialsAccess, MaterialsReader, ReadError, RemainingPercent, ReportedSlot,
    ReportedTag, SlotReport, VERSION, bind_filament_materials,
};
use prism3d_contracts::machines::{JobId, MachineId};
use uuid::Uuid;

use support::resolve;

fn machine() -> CurrentMachine {
    CurrentMachine {
        id: Uuid::from_u128(2).into(),
        name: "Fixture printer".into(),
        model: Some("Example".into()),
        availability: Availability::Offline,
        active_print: Some(ActivePrint::Paused),
        holders: vec![FdmHolder {
            key: "ams:0".try_into().unwrap(),
            presence: HolderPresence::Attached,
            kind: HolderKind::Ams {
                port: AmsPort::from(0),
                model: Some("Example AMS".into()),
                serial: Some("fixture-ams".try_into().unwrap()),
                positions: NonZeroU32::new(3).unwrap(),
            },
            slots: vec![
                ReportedSlot {
                    position: NonZeroU32::MIN,
                    note: None,
                    report: SlotReport::Unreported,
                },
                ReportedSlot {
                    position: NonZeroU32::new(2).unwrap(),
                    note: None,
                    report: SlotReport::Empty {
                        observed_at: DateTime::UNIX_EPOCH,
                    },
                },
                ReportedSlot {
                    position: NonZeroU32::new(3).unwrap(),
                    note: None,
                    report: SlotReport::Loaded {
                        observed_at: DateTime::UNIX_EPOCH,
                        details: LoadedSlot {
                            tag: None,
                            material: Some("PETG".into()),
                            brand: None,
                            product: None,
                            rgb: Some([255, 0, 0]),
                            remaining: Some(RemainingPercent::try_from(0.0).unwrap()),
                        },
                    },
                },
            ],
        }],
    }
}

fn old_job() -> JobSummary {
    JobSummary {
        id: Uuid::from_u128(3).into(),
        name: Some("A print".into()),
        machine_name_at_start: Some("Former printer".into()),
        started_at: DateTime::UNIX_EPOCH,
        ended_at: Some(DateTime::from_timestamp(100, 0).unwrap()),
        state: JobState::Stopped,
        reported_progress: Some(JobProgress::try_from(0.5).unwrap()),
    }
}

struct Reader {
    access: MachinesMaterialsAccess,
    available: bool,
    current: Vec<CurrentMachine>,
    job: JobSummary,
}

impl Reader {
    fn check(&self, grant: &FilamentMaterialsGrant) -> Result<(), ReadError> {
        self.access.authorize(grant)?;
        self.available.then_some(()).ok_or(ReadError::Unavailable)
    }
}

impl MaterialsReader for Reader {
    fn current<'a>(
        &'a self,
        grant: &'a FilamentMaterialsGrant,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<CurrentMachine>, ReadError>> + Send + 'a>> {
        Box::pin(ready(self.check(grant).map(|()| self.current.clone())))
    }

    fn job_summary<'a>(
        &'a self,
        grant: &'a FilamentMaterialsGrant,
        job: JobId,
    ) -> Pin<Box<dyn Future<Output = Result<Option<JobSummary>, ReadError>> + Send + 'a>> {
        Box::pin(ready(
            self.check(grant)
                .map(|()| (self.job.id == job).then(|| self.job.clone())),
        ))
    }

    fn read_changes<'a>(
        &'a self,
        grant: &'a FilamentMaterialsGrant,
        _after: Option<Cursor>,
    ) -> Pin<Box<dyn Future<Output = Result<ChangePage, ReadError>> + Send + 'a>> {
        Box::pin(ready(self.check(grant).and(Err(ReadError::Unavailable))))
    }
}

#[test]
fn authorized_snapshot_and_job_read_do_not_conflate_absence_with_an_outage() {
    let (grant, access) = bind_filament_materials();
    let (other, _) = bind_filament_materials();
    let mut reader = Reader {
        access,
        available: false,
        current: vec![],
        job: old_job(),
    };
    let job = reader.job.id;
    assert_eq!(resolve(reader.current(&other)), Err(ReadError::Forbidden));
    assert_eq!(
        resolve(reader.read_changes(&other, None)),
        Err(ReadError::Forbidden)
    );
    assert_eq!(
        resolve(reader.job_summary(&other, job)),
        Err(ReadError::Forbidden)
    );
    assert_eq!(resolve(reader.current(&grant)), Err(ReadError::Unavailable));
    assert_eq!(
        resolve(reader.job_summary(&grant, job)),
        Err(ReadError::Unavailable)
    );
    reader.available = true;
    let view: &dyn MaterialsReader = &reader;
    assert_eq!(resolve(view.current(&grant)), Ok(vec![]));
    assert_eq!(
        resolve(view.job_summary(&grant, Uuid::nil().into())),
        Ok(None)
    );
    assert_eq!(resolve(view.job_summary(&grant, job)), Ok(Some(old_job())));
    reader.current.push(machine());
    let snapshot = resolve(reader.current(&grant)).unwrap();
    assert_eq!(snapshot, vec![machine()]);
    let slots = &snapshot[0].holders[0].slots;
    assert!(matches!(slots[0].report, SlotReport::Unreported));
    assert!(matches!(slots[1].report, SlotReport::Empty { .. }));
    assert!(
        matches!(&slots[2].report, SlotReport::Loaded { details, .. } if details.tag.is_none())
    );
}

#[test]
fn v1_current_facts_have_exact_client_shapes() {
    assert_eq!(VERSION, 1_u16);
    let CurrentMachine {
        id,
        name,
        model,
        availability,
        active_print,
        holders,
    } = machine();
    let _: (MachineId, String, Option<String>) = (id, name, model);
    let label = match (availability, active_print) {
        (Availability::Offline, _) => "offline",
        (Availability::Online | Availability::Unknown, None) => "no active print",
        (
            Availability::Online | Availability::Unknown,
            Some(ActivePrint::Printing | ActivePrint::Paused),
        ) => "active",
    };
    assert_eq!(label, "offline");
    let FdmHolder {
        key,
        kind,
        presence,
        slots,
    } = holders.into_iter().next().unwrap();
    assert_eq!(key.as_ref(), "ams:0");
    match kind {
        HolderKind::Ams {
            port,
            serial,
            model,
            positions,
        } => {
            let _: (AmsPort, Option<AmsSerial>, Option<String>, NonZeroU32) =
                (port, serial, model, positions);
            assert_eq!(u32::from(port), 0);
        }
        HolderKind::External { label } => {
            let _: Option<String> = label;
        }
    }
    match presence {
        HolderPresence::Attached | HolderPresence::Detached | HolderPresence::AssumedExternal => {}
    }
    for slot in slots {
        check_slot_v1(slot);
    }
}

fn check_slot_v1(slot: ReportedSlot) {
    let ReportedSlot {
        position,
        note,
        report,
    } = slot;
    let _: (NonZeroU32, Option<String>) = (position, note);
    match report {
        SlotReport::Unreported => {}
        SlotReport::Empty { observed_at } => {
            let _: DateTime<Utc> = observed_at;
        }
        SlotReport::Loaded {
            observed_at,
            details,
        } => {
            let _: DateTime<Utc> = observed_at;
            let LoadedSlot {
                tag,
                material,
                brand,
                product,
                rgb,
                remaining,
            } = details;
            let _: (
                Option<ReportedTag>,
                Option<[u8; 3]>,
                Option<RemainingPercent>,
            ) = (tag, rgb, remaining);
            let _: [Option<String>; 3] = [material, brand, product];
        }
    }
}

#[test]
fn v1_print_summary_is_display_evidence_not_usage() {
    let JobSummary {
        id,
        name,
        machine_name_at_start,
        started_at,
        ended_at,
        state,
        reported_progress,
    } = old_job();
    let _: (JobId, Option<String>, DateTime<Utc>, Option<DateTime<Utc>>) =
        (id, name, started_at, ended_at);
    assert_eq!(machine_name_at_start.as_deref(), Some("Former printer"));
    assert_eq!(reported_progress.map(f64::from), Some(0.5));
    let settled = match state {
        JobState::Printing | JobState::Paused => false,
        JobState::Finished
        | JobState::Stopped
        | JobState::Failed
        | JobState::EndedWithoutOutcome => true,
    };
    assert!(settled);
}

#[test]
fn position_identifiers_reject_empty_and_whitespace_only_values() {
    for invalid in ["", " \n", "\u{a0}"] {
        assert_eq!(invalid.parse::<HolderKey>(), Err(EmptyPositionIdentifier));
        assert_eq!(HolderKey::try_from(invalid), Err(EmptyPositionIdentifier));
        assert_eq!(invalid.parse::<AmsSerial>(), Err(EmptyPositionIdentifier));
        assert_eq!(AmsSerial::try_from(invalid), Err(EmptyPositionIdentifier));
    }
}

#[test]
fn position_identifiers_preserve_surrounding_whitespace_on_nonblank_values() {
    let key = " port 1 ";
    assert_eq!(key.parse::<HolderKey>().unwrap().as_ref(), key);
    assert_eq!(HolderKey::try_from(key).unwrap().as_ref(), key);

    let serial = " AMS-001\n";
    assert_eq!(serial.parse::<AmsSerial>().unwrap().as_ref(), serial);
    assert_eq!(AmsSerial::try_from(serial).unwrap().as_ref(), serial);
}

#[test]
fn display_units_reject_unusable_evidence() {
    assert_eq!(f64::from(RemainingPercent::try_from(100.0).unwrap()), 100.0);
    assert_eq!(f64::from(JobProgress::try_from(1.0).unwrap()), 1.0);
    assert_eq!(RemainingPercent::try_from(f64::NAN), Err(InvalidProportion));
    assert_eq!(RemainingPercent::try_from(101.0), Err(InvalidProportion));
    assert_eq!(JobProgress::try_from(f64::INFINITY), Err(InvalidProportion));
    assert_eq!(JobProgress::try_from(100.0), Err(InvalidProportion));
}
