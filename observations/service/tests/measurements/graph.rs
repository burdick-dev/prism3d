use super::*;
use chrono::TimeDelta;

fn minute(n: i64) -> DateTime<Utc> {
    at(0) + TimeDelta::minutes(n)
}

fn window(start: u32, end: u32) -> TimeRange {
    TimeRange::new(at(start), at(end)).unwrap()
}

// Fill the indexed journal in batches: the writer verifies the entire
// receipt prefix on each submission, which is not the read under test.
async fn dense_journal(db: &Fixture, owner: &Observations) -> Series {
    let heater = Series {
        capability: Capability::Temperature,
        ..series()
    };
    owner
        .activate(heater.source, None, heater.generation)
        .await
        .unwrap();
    let (grant, access) = bind_producer(heater);
    let first = Observation {
        series: heater,
        ..reading(1, 0, 20.0)
    };
    owner.writer(access).submit(&grant, first).await.unwrap();

    macro_rules! fill {
        ($conn:expr) => {{
            let conn = $conn;
            let (key,): (Uuid,) = sqlx::query_as("select id from observation_series")
                .fetch_one(&mut *conn).await.unwrap();
            for batch in (1..16_385_u32).step_by(512) {
                let mut insert = sqlx::QueryBuilder::new(
                    "insert into observations (series_id,position,observation_id,observed_seconds,nanos,quality,value,target) "
                );
                insert.push_values(batch..batch+512, |mut entry, n| {
                    let value = match n {
                        10_079 => 300.0,
                        10_080 => 900.0,
                        _ => 160.0,
                    };
                    entry.push_bind(key)
                        .push_bind(i64::from(n+1))
                        .push_bind(Uuid::from_u128(u128::from(n+1)))
                        .push_bind(minute(i64::from(n)).timestamp())
                        .push("0").push("'measured'").push_bind(value)
                        .push_bind((n == 26).then_some(200.0));
                });
                insert.build().execute(&mut *conn).await.unwrap();
            }
            sqlx::query("update observation_series set tail=16385")
                .execute(&mut *conn).await.unwrap();
        }};
    }
    match db {
        Fixture::Local(dir) => {
            let mut conn = SqliteConnectOptions::new()
                .filename(dir.path().join("owner.db"))
                .connect()
                .await
                .unwrap();
            fill!(&mut conn);
        }
        Fixture::Server(db) => fill!(&mut *db.pool.acquire().await.unwrap()),
    }
    heater
}

async fn week(db: &Fixture) {
    let owner = db.open(history()).await.unwrap();
    let heater = dense_journal(db, &owner).await;
    drop(owner);
    let owner = db.open(history()).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Machines);
    let reader = owner.reader(access);
    let scope = BindingScope {
        resource: Resource::Machine(id(22)),
        series: heater,
        from: minute(0),
        until: None,
        ..place()
    };
    let grant = issuer.issue(scope, ReadPurpose::History).unwrap();
    let week = TimeRange::new(minute(0), minute(10_080)).unwrap();
    let graph = reader
        .range(&grant, week, NonZeroU32::new(360).unwrap())
        .await
        .unwrap();
    assert_eq!(graph.points.len(), 360);
    assert!(graph.gaps.is_empty());
    let stats = graph.summary.unwrap();
    assert_eq!(
        (
            stats.count.get(),
            stats.min.get(),
            stats.max.get(),
            stats.mean.get()
        ),
        (10_080, 20.0, 300.0, 160.0)
    );
    assert_eq!(
        graph.points[0],
        HistoryPoint::Mean {
            over: TimeRange::new(minute(0), minute(27) + TimeDelta::nanoseconds(1)).unwrap(),
            value: Finite::new(155.0).unwrap(),
            last_target: Finite::new(200.0),
        }
    );
    assert_eq!(
        graph.points[359],
        HistoryPoint::Mean {
            over: TimeRange::new(minute(10_052), minute(10_079) + TimeDelta::nanoseconds(1))
                .unwrap(),
            value: Finite::new(165.0).unwrap(),
            last_target: None,
        }
    );

    let over = TimeRange::new(minute(0), minute(16_385)).unwrap();
    assert_eq!(
        reader.range(&grant, over, NonZeroU32::MAX).await,
        Err(ReadError::PointBudget)
    );
    let at_limit = TimeRange::new(minute(0), minute(16_384)).unwrap();
    let full = reader
        .range(&grant, at_limit, NonZeroU32::MAX)
        .await
        .unwrap();
    assert_eq!(full.points.len(), 4096);
    assert_eq!(full.summary.unwrap().count.get(), 16_384);
    let recovery = issuer.issue(scope, ReadPurpose::Recovery).unwrap();
    let raw = reader
        .catch_up(&recovery, None, NonZeroU32::MAX)
        .await
        .unwrap();
    assert_eq!(raw.inputs().len(), 4096);
    assert_eq!(
        raw.inputs()[0].observation,
        Observation {
            series: heater,
            ..reading(1, 0, 20.0)
        }
    );
    assert!(raw.more());
}

async fn retained_week(db: &Fixture) {
    let owner = db.open(history()).await.unwrap();
    let heater = dense_journal(db, &owner).await;
    let scope = BindingScope {
        resource: Resource::Machine(id(22)),
        series: heater,
        from: minute(0),
        until: None,
        ..place()
    };
    // Keep the last week. Expired rows must not consume the 16,384-input
    // query limit, and the expiry gap needs its own display slot.
    owner
        .expire_graph(
            scope.into(),
            prism3d_observations::GraphExpiry::Before(minute(6_305)),
        )
        .await
        .unwrap();
    drop(owner);
    let owner = db.open(history()).await.unwrap();
    let (issuer, access) = bind_reader(ResourceOwner::Machines);
    let grant = issuer.issue(scope, ReadPurpose::History).unwrap();
    let range = TimeRange::new(minute(0), minute(16_385)).unwrap();
    let graph = owner
        .reader(access)
        .range(&grant, range, NonZeroU32::new(361).unwrap())
        .await
        .unwrap();
    assert_eq!(graph.points.len(), 360);
    assert_eq!(
        graph.gaps,
        [CoverageGap {
            over: TimeRange::new(minute(0), minute(6_305)).unwrap(),
            reason: GapReason::Expired,
        }]
    );
    let stats = graph.summary.unwrap();
    assert_eq!(
        (stats.count.get(), stats.min.get(), stats.max.get()),
        (10_080, 160.0, 900.0)
    );
    assert_eq!(
        graph.points[0],
        HistoryPoint::Mean {
            over: TimeRange::new(minute(6_305), minute(6_332) + TimeDelta::nanoseconds(1)).unwrap(),
            value: Finite::new(160.0).unwrap(),
            last_target: None,
        }
    );
}

both!(
    retained_week,
    sqlite_expires_before_reduction,
    postgres_expires_before_reduction
);

fn down(n: u32) -> Observation {
    Observation {
        reading: Reading::Unavailable,
        ..reading(n.into(), n, 0.0)
    }
}

fn estimate() -> Observation {
    Observation {
        reading: Reading::Available {
            value: Finite::new(999.0).unwrap(),
            target: None,
            quality: Quality::Estimated,
        },
        ..reading(17, 17, 0.0)
    }
}

async fn record_interruptions(owner: &Observations) {
    let (permit, access) = bind_producer(series());
    let writer = owner.writer(access);
    owner
        .activate(series().source, None, series().generation)
        .await
        .unwrap();
    for row in [
        reading(9, 9, 900.0),
        down(10),
        reading(16, 16, 0.0),
        reading(12, 12, 3.0),
        reading(14, 14, 9.0),
        estimate(),
        down(18),
        reading(22, 22, 10.0),
        reading(24, 24, 18.0),
        down(26),
        reading(28, 28, 800.0),
    ] {
        writer.submit(&permit, row).await.unwrap();
    }
}

async fn interrupted(db: &Fixture) {
    let owner = db.open(history()).await.unwrap();
    record_interruptions(&owner).await;
    let (issuer, access) = bind_reader(ResourceOwner::Filament);
    let reader = owner.reader(access);
    let grant = issuer.issue(place(), ReadPurpose::History).unwrap();
    let range = window(11, 28);
    assert_eq!(
        reader
            .range(&grant, range, NonZeroU32::new(7).unwrap())
            .await,
        Err(ReadError::PointBudget)
    );
    let slice = reader
        .range(&grant, range, NonZeroU32::new(8).unwrap())
        .await
        .unwrap();
    assert_eq!(
        slice.gaps,
        [window(11, 12), window(18, 22), window(26, 28)].map(|over| CoverageGap {
            over,
            reason: GapReason::Outage
        })
    );
    assert_eq!(
        slice.points,
        [
            HistoryPoint::Mean {
                over: window(12, 17),
                value: Finite::new(4.0).unwrap(),
                last_target: Finite::new(125.25)
            },
            HistoryPoint::Sample(estimate()),
            HistoryPoint::Sample(down(18)),
            HistoryPoint::Mean {
                over: window(22, 25),
                value: Finite::new(14.0).unwrap(),
                last_target: Finite::new(125.25)
            },
            HistoryPoint::Sample(down(26)),
        ]
    );
    let stats = slice.summary.unwrap();
    assert_eq!(
        (
            stats.count.get(),
            stats.min.get(),
            stats.max.get(),
            stats.mean.get()
        ),
        (5, 0.0, 18.0, 8.0)
    );
    let restricted = issuer
        .issue(
            BindingScope {
                from: at(11),
                until: Some(at(28)),
                ..place()
            },
            ReadPurpose::History,
        )
        .unwrap();
    let later = reader
        .range(&restricted, range, NonZeroU32::new(7).unwrap())
        .await
        .unwrap();
    assert_eq!(later.points, slice.points);
    assert_eq!(later.gaps, slice.gaps[1..]);
    assert_eq!(later.summary, slice.summary);
}

async fn silence(db: &Fixture) {
    let owner = db.open(history()).await.unwrap();
    let heater = Series {
        capability: Capability::Temperature,
        ..series()
    };
    owner
        .activate(heater.source, None, heater.generation)
        .await
        .unwrap();
    let (permit, access) = bind_producer(heater);
    let writer = owner.writer(access);
    let start = minute(0);
    let boundary = start + TimeDelta::seconds(150);
    let resumed = start + TimeDelta::days(2);
    let last = resumed + TimeDelta::seconds(60);
    for (id, observed_at, value) in [
        (1, start, 20.0),
        (2, boundary, 40.0),
        (3, resumed, 100.0),
        (4, last, 120.0),
    ] {
        let row = Observation {
            series: heater,
            observed_at,
            ..reading(id, 0, value)
        };
        writer.submit(&permit, row).await.unwrap();
    }
    let (issuer, access) = bind_reader(ResourceOwner::Machines);
    let scope = BindingScope {
        resource: Resource::Machine(id(22)),
        series: heater,
        from: start,
        until: None,
        ..place()
    };
    let grant = issuer.issue(scope, ReadPurpose::History).unwrap();
    let reader = owner.reader(access);
    let tick = TimeDelta::nanoseconds(1);
    let range = TimeRange::new(start, last + tick).unwrap();
    assert_eq!(
        reader.range(&grant, range, NonZeroU32::MIN).await,
        Err(ReadError::PointBudget)
    );
    let graph = reader
        .range(&grant, range, NonZeroU32::new(2).unwrap())
        .await
        .unwrap();
    assert!(graph.gaps.is_empty());
    assert_eq!(
        graph.points,
        [
            HistoryPoint::Mean {
                over: TimeRange::new(start, boundary + tick).unwrap(),
                value: Finite::new(30.0).unwrap(),
                last_target: Finite::new(125.25),
            },
            HistoryPoint::Mean {
                over: TimeRange::new(resumed, last + tick).unwrap(),
                value: Finite::new(110.0).unwrap(),
                last_target: Finite::new(125.25),
            }
        ]
    );
    assert_eq!(graph.summary.unwrap().mean.get(), 70.0);
}

both!(
    silence,
    sqlite_preserves_silence,
    postgres_preserves_silence
);
both!(week, sqlite_reduces_a_week, postgres_reduces_a_week);
both!(
    interrupted,
    sqlite_reserves_outages_and_estimates,
    postgres_reserves_outages_and_estimates
);
