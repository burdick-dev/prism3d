use std::path::Path;
use std::process::Command;
use std::str::FromStr;

use sqlx::PgPool;
use sqlx::postgres::PgConnectOptions;
use test_support::Postgres;
use test_support::postgres;
use tokio::sync::oneshot;

#[tokio::test]
async fn concurrent_runtimes_and_processes_share_only_the_server() {
    if let Some(path) = std::env::var_os("PRISM3D_FIXTURE_PROBE") {
        if path.is_empty() {
            retirement_waits_for_the_last_reader().await;
        } else {
            child(Path::new(&path)).await;
        }
        return;
    }
    let (ready, started) = oneshot::channel();
    let (release, finished) = oneshot::channel();
    let owner = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("create first test runtime")
            .block_on(async {
                let first = postgres().await;
                seed(&first.pool, "first").await;
                ready.send(port(&first)).expect("send first fixture port");
                let _ = finished.await;
                assert_eq!(value(&first.pool).await, "first");
            });
    });

    let first_port = started.await.expect("first fixture ready");
    let second = postgres().await;
    seed(&second.pool, "second").await;
    release.send(()).expect("release first fixture");
    owner.join().expect("first test runtime exited");

    assert_eq!(
        port(&second),
        first_port,
        "overlapping fixtures share Postgres"
    );
    assert_eq!(value(&second.pool).await, "second");
    let fresh = postgres().await;
    let table: Option<String> = sqlx::query_scalar("select to_regclass('sharing_probe')::text")
        .fetch_one(&fresh.pool)
        .await
        .expect("inspect fresh fixture");
    assert_eq!(table, None);
    processes(&second).await;
}

const JOB: &str = "PRISM3D_TEST_POSTGRES";

async fn processes(parent: &Postgres) {
    let server = identity(&parent.pool).await;
    let cluster: String = sqlx::query_scalar("show cluster_name")
        .fetch_one(&parent.pool)
        .await
        .unwrap();
    let port = port(parent);
    let url = parent.url.clone();
    let first = tokio::task::spawn_blocking(move || probe_processes(&url, port, &cluster, &server))
        .await
        .unwrap();
    assert_ne!(name(&parent.pool).await, first);
    let retired: bool =
        sqlx::query_scalar("select not exists(select from pg_database where datname=$1)")
            .bind(&first)
            .fetch_one(&parent.pool)
            .await
            .unwrap();
    assert!(retired);
    assert_eq!(value(&parent.pool).await, "second");
}

fn probe_processes(url: &str, port: u16, cluster: &str, server: &str) -> String {
    let directory = tempfile::tempdir().unwrap();
    // Borrow the parent's server, including on Main. Give the probes a private retirement
    // queue so other binaries cannot race to claim their markers.
    let password = url.split_once('@').unwrap().0.rsplit(':').next().unwrap();
    let job = format!("{port}:{password}");
    let marker = directory.path().join(format!("{cluster}-{port}"));
    std::fs::create_dir(&marker).unwrap();
    let witness = directory.path().join("witness");
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .env("TMPDIR", directory.path())
        .env(JOB, job)
        .env("PRISM3D_FIXTURE_PROBE", &witness);
    let first = probe(&mut command, &witness, server);
    let next = probe(&mut command, &witness, server);
    assert_ne!(next, first);

    let other = tempfile::tempdir().unwrap();
    command.env("TMPDIR", other.path());
    rejected_without_leaking_secret(&mut command, password);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&marker, other.path().join(format!("{cluster}-{port}")))
            .unwrap();
        rejected_without_leaking_secret(&mut command, password);
    }
    let busy = tempfile::tempdir().unwrap();
    std::fs::create_dir(busy.path().join(format!("{cluster}-{port}"))).unwrap();
    let result = command
        .env("TMPDIR", busy.path())
        .env("PRISM3D_FIXTURE_PROBE", "")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "busy database child: {}",
        result.status
    );
    let invalid = "not-a-fixture-secret";
    rejected_without_leaking_secret(command.env(JOB, invalid), invalid);
    first
}

async fn retirement_waits_for_the_last_reader() {
    let original = postgres().await;
    seed(&original.pool, "committed").await;
    let reader = PgPool::connect(&original.url).await.unwrap();
    let database = name(&reader).await;
    original.pool.close().await;
    drop(original);
    let sibling = postgres().await;
    assert_eq!(value(&reader).await, "committed");
    reader.close().await;
    // The server can still be closing the backend after SQLx has closed its socket.
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while sqlx::query_scalar::<_, bool>(
            "select exists(select from pg_stat_activity where datname=$1)",
        )
        .bind(&database)
        .fetch_one(&sibling.pool)
        .await
        .unwrap()
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the released reader disconnected");
    let next = postgres().await;
    assert_ne!(name(&next.pool).await, database);
    let remains: bool =
        sqlx::query_scalar("select exists(select from pg_database where datname=$1)")
            .bind(database)
            .fetch_one(&sibling.pool)
            .await
            .unwrap();
    assert!(!remains);
}

fn rejected_without_leaking_secret(command: &mut Command, secret: &str) {
    let rejected = command.output().unwrap();
    assert_eq!(rejected.status.code(), Some(101));
    for output in [rejected.stdout, rejected.stderr] {
        // allow-text-assert: a refused credential must not appear in child diagnostics.
        assert!(!String::from_utf8_lossy(&output).contains(secret));
    }
}

fn probe(command: &mut Command, witness: &Path, server: &str) -> String {
    let result = command.output().unwrap();
    assert!(result.status.success(), "child status: {}", result.status);
    let evidence = std::fs::read_to_string(witness).unwrap();
    let (identity, database) = evidence.split_once(':').unwrap();
    assert_eq!(identity, server);
    database.to_owned()
}

async fn child(witness: &Path) {
    let host = test_support::host_database().await;
    let machines = test_support::machines_database().await;
    assert_eq!(identity(&host.pool).await, identity(&machines.pool).await);
    assert_ne!(name(&host.pool).await, name(&machines.pool).await);
    verify_migration_and_commit(&host, "host").await;
    verify_migration_and_commit(&machines, "machines").await;
    assert_eq!(value(&host.pool).await, "host");
    let evidence = format!("{}:{}", identity(&host.pool).await, name(&host.pool).await);
    let witness = witness.to_owned();
    tokio::task::spawn_blocking(move || std::fs::write(witness, evidence))
        .await
        .unwrap()
        .unwrap();
}

async fn verify_migration_and_commit(db: &Postgres, owner: &str) {
    let migrated: bool =
        sqlx::query_scalar("select exists(select from _sqlx_migrations where success)")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(migrated);
    seed(&db.pool, owner).await;
    let reader = PgPool::connect(&db.url).await.unwrap();
    assert_eq!(value(&reader).await, owner);
}

async fn identity(pool: &PgPool) -> String {
    sqlx::query_scalar("select system_identifier::text from pg_control_system()")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn name(pool: &PgPool) -> String {
    sqlx::query_scalar("select current_database()::text")
        .fetch_one(pool)
        .await
        .unwrap()
}

fn port(postgres: &Postgres) -> u16 {
    PgConnectOptions::from_str(&postgres.url)
        .expect("fixture URL")
        .get_port()
}

async fn seed(pool: &PgPool, value: &str) {
    sqlx::query("create table sharing_probe (id int primary key, value text not null)")
        .execute(pool)
        .await
        .expect("create table");
    sqlx::query("insert into sharing_probe (id, value) values (1, $1)")
        .bind(value)
        .execute(pool)
        .await
        .expect("seed row");
}

async fn value(pool: &PgPool) -> String {
    sqlx::query_scalar("select value from sharing_probe where id = 1")
        .fetch_one(pool)
        .await
        .expect("read fixture row")
}
