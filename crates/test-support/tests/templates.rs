//! Disposable #790 experiment only. No administrative connection to a source is retained.

use std::time::{Duration, Instant};

use sqlx::PgPool;
use test_support::{Baseline, Postgres, host_database, machines_database, postgres};

mod comparison;

async fn prepare(admin: &PgPool, owner: Baseline) -> Postgres {
    let start = Instant::now();
    let database = match owner {
        Baseline::Host => host_database().await,
        Baseline::Machines => machines_database().await,
        Baseline::Filament => comparison::inventory().await,
    };
    let name: String = sqlx::query_scalar("select current_database()::text")
        .fetch_one(&database.pool)
        .await
        .unwrap();
    let id = name.strip_prefix("test_").unwrap();
    assert!(id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()));
    database.pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "alter database {name} allow_connections false"
    )))
    .execute(admin)
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while sqlx::query_scalar::<_, bool>(
            "select exists(select from pg_stat_activity where datname=$1)",
        )
        .bind(&name)
        .fetch_one(admin)
        .await
        .unwrap()
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "alter database {name} rename to bench_{owner:?}"
    )))
    .execute(admin)
    .await
    .unwrap();
    println!("p790 prepare_{owner:?} {}", start.elapsed().as_micros());
    // A live marker for the old name would charge the first clone for a spurious DROP.
    // Retain the closed fixture until the end of the experiment.
    database
}

async fn monitor(admin: &PgPool) {
    let mut connection = admin.acquire().await.unwrap();
    let wal = "select pg_wal_lsn_diff(pg_current_wal_insert_lsn(),'0/0')::bigint";
    let first: i64 = sqlx::query_scalar(wal)
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    let mut peak = 0;
    let mut waits = 0;
    let mut ddl = 0;
    let mut advisory = 0;
    let mut samples = 0;
    let mut waiting_us = 0;
    let mut previous = None;
    let mut input = String::new();
    let stop = tokio::task::spawn_blocking(move || std::io::stdin().read_line(&mut input));
    println!("p790 ready");
    while !stop.is_finished() {
        let (clients, locks, databases, migrations): (i64, i64, i64, i64) = sqlx::query_as(
            "select count(*), count(*) filter (where wait_event_type='Lock'),
             count(*) filter (where wait_event_type='Lock' and
               (query like 'create database %' or query like 'drop database %')),
             count(*) filter (where wait_event_type='Lock' and wait_event='advisory')
             from pg_stat_activity where backend_type='client backend' and pid<>pg_backend_pid()",
        )
        .fetch_one(&mut *connection)
        .await
        .unwrap();
        if let Some((when, count)) = previous {
            waiting_us += Instant::now().duration_since(when).as_micros() * count;
        }
        previous = Some((Instant::now(), u128::try_from(locks).unwrap()));
        peak = peak.max(clients);
        waits += locks;
        ddl += databases;
        advisory += migrations;
        samples += 1;
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    stop.await.unwrap().unwrap();
    let last: i64 = sqlx::query_scalar(wal)
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    let (sources, bytes, active): (i64, i64, i64) = sqlx::query_as(
        "select count(*), coalesce(sum(pg_database_size(oid)),0)::bigint,
          count(*) filter (where datallowconn or exists
           (select from pg_stat_activity a where a.datid=d.oid))
         from pg_database d where datname in ('bench_host','bench_machines','bench_filament')",
    )
    .fetch_one(&mut *connection)
    .await
    .unwrap();
    assert_eq!(active, 0);
    println!(
        "p790 sources {sources}\np790 template_bytes {bytes}\np790 wal_bytes {}",
        last - first
    );
    println!("p790 database_locks {ddl}\np790 advisory_locks {advisory}");
    println!(
        "p790 clients {peak}\np790 lock_observations {waits}\np790 lock_us {waiting_us}\np790 samples {samples}"
    );
}

#[tokio::test]
async fn closed_sources_preserve_schema_but_duplicate_generated_identities() {
    if std::env::var_os("P790_COMPARE").is_some() {
        comparison::verify().await;
        return;
    }
    let admin = postgres().await;
    let mut held = Vec::new();
    let lane = std::env::var("P790_LANE").ok();
    let preparing = lane.is_none() || std::env::var_os("P790_PREPARE").is_some();
    if preparing {
        held.push(prepare(&admin.pool, Baseline::Host).await);
    }
    if preparing && lane.as_deref() != Some("host_identity") {
        held.push(prepare(&admin.pool, Baseline::Machines).await);
        held.push(prepare(&admin.pool, Baseline::Filament).await);
    }
    if lane.is_some() {
        monitor(&admin.pool).await;
    } else {
        compare_in_sibling(&admin).await;
    }
}

async fn compare_in_sibling(admin: &Postgres) {
    // The same private-queue handoff as tests/postgres.rs, including on plain Cargo.
    let dir = tempfile::tempdir().unwrap();
    let cluster: String = sqlx::query_scalar("show cluster_name")
        .fetch_one(&admin.pool)
        .await
        .unwrap();
    let options = admin.pool.connect_options();
    let port = options.get_port();
    let password = admin
        .url
        .split_once('@')
        .unwrap()
        .0
        .rsplit(':')
        .next()
        .unwrap();
    std::fs::create_dir(dir.path().join(format!("{cluster}-{port}"))).unwrap();
    let child = tokio::process::Command::new(std::env::current_exe().unwrap())
        .env("TMPDIR", dir.path())
        .env("PRISM3D_TEST_POSTGRES", format!("{port}:{password}"))
        .env("P790_COMPARE", "1")
        .env("P790_CLONE", "1")
        .env("P790_LANE", "verification")
        .arg("--nocapture")
        .output()
        .await
        .unwrap();
    for line in String::from_utf8(child.stdout).unwrap().lines() {
        if line.ends_with("fresh IDs distinct") {
            println!("{line}");
        }
    }
    assert!(child.status.success(), "comparison child: {}", child.status);
}
