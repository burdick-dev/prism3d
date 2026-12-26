use std::num::NonZeroU32;

use chrono::{DateTime, Utc};
use prism3d_contracts::observations::measurements_v1::{
    BindingScope, Capability, CoverageGap, Finite, GapReason, HistoryPoint, HistoryReader,
    MeasurementWriter, Observation, Quality, ReadError, ReadPurpose, Reading, ReplayError,
    ReplayReader, Resource, ResourceOwner, Series, TimeRange, WriteError, WriteOutcome,
    bind_producer, bind_reader,
};
use prism3d_contracts::snapshots_v1::History;
use prism3d_observations::{Observations, StartError};
use sqlx::{ConnectOptions, sqlite::SqliteConnectOptions};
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

fn series() -> Series {
    Series {
        source: id(3),
        generation: id(4),
        device: id(5),
        capability: Capability::Power,
        channel: id(6),
    }
}

fn at(nanos: u32) -> DateTime<Utc> {
    DateTime::from_timestamp(100, nanos).unwrap()
}

fn reading(n: u128, nanos: u32, watts: f64) -> Observation {
    Observation {
        series: series(),
        id: id(n),
        observed_at: at(nanos),
        reading: Reading::Available {
            value: Finite::new(watts).unwrap(),
            target: (watts != 0.0).then(|| Finite::new(125.25).unwrap()),
            quality: Quality::Measured,
        },
    }
}

fn place() -> BindingScope {
    BindingScope {
        series: series(),
        from: at(10),
        until: Some(at(30)),
        resource: Resource::Place(id(7)),
        revision: id(8),
    }
}

enum Fixture {
    Local(tempfile::TempDir),
    Server(test_support::Postgres),
}

impl Fixture {
    async fn open(&self, evidence: History) -> Result<Observations, StartError> {
        match self {
            Self::Local(dir) => Observations::sqlite(&dir.path().join("owner.db"), evidence).await,
            Self::Server(db) => Observations::postgres(&db.url, evidence).await,
        }
    }

    async fn change(&self, sql: &'static str) {
        match self {
            Self::Local(dir) => {
                let mut conn = SqliteConnectOptions::new()
                    .filename(dir.path().join("owner.db"))
                    .create_if_missing(true)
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

async fn writes(db: &Fixture) {
    let owner = db.open(history()).await.unwrap();
    let s = series();
    let (grant, access) = bind_producer(s);
    let writer = owner.writer(access);
    let mut notifications = owner.subscribe();
    let input = reading(9, 11, 0.0);
    let (other, _) = bind_producer(s);
    assert_eq!(
        writer.submit(&other, input).await,
        Err(WriteError::Forbidden)
    );
    assert_eq!(
        writer.submit(&grant, input).await,
        Err(WriteError::StaleSource)
    );
    owner.activate(s.source, None, s.generation).await.unwrap();
    let (a, b) = tokio::join!(writer.submit(&grant, input), writer.submit(&grant, input));
    use WriteOutcome::{Committed, Duplicate};
    assert!(matches!(
        (a.unwrap(), b.unwrap()),
        (Committed, Duplicate) | (Duplicate, Committed)
    ));
    assert_eq!(notifications.try_recv(), Ok(s));
    assert_eq!(
        writer.submit(&grant, reading(9, 12, 0.0)).await,
        Err(WriteError::Conflict)
    );
    assert_eq!(
        writer.submit(&grant, reading(9, 11, 1.0)).await,
        Err(WriteError::Conflict)
    );
    assert_eq!(
        notifications.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    );
}

async fn reconcile_replacement(db: &Fixture) {
    let s = series();
    let next = id(50);
    let owner = db.open(history()).await.unwrap();
    assert_eq!(owner.active_generation(s.source).await, Ok(None));
    owner.activate(s.source, None, s.generation).await.unwrap();
    assert_eq!(
        owner.active_generation(s.source).await,
        Ok(Some(s.generation))
    );
    owner
        .activate(s.source, Some(s.generation), next)
        .await
        .unwrap();
    // Restart before handing out a grant or writing the first new sample.
    drop(owner);
    let owner = db.open(history()).await.unwrap();
    for candidate in [next, id(51)] {
        assert_eq!(
            owner
                .activate(s.source, Some(s.generation), candidate)
                .await,
            Err(WriteError::StaleSource)
        );
        assert_eq!(owner.active_generation(s.source).await, Ok(Some(next)));
    }
    assert_eq!(owner.active_generation(id(52)).await, Ok(None));
}

async fn registration_failure(db: &Fixture) {
    let s = series();
    let owner = db.open(history()).await.unwrap();
    owner.activate(s.source, None, s.generation).await.unwrap();
    db.change("alter table observation_sources rename to offline")
        .await;
    assert_eq!(
        owner.active_generation(s.source).await,
        Err(ReadError::Unavailable)
    );
    db.change("alter table offline rename to observation_sources")
        .await;
    assert_eq!(
        owner.active_generation(s.source).await,
        Ok(Some(s.generation))
    );
}

async fn replacement(db: &Fixture) {
    let owner = db.open(history()).await.unwrap();
    let s = series();
    let (grant, access) = bind_producer(s);
    let writer = owner.writer(access);
    let input = reading(9, 11, 0.0);
    owner.activate(s.source, None, s.generation).await.unwrap();
    writer.submit(&grant, input).await.unwrap();
    let mut notifications = owner.subscribe();
    let next = id(50);
    assert_eq!(
        owner.activate(s.source, None, next).await,
        Err(WriteError::StaleSource)
    );
    let replaced = Observation {
        series: Series {
            generation: next,
            ..s
        },
        ..input
    };
    assert_eq!(
        writer.submit(&grant, replaced).await,
        Err(WriteError::Forbidden)
    );
    owner
        .activate(s.source, Some(s.generation), next)
        .await
        .unwrap();
    assert_eq!(
        owner.activate(s.source, Some(s.generation), id(51)).await,
        Err(WriteError::StaleSource)
    );
    assert_eq!(
        owner.activate(s.source, Some(next), s.generation).await,
        Err(WriteError::StaleSource)
    );
    assert_eq!(
        writer.submit(&grant, input).await,
        Err(WriteError::StaleSource)
    );
    assert_eq!(
        notifications.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    );
    let (new_grant, new_access) = bind_producer(replaced.series);
    assert_eq!(
        owner.writer(new_access).submit(&new_grant, replaced).await,
        Ok(WriteOutcome::Committed)
    );
    assert_eq!(notifications.try_recv(), Ok(replaced.series));
}

fn trace() -> [Observation; 6] {
    let mut estimated = reading(30, 22, 140.0);
    if let Reading::Available {
        ref mut quality, ..
    } = estimated.reading
    {
        *quality = Quality::Estimated;
    }
    [
        reading(10, 9, 70.0),
        reading(11, 10, 0.0),
        reading(12, 30, 99.0),
        Observation {
            reading: Reading::Unavailable,
            ..reading(13, 20, 0.0)
        },
        reading(14, 15, 90.0),
        estimated,
    ]
}

async fn ingest(db: &Fixture) {
    let owner = db.open(history()).await.unwrap();
    let s = series();
    owner.activate(s.source, None, s.generation).await.unwrap();
    let (grant, access) = bind_producer(s);
    let writer = owner.writer(access);
    // No router or subscribed receiver is present during ingestion.
    for input in trace() {
        assert_eq!(
            writer.submit(&grant, input).await,
            Ok(WriteOutcome::Committed)
        );
    }
    for changed in [
        Series {
            device: id(71),
            ..s
        },
        Series {
            channel: id(72),
            ..s
        },
        Series {
            capability: Capability::Temperature,
            ..s
        },
        Series {
            capability: Capability::FanSpeed,
            ..s
        },
        Series {
            capability: Capability::RelativeHumidity,
            ..s
        },
        Series {
            capability: Capability::Energy,
            ..s
        },
    ] {
        let (grant, access) = bind_producer(changed);
        let input = Observation {
            series: changed,
            ..reading(11, 25, 1.0)
        };
        assert_eq!(
            owner.writer(access).submit(&grant, input).await,
            Ok(WriteOutcome::Committed)
        );
    }
}

async fn scoped_history(db: &Fixture) {
    ingest(db).await;
    let owner = db.open(history()).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    let grant = issuer.issue(place(), ReadPurpose::History).unwrap();
    let [_, zero, _, unavailable, late, estimated] = trace();
    assert_eq!(
        reader.latest(&grant).await.unwrap().observation,
        Some(estimated)
    );
    let whole = TimeRange::new(at(10), at(30)).unwrap();
    let slice = reader
        .range(&grant, whole, NonZeroU32::new(5).unwrap())
        .await
        .unwrap();
    assert_eq!(
        slice.points,
        [zero, late, unavailable, estimated].map(HistoryPoint::Sample)
    );
    let summary = slice.summary.unwrap();
    assert_eq!(
        (
            summary.count.get(),
            summary.min.get(),
            summary.max.get(),
            summary.mean.get()
        ),
        (2, 0.0, 90.0, 45.0)
    );
    assert_eq!(
        slice.gaps,
        [CoverageGap {
            over: TimeRange::new(at(20), at(22)).unwrap(),
            reason: GapReason::Outage
        }]
    );
    let reduced = reader
        .range(&grant, whole, NonZeroU32::new(4).unwrap())
        .await
        .unwrap();
    assert_eq!(reduced.summary, slice.summary);
    assert_eq!(reduced.gaps, slice.gaps);
    assert_eq!(
        reduced.points,
        [
            HistoryPoint::Mean {
                over: TimeRange::new(at(10), at(16)).unwrap(),
                value: Finite::new(45.0).unwrap(),
                last_target: Finite::new(125.25),
            },
            HistoryPoint::Sample(unavailable),
            HistoryPoint::Sample(estimated),
        ]
    );
    assert_eq!(
        reader
            .range(&grant, whole, NonZeroU32::new(3).unwrap())
            .await,
        Err(ReadError::PointBudget)
    );
    let (producer, access) = bind_producer(series());
    let writer = owner.writer(access);
    assert_eq!(
        writer.submit(&producer, zero).await,
        Ok(WriteOutcome::Duplicate)
    );
    let last = Observation {
        id: id(80),
        observed_at: estimated.observed_at,
        ..unavailable
    };
    writer.submit(&producer, last).await.unwrap();
    assert_eq!(reader.latest(&grant).await.unwrap().observation, Some(last));
}

async fn denied(db: &Fixture) {
    let owner = db.open(history()).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    let grant = issuer.issue(place(), ReadPurpose::History).unwrap();
    assert_eq!(reader.latest(&grant).await.unwrap().observation, None);
    for range in [
        TimeRange::new(at(9), at(29)),
        TimeRange::new(at(10), at(31)),
    ] {
        assert_eq!(
            reader.range(&grant, range.unwrap(), NonZeroU32::MAX).await,
            Err(ReadError::Forbidden)
        );
    }
    let (untrusted, _) = bind_reader(ResourceOwner::Filament);
    let forged = untrusted.issue(place(), ReadPurpose::History).unwrap();
    assert_eq!(reader.latest(&forged).await, Err(ReadError::Forbidden));
    let recovery = issuer.issue(place(), ReadPurpose::Recovery).unwrap();
    assert_eq!(reader.latest(&recovery).await, Err(ReadError::Forbidden));
    assert_eq!(
        reader.catch_up(&grant, None, NonZeroU32::MIN).await,
        Err(ReplayError::Read(ReadError::Forbidden))
    );
    assert_eq!(
        reader
            .catch_up(&recovery, None, NonZeroU32::MIN)
            .await
            .unwrap()
            .next()
            .position,
        0
    );
}

async fn bounded_outage(db: &Fixture) {
    ingest(db).await;
    let owner = db.open(history()).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    let during = TimeRange::new(at(21), at(22)).unwrap();
    let grant = issuer.issue(place(), ReadPurpose::History).unwrap();
    let slice = reader.range(&grant, during, NonZeroU32::MIN).await.unwrap();
    assert!(slice.points.is_empty());
    assert_eq!(
        slice.gaps,
        [CoverageGap {
            over: during,
            reason: GapReason::Outage
        }]
    );

    // This reader cannot see the earlier outage marker.
    let later = BindingScope {
        from: at(21),
        ..place()
    };
    let restricted = issuer.issue(later, ReadPurpose::History).unwrap();
    let empty = reader
        .range(&restricted, during, NonZeroU32::MIN)
        .await
        .unwrap();
    assert!(empty.gaps.is_empty());
    assert!(empty.points.is_empty());
}

async fn database_loss(db: &Fixture) {
    ingest(db).await;
    let owner = db.open(history()).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    let grant = issuer.issue(place(), ReadPurpose::History).unwrap();
    let (permit, access) = bind_producer(series());
    let writer = owner.writer(access);
    let mut notices = owner.subscribe();
    db.change("alter table observations rename to offline")
        .await;
    assert_eq!(reader.latest(&grant).await, Err(ReadError::Unavailable));
    let recovery = issuer.issue(place(), ReadPurpose::Recovery).unwrap();
    assert_eq!(
        reader.catch_up(&recovery, None, NonZeroU32::MIN).await,
        Err(ReplayError::Read(ReadError::Unavailable))
    );
    let pending = reading(50, 20, 1.0);
    assert_eq!(
        writer.submit(&permit, pending).await,
        Err(WriteError::Unavailable)
    );
    assert_eq!(
        notices.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    );
    db.change("alter table offline rename to observations")
        .await;
    assert_eq!(
        writer.submit(&permit, pending).await,
        Ok(WriteOutcome::Committed)
    );
    assert_eq!(notices.try_recv(), Ok(series()));
    let reopened = db.open(history()).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let grant = issuer.issue(place(), ReadPurpose::Recovery).unwrap();
    let page = reopened
        .reader(access)
        .catch_up(&grant, None, NonZeroU32::MAX)
        .await
        .unwrap();
    assert_eq!(
        page.inputs().iter().map(|i| i.position).collect::<Vec<_>>(),
        [1, 2, 3, 4, 5]
    );
    assert_eq!(page.inputs().last().unwrap().observation, pending);
}

async fn replay(db: &Fixture) {
    ingest(db).await;
    let owner = db.open(history()).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    let grant = issuer.issue(place(), ReadPurpose::Recovery).unwrap();
    let first = reader
        .catch_up(&grant, None, NonZeroU32::new(2).unwrap())
        .await
        .unwrap();
    assert!(first.more());
    assert_eq!(first.next().position, 2);
    let [_, zero, _, unavailable, late, estimated] = trace();
    assert_eq!(first.inputs()[0].observation, zero);
    assert_eq!(first.inputs()[1].observation, unavailable);
    let second = reader
        .catch_up(&grant, Some(first.next()), NonZeroU32::MAX)
        .await
        .unwrap();
    assert!(!second.more());
    assert_eq!(second.next().position, 4);
    assert_eq!(second.inputs()[0].observation, late);
    assert_eq!(second.inputs()[1].observation, estimated);
    // The internal prefix includes two observations invisible to this binding.
    db.change("update observation_series set replay_floor=4 where tail=6")
        .await;
    assert_eq!(
        reader.catch_up(&grant, None, NonZeroU32::MIN).await,
        Err(ReplayError::Expired)
    );
    assert_eq!(
        reader
            .catch_up(&grant, Some(first.next()), NonZeroU32::MAX)
            .await,
        Ok(second)
    );
}

async fn missing_receipt(db: &Fixture) {
    ingest(db).await;
    let owner = db.open(history()).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    let grant = issuer.issue(place(), ReadPurpose::Recovery).unwrap();
    let cursor = reader
        .catch_up(&grant, None, NonZeroU32::MAX)
        .await
        .unwrap()
        .next();
    assert!(
        reader
            .catch_up(&grant, Some(cursor), NonZeroU32::MIN)
            .await
            .unwrap()
            .inputs()
            .is_empty()
    );
    db.change("delete from observations where position=5").await;
    assert_eq!(
        reader.catch_up(&grant, Some(cursor), NonZeroU32::MIN).await,
        Err(ReplayError::Gap)
    );
    let (permit, access) = bind_producer(series());
    let writer = owner.writer(access);
    let mut notices = owner.subscribe();
    assert_eq!(
        writer.submit(&permit, trace()[1]).await,
        Ok(WriteOutcome::Duplicate)
    );
    for input in [trace()[4], reading(99, 25, 0.0)] {
        assert_eq!(
            writer.submit(&permit, input).await,
            Err(WriteError::IdentityUnverifiable)
        );
    }
    assert_eq!(
        notices.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    );
}

async fn cursor_scope(db: &Fixture) {
    ingest(db).await;
    let owner = db.open(history()).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    let grant = issuer.issue(place(), ReadPurpose::Recovery).unwrap();
    let cursor = reader
        .catch_up(&grant, None, NonZeroU32::MAX)
        .await
        .unwrap()
        .next();
    let (machine, access) = bind_reader(ResourceOwner::Machines);
    let other = owner.reader(access);
    let narrower = BindingScope {
        resource: Resource::Machine(id(55)),
        from: at(21),
        until: None,
        ..place()
    };
    let alternate = machine.issue(narrower, ReadPurpose::Recovery).unwrap();
    assert_eq!(
        other
            .catch_up(&alternate, Some(cursor), NonZeroU32::MIN)
            .await,
        Err(ReplayError::WrongScope)
    );
    let other_page = other
        .catch_up(&alternate, None, NonZeroU32::MAX)
        .await
        .unwrap();
    assert_eq!(other_page.next().position, 2);
    assert_eq!(other_page.inputs()[0].observation, trace()[2]);
    assert_eq!(other_page.inputs()[1].observation, trace()[5]);
    let mut old = cursor;
    old.timeline = id(999);
    assert_eq!(
        reader.catch_up(&grant, Some(old), NonZeroU32::MIN).await,
        Err(ReplayError::DifferentHistory)
    );
    let mut ahead = cursor;
    ahead.position = u64::MAX;
    assert_eq!(
        reader.catch_up(&grant, Some(ahead), NonZeroU32::MIN).await,
        Err(ReplayError::Ahead)
    );
}

async fn admission(db: &Fixture) {
    let owner = db.open(history()).await.unwrap();
    let old = History {
        timeline: id(999),
        ..history()
    };
    assert!(matches!(
        db.open(old).await,
        Err(StartError::DifferentHistory)
    ));
    db.change("delete from observation_owner").await;
    assert!(matches!(
        db.open(history()).await,
        Err(StartError::DifferentHistory)
    ));
    db.change("create table peer_private (id integer)").await;
    assert!(matches!(
        db.open(history()).await,
        Err(StartError::NotDedicated)
    ));
    drop(owner);
}

async fn seed_measurements(db: &Fixture, version: i64) {
    let s = series();
    // Simulate the shipped schema, not a current database with tables removed.
    macro_rules! seed {
        ($conn:expr, $dir:literal) => {{
            sqlx::migrate!($dir)
                .run_to(version, &mut *$conn)
                .await
                .unwrap();
            sqlx::query("insert into observation_owner values (1, $1, $2)")
                .bind(Uuid::from(history().installation))
                .bind(Uuid::from(history().timeline))
                .execute(&mut *$conn)
                .await
                .unwrap();
            sqlx::query("insert into observation_sources values ($1, $2, true)")
                .bind(Uuid::from(s.source))
                .bind(Uuid::from(s.generation))
                .execute(&mut *$conn)
                .await
                .unwrap();
        }};
    }
    match db {
        Fixture::Local(dir) => {
            let mut conn = SqliteConnectOptions::new()
                .filename(dir.path().join("owner.db"))
                .create_if_missing(true)
                .connect()
                .await
                .unwrap();
            seed!(&mut conn, "./migrations/sqlite");
        }
        Fixture::Server(db) => {
            let mut conn = db.pool.acquire().await.unwrap();
            seed!(conn, "./migrations/postgres");
        }
    }
}

async fn upgrade(db: &Fixture) {
    seed_measurements(db, 1).await;
    let s = series();
    let foreign = History {
        timeline: id(909),
        ..history()
    };
    assert!(matches!(
        db.open(foreign).await,
        Err(StartError::DifferentHistory)
    ));
    let upgraded = db.open(history()).await.unwrap();
    assert_eq!(
        upgraded.active_generation(s.source).await,
        Ok(Some(s.generation))
    );
    drop(upgraded);
    db.change("drop table dryer_inputs").await;
    db.change("drop table dryer_streams").await;
    assert!(matches!(
        db.open(history()).await,
        Err(StartError::DifferentHistory)
    ));
}

async fn missing_table(db: &Fixture) {
    drop(db.open(history()).await.unwrap());
    db.change("drop table observations").await;
    assert!(matches!(
        db.open(history()).await,
        Err(StartError::DifferentHistory)
    ));
}

async fn divergent_history(db: &Fixture) {
    ingest(db).await;
    let owner = db.open(history()).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    let grant = issuer.issue(place(), ReadPurpose::Recovery).unwrap();
    let cursor = reader
        .catch_up(&grant, None, NonZeroU32::MAX)
        .await
        .unwrap()
        .next();
    // The journal still has the exact same positions, but now belongs to a
    // different timeline. Neither an old handle nor an old cursor can resume.
    db.change("update observation_owner set timeline = installation")
        .await;
    for after in [Some(cursor), None] {
        assert_eq!(
            reader.catch_up(&grant, after, NonZeroU32::MAX).await,
            Err(ReplayError::DifferentHistory)
        );
    }
    let rotated = History {
        timeline: id(1),
        ..history()
    };
    let reopened = db.open(rotated).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let fresh = reopened.reader(access);
    let grant = issuer.issue(place(), ReadPurpose::Recovery).unwrap();
    assert_eq!(
        fresh.catch_up(&grant, Some(cursor), NonZeroU32::MAX).await,
        Err(ReplayError::DifferentHistory)
    );
    let page = fresh.catch_up(&grant, None, NonZeroU32::MAX).await.unwrap();
    assert_eq!(page.next().position, cursor.position);
    assert_ne!(page.next().timeline, cursor.timeline);
}

async fn missing_lineage(db: &Fixture) {
    ingest(db).await;
    let owner = db.open(history()).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    let grant = issuer.issue(place(), ReadPurpose::History).unwrap();
    let recovery = issuer.issue(place(), ReadPurpose::Recovery).unwrap();
    let mut notices = owner.subscribe();
    db.change("delete from observation_owner").await;
    assert_eq!(reader.latest(&grant).await, Err(ReadError::Unavailable));
    let range = TimeRange::new(at(10), at(30)).unwrap();
    assert_eq!(
        reader.range(&grant, range, NonZeroU32::MAX).await,
        Err(ReadError::Unavailable)
    );
    assert_eq!(
        reader.catch_up(&recovery, None, NonZeroU32::MAX).await,
        Err(ReplayError::DifferentHistory)
    );
    let (permit, access) = bind_producer(series());
    let writer = owner.writer(access);
    assert_eq!(
        writer.submit(&permit, reading(55, 25, 1.0)).await,
        Err(WriteError::Unavailable)
    );
    assert_eq!(
        owner.active_generation(series().source).await,
        Err(ReadError::Unavailable)
    );
    assert_eq!(
        owner
            .activate(series().source, Some(series().generation), id(99))
            .await,
        Err(WriteError::Unavailable)
    );
    assert_eq!(
        notices.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    );
}

async fn blocked_by(pool: &sqlx::PgPool, blocker: i32) -> i32 {
    // Bound a broken test, not the ordering: PostgreSQL's wait graph is the barrier.
    const LIMIT: std::time::Duration = std::time::Duration::from_secs(5);
    tokio::time::timeout(LIMIT, async {
        loop {
            let waiting = sqlx::query_scalar(
                "select pid from pg_stat_activity where datname = current_database()
                 and $1 = any(pg_blocking_pids(pid))",
            )
            .bind(blocker)
            .fetch_optional(pool)
            .await
            .unwrap();
            if let Some(pid) = waiting {
                return pid;
            }
        }
    })
    .await
    .expect("expected a blocked database session")
}

#[tokio::test]
async fn postgres_holds_lineage_through_measurement_commit() {
    let db = test_support::postgres().await;
    let owner = Observations::postgres(&db.url, history()).await.unwrap();
    let s = series();
    owner.activate(s.source, None, s.generation).await.unwrap();

    // Submission checks lineage before updating the source. Hold the source
    // so the write is paused between checking lineage and inserting its row.
    let mut gate = db.pool.begin().await.unwrap();
    let gate_pid =
        sqlx::query_scalar("select pg_backend_pid() from observation_sources for update")
            .fetch_one(&mut *gate)
            .await
            .unwrap();
    let (grant, access) = bind_producer(s);
    let writer = owner.writer(access);
    let mut submission = writer.submit(&grant, reading(55, 25, 1.0));
    let writer_pid = tokio::select! {
        result = &mut submission => panic!("submission passed the source lock: {result:?}"),
        pid = blocked_by(&db.pool, gate_pid) => pid,
    };

    let mut replacement = db.pool.acquire().await.unwrap();
    let replacement_pid: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *replacement)
        .await
        .unwrap();
    let rotate = sqlx::query("update observation_owner set timeline = installation")
        .execute(&mut *replacement);
    tokio::pin!(rotate);
    tokio::select! {
        result = &mut rotate => panic!("rotation passed an active writer: {result:?}"),
        pid = blocked_by(&db.pool, writer_pid) => assert_eq!(pid, replacement_pid),
    }
    gate.commit().await.unwrap();
    let (submitted, rotated) = tokio::join!(submission, rotate);
    assert_eq!(submitted, Ok(WriteOutcome::Committed));
    assert_eq!(rotated.unwrap().rows_affected(), 1);
    assert_eq!(
        writer.submit(&grant, reading(56, 26, 2.0)).await,
        Err(WriteError::Unavailable)
    );
}

macro_rules! both {
    ($test:ident, $sqlite:ident, $postgres:ident) => {
        #[tokio::test]
        async fn $sqlite() {
            $test(&Fixture::Local(tempfile::tempdir().unwrap())).await;
        }
        #[tokio::test]
        async fn $postgres() {
            $test(&Fixture::Server(test_support::postgres().await)).await;
        }
    };
}

#[path = "measurements/graph.rs"]
mod graph;
#[path = "measurements/retention.rs"]
mod retention;

both!(writes, sqlite_fences_retries, postgres_fences_retries);
both!(
    upgrade,
    sqlite_upgrades_measurements,
    postgres_upgrades_measurements
);
both!(
    divergent_history,
    sqlite_rejects_old_timeline,
    postgres_rejects_old_timeline
);
both!(
    missing_lineage,
    sqlite_requires_lineage,
    postgres_requires_lineage
);
both!(
    reconcile_replacement,
    sqlite_reconciles_replacement,
    postgres_reconciles_replacement
);
both!(
    registration_failure,
    sqlite_registration_unavailable,
    postgres_registration_unavailable
);
both!(
    replacement,
    sqlite_fences_replacement,
    postgres_fences_replacement
);
both!(
    denied,
    sqlite_denies_wrong_scope,
    postgres_denies_wrong_scope
);
both!(cursor_scope, sqlite_scopes_cursors, postgres_scopes_cursors);
both!(
    bounded_outage,
    sqlite_outage_at_range_start,
    postgres_outage_at_range_start
);
both!(
    database_loss,
    sqlite_retry_after_write_failure,
    postgres_retry_after_write_failure
);
both!(
    missing_table,
    sqlite_refuses_missing_table,
    postgres_refuses_missing_table
);
both!(
    scoped_history,
    sqlite_authorized_ranges,
    postgres_authorized_ranges
);
both!(
    replay,
    sqlite_recovers_scoped_order,
    postgres_recovers_scoped_order
);
both!(missing_receipt, sqlite_refuses_gaps, postgres_refuses_gaps);
both!(
    admission,
    sqlite_rejects_wrong_owner,
    postgres_rejects_wrong_owner
);

#[tokio::test]
async fn postgres_requires_a_named_database() {
    for url in [
        "sqlite://test.db",
        "postgres://localhost/",
        "postgres://localhost/example?dbname=",
    ] {
        assert!(matches!(
            Observations::postgres(url, history()).await,
            Err(StartError::PostgresUrl)
        ));
    }
}
