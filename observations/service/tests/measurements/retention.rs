use super::*;
use prism3d_observations::GraphExpiry;
use tokio::sync::broadcast::error::TryRecvError;

fn window(from: u32, until: u32) -> TimeRange {
    TimeRange::new(at(from), at(until)).unwrap()
}

fn expired(from: u32, until: u32) -> CoverageGap {
    CoverageGap {
        over: window(from, until),
        reason: GapReason::Expired,
    }
}

async fn expiry(db: &Fixture) {
    ingest(db).await;
    let owner = db.open(history()).await.unwrap();
    let mut hints = owner.subscribe_expiry();
    let binding = place().into();
    for n in [11, 15] {
        owner
            .expire_graph(binding, GraphExpiry::Before(at(n)))
            .await
            .unwrap();
        assert_eq!(hints.try_recv(), Ok(binding));
    }
    for n in [15, 10] {
        owner
            .expire_graph(binding, GraphExpiry::Before(at(n)))
            .await
            .unwrap();
    }
    assert_eq!(hints.try_recv(), Err(TryRecvError::Empty));
    drop(owner);

    let owner = db.open(history()).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    let grant = issuer.issue(place(), ReadPurpose::History).unwrap();
    let slice = reader
        .range(&grant, window(10, 30), NonZeroU32::MAX)
        .await
        .unwrap();
    let [_, _, _, down, kept, estimate] = trace();
    assert_eq!(
        slice.points,
        [kept, down, estimate].map(HistoryPoint::Sample)
    );
    assert_eq!(
        slice.gaps,
        [
            expired(10, 15),
            CoverageGap {
                over: window(20, 22),
                reason: GapReason::Outage
            },
        ]
    );
    let stats = slice.summary.unwrap();
    assert_eq!((stats.count.get(), stats.mean.get()), (1, 90.0));
    assert_eq!(
        reader.range(&grant, window(10, 16), NonZeroU32::MIN).await,
        Err(ReadError::PointBudget)
    );
    assert_eq!(
        reader
            .range(&grant, window(11, 14), NonZeroU32::MIN)
            .await
            .unwrap()
            .gaps,
        [expired(11, 14)]
    );
    assert_eq!(
        reader.range(&grant, window(9, 14), NonZeroU32::MAX).await,
        Err(ReadError::Forbidden)
    );
}

async fn shared_meter(db: &Fixture) {
    ingest(db).await;
    let owner = db.open(history()).await.unwrap();
    let key = place().into();
    owner.expire_graph(key, GraphExpiry::Clear).await.unwrap();
    let mut hints = owner.subscribe_expiry();
    for expiry in [GraphExpiry::Before(at(20)), GraphExpiry::Clear] {
        owner.expire_graph(key, expiry).await.unwrap();
    }
    assert_eq!(hints.try_recv(), Err(TryRecvError::Empty));
    let (producer, access) = bind_producer(series());
    let writer = owner.writer(access);
    let fresh = reading(201, 29, 12.0);
    assert_eq!(
        writer.submit(&producer, fresh).await,
        Ok(WriteOutcome::Committed)
    );
    assert_eq!(
        writer.submit(&producer, trace()[1]).await,
        Ok(WriteOutcome::Duplicate)
    );
    cleared_binding(&owner, fresh).await;
    other_bindings(&owner, fresh).await;
}

async fn cleared_binding(owner: &Observations, fresh: Observation) {
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    let grant = issuer.issue(place(), ReadPurpose::History).unwrap();
    assert_eq!(reader.latest(&grant).await.unwrap().observation, None);
    let slice = reader
        .range(&grant, window(10, 30), NonZeroU32::MIN)
        .await
        .unwrap();
    assert!(slice.points.is_empty());
    assert_eq!(slice.summary, None);
    assert_eq!(slice.gaps, [expired(10, 30)]);
    let recovery = issuer.issue(place(), ReadPurpose::Recovery).unwrap();
    let page = reader
        .catch_up(&recovery, None, NonZeroU32::MAX)
        .await
        .unwrap();
    assert_eq!(page.next().position, 5);
    assert_eq!(page.inputs()[1].observation.reading, Reading::Unavailable);
    assert_eq!(page.inputs()[4].observation, fresh);
}

async fn other_bindings(owner: &Observations, fresh: Observation) {
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    for scope in [
        BindingScope {
            resource: Resource::Place(id(99)),
            ..place()
        },
        BindingScope {
            revision: id(99),
            ..place()
        },
    ] {
        let other = issuer.issue(scope, ReadPurpose::History).unwrap();
        assert_eq!(
            reader.latest(&other).await.unwrap().observation,
            Some(fresh)
        );
    }
    let (issuer, access) = bind_reader(ResourceOwner::Machines);
    let machine = BindingScope {
        resource: Resource::Machine(id(7)),
        ..place()
    };
    let other = issuer.issue(machine, ReadPurpose::History).unwrap();
    assert_eq!(
        owner
            .reader(access)
            .latest(&other)
            .await
            .unwrap()
            .observation,
        Some(fresh)
    );
}

async fn late(db: &Fixture) {
    let owner = db.open(history()).await.unwrap();
    owner
        .expire_graph(place().into(), GraphExpiry::Before(at(21)))
        .await
        .unwrap();
    drop(owner);
    // The first write for this series is already outside the graph window.
    ingest(db).await;
    let owner = db.open(history()).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    let scope = BindingScope {
        from: at(20),
        ..place()
    };
    let grant = issuer.issue(scope, ReadPurpose::History).unwrap();
    let slice = reader
        .range(&grant, window(20, 25), NonZeroU32::MAX)
        .await
        .unwrap();
    assert_eq!(slice.gaps, [expired(20, 21)]);
    assert_eq!(slice.points, [HistoryPoint::Sample(trace()[5])]);
    let after = reader
        .range(&grant, window(21, 25), NonZeroU32::MIN)
        .await
        .unwrap();
    assert!(after.gaps.is_empty());
    let narrow = issuer
        .issue(
            BindingScope {
                until: Some(at(21)),
                ..scope
            },
            ReadPurpose::History,
        )
        .unwrap();
    assert_eq!(reader.latest(&narrow).await.unwrap().observation, None);
    let peer = BindingScope {
        series: Series {
            channel: id(72),
            ..series()
        },
        ..place()
    };
    owner
        .expire_graph(place().into(), GraphExpiry::Clear)
        .await
        .unwrap();
    let other = issuer.issue(peer, ReadPurpose::History).unwrap();
    assert_eq!(
        reader
            .latest(&other)
            .await
            .unwrap()
            .observation
            .unwrap()
            .observed_at,
        at(25)
    );
}

async fn upgrade_and_loss(db: &Fixture) {
    seed_measurements(db, 2).await;
    let owner = db.open(history()).await.unwrap();
    assert_eq!(
        owner.active_generation(series().source).await,
        Ok(Some(series().generation))
    );
    owner
        .expire_graph(place().into(), GraphExpiry::Before(at(15)))
        .await
        .unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    let grant = issuer.issue(place(), ReadPurpose::History).unwrap();
    let mut hints = owner.subscribe_expiry();
    db.change("update graph_retention set keep_seconds = 9223372036854775807")
        .await;
    assert_eq!(reader.latest(&grant).await, Err(ReadError::Unavailable));
    db.change("drop table graph_retention").await;
    assert_eq!(
        owner.expire_graph(place().into(), GraphExpiry::Clear).await,
        Err(WriteError::Unavailable)
    );
    assert_eq!(hints.try_recv(), Err(TryRecvError::Empty));
    assert_eq!(reader.latest(&grant).await, Err(ReadError::Unavailable));
    assert_eq!(
        reader.range(&grant, window(10, 30), NonZeroU32::MAX).await,
        Err(ReadError::Unavailable)
    );
    assert!(matches!(
        db.open(history()).await,
        Err(StartError::DifferentHistory)
    ));
}

async fn retry_after_failure(db: &Fixture) {
    ingest(db).await;
    let owner = db.open(history()).await.unwrap();
    let mut hints = owner.subscribe_expiry();
    let key = place().into();
    let expiry = GraphExpiry::Before(at(15));
    db.change("alter table graph_retention rename to offline_retention")
        .await;
    assert_eq!(
        owner.expire_graph(key, expiry).await,
        Err(WriteError::Unavailable)
    );
    assert_eq!(hints.try_recv(), Err(TryRecvError::Empty));
    db.change("alter table offline_retention rename to graph_retention")
        .await;

    owner.expire_graph(key, expiry).await.unwrap();
    assert_eq!(hints.try_recv(), Ok(key));
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let grant = issuer.issue(place(), ReadPurpose::History).unwrap();
    let slice = owner
        .reader(access)
        .range(&grant, window(10, 16), NonZeroU32::MAX)
        .await
        .unwrap();
    assert_eq!(slice.gaps, [expired(10, 15)]);
    assert_eq!(slice.points, [HistoryPoint::Sample(trace()[4])]);
    owner.expire_graph(key, expiry).await.unwrap();
    assert_eq!(hints.try_recv(), Err(TryRecvError::Empty));
}

async fn racing_maintenance(db: &Fixture) {
    ingest(db).await;
    let owner = db.open(history()).await.unwrap();
    let key = place().into();
    let (a, b) = tokio::join!(
        owner.expire_graph(key, GraphExpiry::Before(at(12))),
        owner.expire_graph(key, GraphExpiry::Before(at(19))),
    );
    a.unwrap();
    b.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let grant = issuer.issue(place(), ReadPurpose::History).unwrap();
    let reader = owner.reader(access);
    let slice = reader
        .range(&grant, window(10, 20), NonZeroU32::MIN)
        .await
        .unwrap();
    assert_eq!(slice.gaps, [expired(10, 19)]);
    let (a, b) = tokio::join!(
        owner.expire_graph(key, GraphExpiry::Clear),
        owner.expire_graph(key, GraphExpiry::Before(at(20))),
    );
    a.unwrap();
    b.unwrap();
    assert_eq!(reader.latest(&grant).await.unwrap().observation, None);
}

both!(
    retry_after_failure,
    sqlite_retries_failed_expiry,
    postgres_retries_failed_expiry
);
both!(
    racing_maintenance,
    sqlite_expiry_only_advances,
    postgres_expiry_only_advances
);
both!(expiry, sqlite_expires_prefix, postgres_expires_prefix);
both!(
    shared_meter,
    sqlite_clears_one_graph,
    postgres_clears_one_graph
);
both!(
    late,
    sqlite_excludes_expired_outage,
    postgres_excludes_expired_outage
);
both!(
    upgrade_and_loss,
    sqlite_preserves_graph_schema,
    postgres_preserves_graph_schema
);
