use std::{num::NonZeroU32, sync::Arc, time::Duration};

use chrono::{DateTime, Utc};
use prism3d_contracts::{
    filament::sensor_bindings_v1::{
        SensorBindingAccess, SensorBindingGrant, SensorBindingHold, SensorSource,
        bind_sensor_source,
    },
    observations::{
        dryer_inputs_v1::{
            CommittedDryerInput, DryerInput, DryerInputBinding, DryerInputCursor, DryerInputPage,
            DryerInputReplay, DryerInputScope, DryerInputWriteGrant, DryerInputWriter,
            DryerReplayError, DryerWriteError,
            DryerWriteOutcome::{Committed, Duplicate},
            EnergyKwh, MeterBinding, PowerReading, Watts, bind_dryer_reader, bind_dryer_writer,
        },
        measurements_v1::{BindingScope, Capability, Resource, Series},
    },
    snapshots_v1::History,
};
use prism3d_observations::Observations;
use sqlx::{ConnectOptions, sqlite::SqliteConnectOptions};
use tokio::sync::{Mutex, broadcast::error::TryRecvError};
use uuid::Uuid;

fn id<T: From<Uuid>>(n: u128) -> T {
    Uuid::from_u128(n).into()
}

fn history() -> History {
    History {
        installation: id(1),
        timeline: id(2),
    }
}

fn at(nanos: u32) -> DateTime<Utc> {
    DateTime::from_timestamp(100, nanos).unwrap()
}

fn pair() -> DryerInputBinding {
    let power = MeterBinding {
        revision: id(3),
        series: Series {
            source: id(4),
            generation: id(5),
            device: id(6),
            capability: Capability::Power,
            channel: id(7),
        },
    };
    let counter = MeterBinding {
        revision: id(8),
        series: Series {
            device: id(9),
            capability: Capability::Energy,
            channel: id(10),
            ..power.series
        },
    };
    DryerInputBinding::try_new(id(11), power, Some(counter)).unwrap()
}

fn power_only() -> DryerInputBinding {
    DryerInputBinding::try_new(pair().place(), pair().power(), None).unwrap()
}

fn scope(binding: DryerInputBinding) -> DryerInputScope {
    DryerInputScope::try_new(binding, at(0), None).unwrap()
}

fn input(
    binding: DryerInputBinding,
    n: u128,
    nanos: u32,
    watts: Option<f64>,
    kwh: Option<f64>,
) -> DryerInput {
    let power = match watts {
        Some(value) => PowerReading::Available(Watts::try_new(value).unwrap()),
        None => PowerReading::Unavailable,
    };
    DryerInput::try_new(
        binding,
        id(n),
        at(nanos),
        power,
        kwh.map(|value| EnergyKwh::try_new(value).unwrap()),
    )
    .unwrap()
}

fn trace() -> [DryerInput; 4] {
    [
        input(pair(), 20, 10, Some(0.0), Some(12.5)),
        input(pair(), 21, 20, None, None),
        input(pair(), 22, 29, Some(350.25), None),
        input(pair(), 23, 15, Some(102.5), Some(12.75)),
    ]
}

enum Fixture {
    Local(tempfile::TempDir),
    Server(test_support::Postgres),
}

impl Fixture {
    async fn open(&self) -> Observations {
        match self {
            Self::Local(dir) => Observations::sqlite(&dir.path().join("owner.db"), history()).await,
            Self::Server(db) => Observations::postgres(&db.url, history()).await,
        }
        .unwrap()
    }

    async fn active(&self) -> Observations {
        let owner = self.open().await;
        let s = pair().power().series;
        owner.activate(s.source, None, s.generation).await.unwrap();
        owner
    }

    async fn change(&self, sql: &'static str) {
        match self {
            Self::Local(dir) => {
                let mut conn = SqliteConnectOptions::new()
                    .filename(dir.path().join("owner.db"))
                    .connect()
                    .await
                    .unwrap();
                sqlx::query(sql).execute(&mut conn).await.unwrap();
            }
            Self::Server(db) => {
                sqlx::query(sql).execute(&db.pool).await.unwrap();
            }
        }
    }
}

fn registration(binding: DryerInputBinding) -> (SensorBindingGrant, SensorBindingAccess) {
    let s = binding.power().series;
    bind_sensor_source(SensorSource {
        id: s.source,
        generation: s.generation,
    })
}

fn hold(
    source: &SensorBindingGrant,
    access: &SensorBindingAccess,
    scope: DryerInputScope,
    edits: Arc<Mutex<()>>,
) -> SensorBindingHold {
    let binding = scope.binding();
    let snapshot = || {
        let channels = std::iter::once(binding.power())
            .chain(binding.energy())
            .map(|meter| BindingScope {
                resource: Resource::Place(binding.place()),
                revision: meter.revision,
                series: meter.series,
                from: scope.from(),
                until: scope.until(),
            })
            .collect();
        access.snapshot(source, channels, vec![scope]).unwrap()
    };
    let before = snapshot();
    let guard = edits.try_lock_owned().unwrap();
    access
        .intersect_under_hold(source, &before, snapshot(), guard)
        .unwrap()
}

fn publisher(
    owner: &Observations,
    scope: DryerInputScope,
) -> (
    impl DryerInputWriter,
    DryerInputWriteGrant,
    SensorBindingHold,
) {
    let (source, access) = registration(scope.binding());
    let held = hold(&source, &access, scope, Arc::default());
    let (producer, write) = bind_dryer_writer(&source);
    let grant = producer.issue(&held, scope).unwrap();
    (owner.dryer_writer(write), grant, held)
}

async fn commit(owner: &Observations, binding: DryerInputBinding, inputs: &[DryerInput]) {
    let (writer, grant, held) = publisher(owner, scope(binding));
    for &input in inputs {
        assert_eq!(writer.submit(&grant, &held, input).await, Ok(Committed));
    }
}

async fn replay(
    owner: &Observations,
    scope: DryerInputScope,
    after: Option<DryerInputCursor>,
    limit: NonZeroU32,
) -> Result<DryerInputPage, DryerReplayError> {
    let (issuer, access) = bind_dryer_reader(id(12));
    owner
        .dryer_reader(access)
        .catch_up(&issuer.issue(scope), after, limit)
        .await
}

fn assert_page(page: &DryerInputPage, scope: DryerInputScope, start: u64, expected: &[DryerInput]) {
    let rows: Vec<_> = (start + 1..)
        .zip(expected)
        .map(|(position, &input)| CommittedDryerInput {
            position,
            version: 1,
            input,
        })
        .collect();
    assert_eq!(page.inputs(), rows);
    assert_eq!(
        page.next(),
        DryerInputCursor {
            version: 1,
            reader: id(12),
            scope,
            history: id(1),
            timeline: id(2),
            position: start + u64::try_from(expected.len()).unwrap(),
        }
    );
}

async fn assert_log(owner: &Observations, binding: DryerInputBinding, expected: &[DryerInput]) {
    let page = replay(owner, scope(binding), None, NonZeroU32::MAX)
        .await
        .unwrap();
    assert_page(&page, scope(binding), 0, expected);
    assert!(!page.more());
}

async fn keeps_each_exact_assignment_separate(db: &Fixture) {
    let owner = db.active().await;
    let binding = pair();
    let power = binding.power();
    let energy = binding.energy().unwrap();
    let revised_power = MeterBinding {
        revision: id(39),
        ..power
    };
    let revised = MeterBinding {
        revision: id(40),
        ..energy
    };
    let moved = MeterBinding {
        series: Series {
            channel: id(41),
            ..energy.series
        },
        ..energy
    };
    let bindings = [
        binding,
        power_only(),
        DryerInputBinding::try_new(binding.place(), revised_power, Some(energy)).unwrap(),
        DryerInputBinding::try_new(binding.place(), power, Some(revised)).unwrap(),
        DryerInputBinding::try_new(binding.place(), power, Some(moved)).unwrap(),
        DryerInputBinding::try_new(id(42), power, Some(energy)).unwrap(),
    ];
    // A stable ID belongs to the exact pair, not just the power series.
    let inputs = bindings.map(|b| input(b, 50, 10, Some(1.0), None));
    let mut notices = owner.subscribe_dryer();
    for row in inputs {
        commit(&owner, row.binding(), &[row]).await;
        assert_eq!(notices.try_recv(), Ok(row.binding()));
    }
    for row in inputs {
        assert_log(&owner, row.binding(), &[row]).await;
    }
}

async fn resumes_outage_reconnect_and_late_input_in_commit_order(db: &Fixture) {
    let [zero, outage, reconnect, late] = trace();
    let first = {
        let owner = db.active().await;
        commit(&owner, pair(), &[zero, outage, reconnect]).await;
        replay(&owner, scope(pair()), None, NonZeroU32::MIN)
            .await
            .unwrap()
    };
    assert_page(&first, scope(pair()), 0, &[zero]);
    assert!(first.more());

    let owner = db.open().await;
    let (writer, grant, held) = publisher(&owner, scope(pair()));
    assert_eq!(writer.submit(&grant, &held, outage).await, Ok(Duplicate));
    assert_eq!(writer.submit(&grant, &held, late).await, Ok(Committed));
    let rest = replay(&owner, scope(pair()), Some(first.next()), NonZeroU32::MAX)
        .await
        .unwrap();
    assert_page(&rest, scope(pair()), 1, &[outage, reconnect, late]);
    assert!(!rest.more());
    let tail = replay(&owner, scope(pair()), Some(rest.next()), NonZeroU32::MIN)
        .await
        .unwrap();
    assert_page(&tail, scope(pair()), 4, &[]);
    assert!(!tail.more());
}

async fn filters_before_paging_and_projects_the_retained_floor(db: &Fixture) {
    let owner = db.active().await;
    let [zero, outage, reconnect, late] = trace();
    let before = input(pair(), 31, 9, Some(3.0), None);
    let end = input(pair(), 32, 30, Some(4.0), None);
    commit(
        &owner,
        pair(),
        &[before, zero, end, outage, reconnect, late],
    )
    .await;
    let interval = DryerInputScope::try_new(pair(), at(10), Some(at(30))).unwrap();
    let first = replay(&owner, interval, None, NonZeroU32::new(2).unwrap())
        .await
        .unwrap();
    assert_page(&first, interval, 0, &[zero, outage]);
    assert!(first.more());

    // Four internal positions cover just two authorized inputs.
    db.change("update dryer_streams set replay_floor = 4").await;
    let expired = DryerInputCursor {
        position: 1,
        ..first.next()
    };
    for after in [None, Some(expired)] {
        assert_eq!(
            replay(&owner, interval, after, NonZeroU32::MIN).await,
            Err(DryerReplayError::Expired)
        );
    }
    let rest = replay(&owner, interval, Some(first.next()), NonZeroU32::MAX)
        .await
        .unwrap();
    assert_page(&rest, interval, 2, &[reconnect, late]);
    assert!(!rest.more());
    let (writer, grant, held) = publisher(&owner, interval);
    assert_eq!(writer.submit(&grant, &held, zero).await, Ok(Duplicate));
}

async fn concurrent_retries_commit_and_notify_once(db: &Fixture) {
    let owner = db.active().await;
    let (writer, grant, held) = publisher(&owner, scope(pair()));
    let mut notices = owner.subscribe_dryer();
    let [zero, outage, ..] = trace();
    let (a, b) = tokio::join!(
        writer.submit(&grant, &held, zero),
        writer.submit(&grant, &held, zero),
    );
    assert!(matches!(
        (a.unwrap(), b.unwrap()),
        (Committed, Duplicate) | (Duplicate, Committed)
    ));
    assert_eq!(notices.try_recv(), Ok(pair()));
    for changed in [
        input(pair(), 20, 11, Some(0.0), Some(12.5)),
        input(pair(), 20, 10, None, Some(12.5)),
        input(pair(), 20, 10, Some(1.0), Some(12.5)),
        input(pair(), 20, 10, Some(0.0), None),
        input(pair(), 20, 10, Some(0.0), Some(12.75)),
    ] {
        assert_eq!(
            writer.submit(&grant, &held, changed).await,
            Err(DryerWriteError::Conflict)
        );
    }
    assert_eq!(notices.try_recv(), Err(TryRecvError::Empty));

    let standby = input(pair(), 21, 20, Some(0.0), None);
    let race = tokio::join!(
        writer.submit(&grant, &held, outage),
        writer.submit(&grant, &held, standby),
    );
    let winner = match race {
        (Ok(Committed), Err(DryerWriteError::Conflict)) => outage,
        (Err(DryerWriteError::Conflict), Ok(Committed)) => standby,
        other => panic!("expected one immutable winner: {other:?}"),
    };
    assert_eq!(notices.try_recv(), Ok(pair()));
    assert_eq!(notices.try_recv(), Err(TryRecvError::Empty));
    assert_log(&owner, pair(), &[zero, winner]).await;
}

async fn checks_grant_and_current_hold_before_receipts(db: &Fixture) {
    let owner = db.active().await;
    let interval = DryerInputScope::try_new(pair(), at(10), Some(at(30))).unwrap();
    let (source, access) = registration(pair());
    let held = hold(&source, &access, interval, Arc::default());
    let (producer, write) = bind_dryer_writer(&source);
    let grant = producer.issue(&held, interval).unwrap();
    let writer = owner.dryer_writer(write);
    let zero = trace()[0];
    assert_eq!(writer.submit(&grant, &held, zero).await, Ok(Committed));
    let mut notices = owner.subscribe_dryer();
    let (reminted, _) = bind_dryer_writer(&source);
    let other = reminted.issue(&held, interval).unwrap();
    assert_eq!(
        writer.submit(&other, &held, zero).await,
        Err(DryerWriteError::Forbidden)
    );
    let (_, _, foreign) = publisher(&owner, interval);
    assert_eq!(
        writer.submit(&grant, &foreign, zero).await,
        Err(DryerWriteError::Forbidden)
    );
    for outside in [
        input(pair(), 20, 9, Some(0.0), None),
        input(pair(), 20, 30, Some(0.0), None),
        input(power_only(), 20, 10, Some(0.0), None),
    ] {
        assert_eq!(
            writer.submit(&grant, &held, outside).await,
            Err(DryerWriteError::Forbidden)
        );
    }
    drop(held);
    for changed in [scope(pair()), scope(power_only())] {
        let current = hold(&source, &access, changed, Arc::default());
        assert_eq!(
            writer.submit(&grant, &current, zero).await,
            Err(DryerWriteError::StaleBinding)
        );
    }
    assert_eq!(notices.try_recv(), Err(TryRecvError::Empty));
}

async fn source_replacement_fences_even_an_exact_retry(db: &Fixture) {
    let owner = db.active().await;
    let (writer, grant, held) = publisher(&owner, scope(pair()));
    let [zero, outage, ..] = trace();
    assert_eq!(writer.submit(&grant, &held, zero).await, Ok(Committed));
    let mut notices = owner.subscribe_dryer();
    let s = pair().power().series;
    let next = id(50);
    owner
        .activate(s.source, Some(s.generation), next)
        .await
        .unwrap();
    for row in [zero, outage] {
        assert_eq!(
            writer.submit(&grant, &held, row).await,
            Err(DryerWriteError::StaleSource)
        );
    }
    assert_eq!(notices.try_recv(), Err(TryRecvError::Empty));
    let replace = |mut meter: MeterBinding| {
        meter.series.generation = next;
        meter
    };
    let current = DryerInputBinding::try_new(
        pair().place(),
        replace(pair().power()),
        pair().energy().map(replace),
    )
    .unwrap();
    let new = input(current, 20, 10, Some(1.0), Some(0.0));
    commit(&owner, current, &[new]).await;
    assert_eq!(notices.try_recv(), Ok(current));
    assert_log(&owner, current, &[new]).await;
    assert_log(&owner, pair(), &[zero]).await;
}

async fn rejects_transplanted_and_invalid_checkpoints(db: &Fixture) {
    let owner = db.active().await;
    commit(&owner, pair(), &trace()).await;
    let full = scope(pair());
    let cursor = replay(&owner, full, None, NonZeroU32::MIN)
        .await
        .unwrap()
        .next();
    let (issuer, access) = bind_dryer_reader(id(99));
    assert_eq!(
        owner
            .dryer_reader(access)
            .catch_up(&issuer.issue(full), Some(cursor), NonZeroU32::MIN)
            .await,
        Err(DryerReplayError::WrongScope)
    );
    for changed in [
        scope(power_only()),
        DryerInputScope::try_new(pair(), at(10), None).unwrap(),
    ] {
        assert_eq!(
            replay(&owner, changed, Some(cursor), NonZeroU32::MIN).await,
            Err(DryerReplayError::WrongScope)
        );
    }
    for (wrong, error) in [
        (
            DryerInputCursor {
                version: 2,
                ..cursor
            },
            DryerReplayError::CursorVersion(2),
        ),
        (
            DryerInputCursor {
                history: id(99),
                ..cursor
            },
            DryerReplayError::DifferentHistory,
        ),
        (
            DryerInputCursor {
                timeline: id(99),
                ..cursor
            },
            DryerReplayError::DifferentHistory,
        ),
        (
            DryerInputCursor {
                position: 5,
                ..cursor
            },
            DryerReplayError::Ahead,
        ),
        (
            DryerInputCursor {
                position: u64::MAX,
                ..cursor
            },
            DryerReplayError::Ahead,
        ),
    ] {
        assert_eq!(
            replay(&owner, full, Some(wrong), NonZeroU32::MIN).await,
            Err(error)
        );
    }
}

async fn refuses_divergent_history_even_without_a_cursor(db: &Fixture) {
    let owner = db.active().await;
    commit(&owner, pair(), &trace()).await;
    let cursor = replay(&owner, scope(pair()), None, NonZeroU32::MAX)
        .await
        .unwrap()
        .next();
    db.change("update observation_owner set timeline = installation")
        .await;
    for after in [None, Some(cursor)] {
        assert_eq!(
            replay(&owner, scope(pair()), after, NonZeroU32::MIN).await,
            Err(DryerReplayError::DifferentHistory)
        );
    }
    let (writer, grant, held) = publisher(&owner, scope(pair()));
    assert_eq!(
        writer.submit(&grant, &held, trace()[0]).await,
        Err(DryerWriteError::Unavailable)
    );
}

async fn storage_failure_leaves_the_input_retryable(db: &Fixture) {
    let owner = db.active().await;
    let [zero, outage, ..] = trace();
    commit(&owner, pair(), &[zero]).await;
    let (writer, grant, held) = publisher(&owner, scope(pair()));
    let mut notices = owner.subscribe_dryer();
    let (issuer, access) = bind_dryer_reader(id(12));
    let reader = owner.dryer_reader(access);
    let (other, _) = bind_dryer_reader(id(12));
    db.change("alter table dryer_inputs rename to offline")
        .await;
    assert_eq!(
        reader
            .catch_up(&other.issue(scope(pair())), None, NonZeroU32::MIN)
            .await,
        Err(DryerReplayError::Forbidden)
    );
    assert_eq!(
        reader
            .catch_up(&issuer.issue(scope(pair())), None, NonZeroU32::MIN)
            .await,
        Err(DryerReplayError::Unavailable)
    );
    assert_eq!(
        writer.submit(&grant, &held, outage).await,
        Err(DryerWriteError::Unavailable)
    );
    assert_eq!(notices.try_recv(), Err(TryRecvError::Empty));
    db.change("alter table offline rename to dryer_inputs")
        .await;
    assert_eq!(writer.submit(&grant, &held, outage).await, Ok(Committed));
    assert_eq!(notices.try_recv(), Ok(pair()));
    assert_log(&owner, pair(), &[zero, outage]).await;
}

async fn missing_receipt_is_not_an_empty_tail_or_a_new_identity(db: &Fixture) {
    let owner = db.active().await;
    commit(&owner, pair(), &trace()).await;
    let tail = replay(&owner, scope(pair()), None, NonZeroU32::MAX)
        .await
        .unwrap()
        .next();
    db.change("delete from dryer_inputs where position = 2")
        .await;
    for after in [None, Some(tail)] {
        assert_eq!(
            replay(&owner, scope(pair()), after, NonZeroU32::MAX).await,
            Err(DryerReplayError::Gap)
        );
    }
    let (writer, grant, held) = publisher(&owner, scope(pair()));
    let mut notices = owner.subscribe_dryer();
    for row in [trace()[1], input(pair(), 90, 40, Some(0.0), None)] {
        assert_eq!(
            writer.submit(&grant, &held, row).await,
            Err(DryerWriteError::IdentityUnverifiable)
        );
    }
    assert_eq!(notices.try_recv(), Err(TryRecvError::Empty));
}

async fn unknown_record_version_refuses_the_whole_page(db: &Fixture) {
    let owner = db.active().await;
    commit(&owner, pair(), &trace()).await;
    db.change("update dryer_inputs set version = 2 where position = 2")
        .await;
    assert_eq!(
        replay(&owner, scope(pair()), None, NonZeroU32::MAX).await,
        Err(DryerReplayError::InputVersion(2))
    );
    let (writer, grant, held) = publisher(&owner, scope(pair()));
    assert_eq!(
        writer.submit(&grant, &held, trace()[1]).await,
        Err(DryerWriteError::IdentityUnverifiable)
    );
}

async fn power_only_never_borrows_counter_evidence(db: &Fixture) {
    let owner = db.active().await;
    let binding = power_only();
    let row = input(binding, 1, 12, Some(0.0), None);
    commit(&owner, binding, &[row]).await;
    let (writer, grant, held) = publisher(&owner, scope(binding));
    assert_eq!(writer.submit(&grant, &held, row).await, Ok(Duplicate));
    db.change("update dryer_inputs set kwh = 5.5").await;
    assert_eq!(
        replay(&owner, scope(binding), None, NonZeroU32::MAX).await,
        Err(DryerReplayError::Gap)
    );
}

macro_rules! both {
    ($($case:ident),+ $(,)?) => {
        mod sqlite {
            $(
                #[tokio::test]
                async fn $case() {
                    super::$case(&super::Fixture::Local(tempfile::tempdir().unwrap())).await;
                }
            )+
        }
        mod postgres {
            $(
                #[tokio::test]
                async fn $case() {
                    super::$case(&super::Fixture::Server(test_support::postgres().await)).await;
                }
            )+
        }
    };
}

both!(
    keeps_each_exact_assignment_separate,
    resumes_outage_reconnect_and_late_input_in_commit_order,
    filters_before_paging_and_projects_the_retained_floor,
    concurrent_retries_commit_and_notify_once,
    checks_grant_and_current_hold_before_receipts,
    source_replacement_fences_even_an_exact_retry,
    rejects_transplanted_and_invalid_checkpoints,
    refuses_divergent_history_even_without_a_cursor,
    storage_failure_leaves_the_input_retryable,
    missing_receipt_is_not_an_empty_tail_or_a_new_identity,
    unknown_record_version_refuses_the_whole_page,
    power_only_never_borrows_counter_evidence,
);

async fn blocked_by(pool: &sqlx::PgPool, blocker: i32) {
    loop {
        let waiting: bool = sqlx::query_scalar(
            "select exists(select 1 from pg_stat_activity where datname = current_database()
             and $1 = any(pg_blocking_pids(pid)))",
        )
        .bind(blocker)
        .fetch_one(pool)
        .await
        .unwrap();
        if waiting {
            return;
        }
    }
}

#[tokio::test]
async fn postgres_dropping_submit_keeps_the_binding_held_through_commit() {
    // Bound a broken test; the wait graph, not a delay, orders cancellation.
    const LIMIT: Duration = Duration::from_secs(5);
    let db = test_support::postgres().await;
    let owner = Observations::postgres(&db.url, history()).await.unwrap();
    let s = pair().power().series;
    owner.activate(s.source, None, s.generation).await.unwrap();
    let mut gate = db.pool.begin().await.unwrap();
    let pid = sqlx::query_scalar("select pg_backend_pid() from observation_sources for update")
        .fetch_one(&mut *gate)
        .await
        .unwrap();

    let edits = Arc::new(Mutex::new(()));
    let (source, access) = registration(pair());
    let held = hold(&source, &access, scope(pair()), edits.clone());
    let (producer, write) = bind_dryer_writer(&source);
    let grant = producer.issue(&held, scope(pair())).unwrap();
    let writer = owner.dryer_writer(write);
    let mut notices = owner.subscribe_dryer();
    let outage = trace()[1];
    let mut submission = writer.submit(&grant, &held, outage);
    tokio::select! {
        result = &mut submission => panic!("submission passed the source lock: {result:?}"),
        waited = tokio::time::timeout(LIMIT, blocked_by(&db.pool, pid)) => {
            waited.expect("the writer must wait at the source fence");
        }
    }
    drop(submission);
    drop(held);
    assert!(edits.try_lock().is_err());
    assert_eq!(notices.try_recv(), Err(TryRecvError::Empty));
    gate.commit().await.unwrap();

    let _edit = tokio::time::timeout(LIMIT, edits.lock())
        .await
        .expect("the owner releases the hold after commit");
    assert_log(&owner, pair(), &[outage]).await;
    assert_eq!(
        tokio::time::timeout(LIMIT, notices.recv()).await.unwrap(),
        Ok(pair())
    );
    assert_eq!(notices.try_recv(), Err(TryRecvError::Empty));
}
