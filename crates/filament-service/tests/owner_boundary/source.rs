use std::{
    future::Future,
    num::{NonZeroU32, NonZeroU64},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use chrono::{DateTime, Utc};
use filament_service::{inventory::Owner, machines::Machines, migrate_standalone};
use prism3d_contracts::{
    filament::{ledger_v1::UsageKey, stock_v1::StockMatchAccess},
    host::identity_v1::{
        Action, Admission, AdmissionTarget, Caller, CallerAudience, CallerIssuer, Identity,
        IdentityError, bind_caller_audience,
    },
    machines::{
        JobId, MachineId, Position, ReportedTag,
        materials_v1::{
            self as materials, Availability, FdmHolder, HolderKind, HolderPresence, LoadedSlot,
            MaterialFact, Occupancy, OccupancyRevision, ReportedSlot, SlotReport,
        },
        readiness_v1::{self as placement, PlacementTarget},
        usage_v1::{self as usage, Percentages, UsageFactId, UsageOutcome, UsageRevision},
    },
};
use uuid::Uuid;

pub(super) struct Fixture {
    pub db: test_support::Postgres,
    pub source: Arc<Source>,
    issuer: CallerIssuer,
    host: Arc<Host>,
}

impl Fixture {
    pub async fn new() -> Self {
        let db = test_support::postgres().await;
        migrate_standalone(&db.pool).await.unwrap();
        let (issuer, audience) = bind_caller_audience();
        Self {
            db,
            source: Arc::new(Source::new()),
            issuer,
            host: Arc::new(Host {
                audience,
                denied_assignment: Mutex::new(None),
            }),
        }
    }

    pub fn receiver(&self) -> Machines {
        let (grant, _) = placement::bind_filament_placement();
        self.receiver_with_placement(self.source.clone(), grant)
    }

    pub fn receiver_with_placement(
        &self,
        reader: Arc<dyn placement::PlacementReader>,
        grant: placement::FilamentPlacementGrant,
    ) -> Machines {
        let (materials, _) = materials::bind_filament_materials();
        let (usage, _) = usage::bind_filament_usage();
        Machines::new(
            self.source.clone(),
            materials,
            self.source.clone(),
            usage,
            reader,
            grant,
        )
    }

    pub fn caller(&self) -> Caller {
        self.issuer.issue(Uuid::from_u128(1))
    }

    pub fn other_caller(&self) -> Caller {
        self.issuer.issue(Uuid::from_u128(2))
    }

    pub fn guest(&self) -> Caller {
        self.issuer.issue(())
    }

    pub fn refuse_assignment(&self, machine: MachineId) {
        *self.host.denied_assignment.lock().unwrap() = Some(machine);
    }

    pub fn owner(&self, machines: Option<Arc<Machines>>) -> Owner {
        self.owner_with_stock(machines, None)
    }

    pub fn owner_with_stock(
        &self,
        machines: Option<Arc<Machines>>,
        access: Option<StockMatchAccess>,
    ) -> Owner {
        Owner::new(
            self.db.pool.clone(),
            Arc::new(catalog()),
            self.host.clone(),
            machines,
            access,
        )
    }

    pub fn key(&self, subject: &Subject) -> UsageKey {
        UsageKey {
            source: self.source.usage_id(),
            fact: subject.fact,
        }
    }
}

pub(super) fn catalog() -> filament::catalog::Catalog {
    filament::catalog::Catalog::open(test_support::catalog())
        .unwrap()
        .unwrap()
}

struct Host {
    audience: CallerAudience,
    denied_assignment: Mutex<Option<MachineId>>,
}

impl Host {
    fn verified(&self, caller: &Caller) -> Result<Admission, IdentityError> {
        if self.audience.evidence::<()>(caller).is_ok() {
            return Ok(Admission::Guest);
        }
        self.audience
            .evidence::<Uuid>(caller)
            .map(|id| Admission::Profile((*id).into()))
    }
}

impl Identity for Host {
    fn admit<'a>(
        &'a self,
        caller: &'a Caller,
        _: AdmissionTarget,
    ) -> Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>> {
        Box::pin(async move { self.verified(caller) })
    }

    fn authorize<'a>(
        &'a self,
        caller: &'a Caller,
        action: Action,
    ) -> Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>> {
        Box::pin(async move {
            let admission = self.verified(caller)?;
            if let Action::Assign { machine } = action
                && *self.denied_assignment.lock().unwrap() == Some(machine)
            {
                return Err(IdentityError::Forbidden);
            }
            Ok(admission)
        })
    }
}

pub(super) struct Source {
    down: AtomicBool,
    current: Mutex<Vec<materials::CurrentMachine>>,
    materials: Mutex<Feed<MaterialFact>>,
    usage: Mutex<Feed<UsageRevision>>,
}

struct Feed<T> {
    history: materials::History,
    floor: u64,
    records: Vec<T>,
}

impl<T> Feed<T> {
    fn new() -> Self {
        Self {
            history: materials::History {
                source: Uuid::new_v4().into(),
                generation: Uuid::new_v4().into(),
            },
            floor: 0,
            records: Vec::new(),
        }
    }

    fn window(&self) -> materials::ReplayWindow {
        materials::ReplayWindow {
            history: self.history,
            floor: self.floor,
            tail: u64::try_from(self.records.len()).unwrap(),
        }
    }

    fn rows(
        &self,
        after: Option<materials::Cursor>,
    ) -> Result<impl Iterator<Item = (u64, &T)>, materials::ReadError> {
        let start = self.window().resume_after(after)?;
        let skip = usize::try_from(start).unwrap();
        Ok(self
            .records
            .iter()
            .skip(skip)
            .take(materials::PAGE_LIMIT)
            .enumerate()
            .map(move |(i, record)| (start + u64::try_from(i).unwrap() + 1, record)))
    }
}

impl Source {
    fn new() -> Self {
        Self {
            down: AtomicBool::new(false),
            current: Mutex::default(),
            materials: Mutex::new(Feed::new()),
            usage: Mutex::new(Feed::new()),
        }
    }

    pub fn material(&self, record: MaterialFact) {
        self.materials.lock().unwrap().records.push(record);
    }

    pub fn occupancy(&self, record: OccupancyRevision) {
        self.material(MaterialFact::Occupancy(record));
    }

    pub fn usage(&self, record: UsageRevision) {
        self.usage.lock().unwrap().records.push(record);
    }

    pub fn usage_id(&self) -> usage::FeedId {
        self.usage.lock().unwrap().history.source
    }

    pub fn rotate_usage(&self) {
        self.usage.lock().unwrap().history.generation = Uuid::new_v4().into();
    }

    pub fn hide_until(&self, floor: u64) {
        self.usage.lock().unwrap().floor = floor;
    }

    pub fn down(&self, down: bool) {
        self.down.store(down, Ordering::Relaxed);
    }

    pub fn set_current(&self, machine: materials::CurrentMachine) {
        *self.current.lock().unwrap() = vec![machine];
    }

    fn online(&self) -> Result<(), materials::ReadError> {
        if self.down.load(Ordering::Relaxed) {
            Err(materials::ReadError::Unavailable)
        } else {
            Ok(())
        }
    }
}

impl materials::MaterialsReader for Source {
    fn current<'a>(
        &'a self,
        _: &'a materials::FilamentMaterialsGrant,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<Vec<materials::CurrentMachine>, materials::ReadError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            self.online()?;
            Ok(self.current.lock().unwrap().clone())
        })
    }

    fn job_summary<'a>(
        &'a self,
        _: &'a materials::FilamentMaterialsGrant,
        _: JobId,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<Option<materials::JobSummary>, materials::ReadError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move { self.online().map(|()| None) })
    }

    fn read_changes<'a>(
        &'a self,
        _: &'a materials::FilamentMaterialsGrant,
        after: Option<materials::Cursor>,
    ) -> Pin<
        Box<dyn Future<Output = Result<materials::ChangePage, materials::ReadError>> + Send + 'a>,
    > {
        Box::pin(async move {
            self.online()?;
            let feed = self.materials.lock().unwrap();
            let rows = feed
                .rows(after)?
                .map(|(position, fact)| materials::CommittedChange {
                    position,
                    record_version: materials::VERSION,
                    fact: fact.clone(),
                })
                .collect();
            materials::ChangePage::from_committed(feed.window(), after, rows)
        })
    }
}

impl usage::UsageReader for Source {
    fn read_changes(
        &self,
        _: &usage::FilamentUsageGrant,
        after: Option<usage::Cursor>,
    ) -> Pin<Box<dyn Future<Output = Result<usage::ChangePage, usage::ReadError>> + Send + '_>>
    {
        Box::pin(async move {
            self.online()?;
            let feed = self.usage.lock().unwrap();
            let rows = feed
                .rows(after)?
                .map(|(position, usage)| usage::CommittedChange {
                    position,
                    record_version: usage::VERSION,
                    usage: usage.clone(),
                })
                .collect();
            usage::ChangePage::from_committed(feed.window(), after, rows)
        })
    }
}

impl placement::PlacementReader for Source {
    fn current_placement<'a>(
        &'a self,
        _: &'a placement::FilamentPlacementGrant,
        _: &'a Caller,
        _: &'a PlacementTarget,
    ) -> placement::PlacementOperation<'a, placement::PlacementReview> {
        Box::pin(async { Err(placement::PlacementError::Unavailable) })
    }

    fn hold_placement<'a>(
        &'a self,
        _: &'a placement::FilamentPlacementGrant,
        _: &'a Caller,
        _: placement::PlacementCheck<'a>,
    ) -> placement::PlacementOperation<'a, placement::PlacementHold> {
        Box::pin(async { Err(placement::PlacementError::Unavailable) })
    }
}

pub(super) struct Subject {
    pub machine: MachineId,
    pub fact: UsageFactId,
    job: JobId,
}

impl Subject {
    pub fn new() -> Self {
        Self {
            machine: Uuid::new_v4().into(),
            fact: Uuid::new_v4().into(),
            job: Uuid::new_v4().into(),
        }
    }

    pub fn target(&self) -> PlacementTarget {
        PlacementTarget {
            machine: self.machine,
            position: Position {
                holder: "ams:0".try_into().unwrap(),
                unit_serial: Some("AMS-A".try_into().unwrap()),
                slot: NonZeroU32::MIN,
            },
        }
    }

    pub fn print(&self, revision: u64, observed: DateTime<Utc>, percent: f64) -> UsageRevision {
        UsageRevision {
            fact_id: self.fact,
            revision: NonZeroU64::new(revision).unwrap(),
            machine_id: self.machine,
            job_id: self.job,
            position: self.target().position,
            occupancy_observed_at: Some(observed),
            tag: Some(tag()),
            percentages: Some(Percentages {
                at_start: 80.0.try_into().unwrap(),
                latest: percent.try_into().unwrap(),
            }),
            outcome: UsageOutcome::Finished,
            planned_grams: None,
        }
    }

    pub fn occupied(&self, observed_at: DateTime<Utc>) -> OccupancyRevision {
        OccupancyRevision {
            id: Uuid::new_v4().into(),
            revision: NonZeroU64::MIN,
            machine: self.machine,
            position: self.target().position,
            observed_at,
            state: Occupancy::Loaded { tag: Some(tag()) },
        }
    }

    pub fn current(&self, observed_at: DateTime<Utc>) -> materials::CurrentMachine {
        let position = self.target().position;
        materials::CurrentMachine {
            id: self.machine,
            name: "H2D".into(),
            model: None,
            availability: Availability::Online,
            active_print: None,
            holders: vec![FdmHolder {
                key: position.holder,
                kind: HolderKind::Ams {
                    port: 0.into(),
                    serial: position.unit_serial,
                    model: None,
                    positions: NonZeroU32::MIN,
                },
                presence: HolderPresence::Attached,
                slots: vec![ReportedSlot {
                    position: position.slot,
                    note: None,
                    report: SlotReport::Loaded {
                        observed_at,
                        details: LoadedSlot {
                            tag: Some(tag()),
                            material: None,
                            brand: None,
                            product: None,
                            rgb: None,
                            remaining: None,
                        },
                    },
                }],
            }],
        }
    }
}

pub(super) fn tag() -> ReportedTag {
    ReportedTag {
        kind: "bambu_rfid".into(),
        value: "0000000000000001".into(),
    }
}

pub(super) fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_800_000_000 + seconds, 0).unwrap()
}
