use sqlx::{PgPool, migrate::Migrator};
use test_support::{
    Baseline, Postgres, host_database, inventory_fixture, machines_database, postgres,
};

static HOST: Migrator = sqlx::migrate!("../../host/service/migrations/postgres");
static MACHINES: Migrator = sqlx::migrate!("../../apps/printers/service/migrations/postgres");
static FILAMENT: Migrator = sqlx::migrate!("../../apps/filament/service/migrations/postgres");

pub(super) async fn inventory() -> Postgres {
    let db = postgres().await;
    let start = std::time::Instant::now();
    FILAMENT.run(&db.pool).await.unwrap();
    println!("p790 filament_migrate {}", start.elapsed().as_micros());
    db
}

async fn snapshot(pool: &PgPool) -> Vec<(String, String)> {
    // Omit installation timestamp and execution duration, not migration content.
    sqlx::query_as(
        "select 'history',concat_ws(':',version,description,success,encode(checksum,'hex'))
         from _sqlx_migrations
         union all select 'relation',concat_ws(':',relname,relkind::text) from pg_class
          where relnamespace='public'::regnamespace
         union all select 'column',concat_ws(':',table_name,column_name,ordinal_position,
          data_type,is_nullable,column_default) from information_schema.columns where table_schema='public'
         union all select 'constraint',concat_ws(':',conrelid::regclass,conname,pg_get_constraintdef(oid))
          from pg_constraint where connamespace='public'::regnamespace
         union all select 'index',indexdef from pg_indexes where schemaname='public'
         union all select 'view',definition from pg_views where schemaname='public'
         union all select 'function',pg_get_functiondef(oid) from pg_proc where pronamespace='public'::regnamespace
         union all select 'trigger',pg_get_triggerdef(oid) from pg_trigger
          where not tgisinternal and tgrelid in (select oid from pg_class where relnamespace='public'::regnamespace)
         union all select 'enum',concat_ws(':',enumtypid::regtype,enumsortorder,enumlabel)
          from pg_enum where enumtypid in (select oid from pg_type where typnamespace='public'::regnamespace)
         union all select 'sequence',concat_ws(':',sequencename,start_value,last_value)
          from pg_sequences where schemaname='public'
         order by 1,2",
    ).fetch_all(pool).await.unwrap()
}

async fn initial(pool: &PgPool, owner: Baseline) -> Vec<String> {
    let history: Vec<(i64, bool)> = sqlx::query_as("select version,success from _sqlx_migrations")
        .fetch_all(pool)
        .await
        .unwrap();
    assert_eq!(history, [(1, true)]);
    // Keep row contents (including any unexpected credentials) out of diagnostics.
    let queries: Vec<String> = sqlx::query_scalar(
        "select format('select count(*) from public.%I',tablename)
         from pg_tables where schemaname='public' and tablename<>'_sqlx_migrations'",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut rows = 0_i64;
    for query in queries {
        rows += sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(query))
            .fetch_one(pool)
            .await
            .unwrap();
    }
    let (expected, sql) = match owner {
        Baseline::Host => (1,"select array[]::text[] from sign_in_policy where id and not required"),
        Baseline::Filament => (1,"select array[source::text,generation::text] from filament_inventory_history
           where singleton and revision=0 and not receipts_fenced"),
        Baseline::Machines => (4,"select array[p.revision::text,s.source::text,s.generation::text,
           m.source::text,m.generation::text,u.source::text,u.generation::text]
           from print_recording_policy p,machines_print_stream s,machine_material_stream m,machines_usage_stream u
           where p.threshold='first_flow' and s.tail=0 and m.floor=0 and m.tail=0 and u.floor=0 and u.tail=0"),
    };
    assert_eq!(rows, expected);
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

async fn write(db: &Postgres, value: i32) {
    let mut tx = db.pool.begin().await.unwrap();
    sqlx::query("create table independence (id integer primary key, value integer)")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("insert into independence values (1,$1)")
        .bind(value)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn check(db: &Postgres, expected: i32) {
    let reader = PgPool::connect(&db.url).await.unwrap();
    let actual: i32 = sqlx::query_scalar("select value from independence where id=1")
        .fetch_one(&reader)
        .await
        .unwrap();
    assert_eq!(actual, expected);
    reader.close().await;
}

async fn clone_db(owner: Baseline) -> Postgres {
    match owner {
        Baseline::Host => host_database().await,
        Baseline::Machines => machines_database().await,
        Baseline::Filament => inventory_fixture().await,
    }
}

async fn pair(owner: Baseline, migration: &Migrator) -> (Postgres, Postgres, Vec<String>) {
    let (a, b, f, g) = tokio::join!(clone_db(owner), clone_db(owner), postgres(), postgres());
    assert!(a.url != b.url);
    migration.run(&f.pool).await.unwrap();
    migration.run(&g.pool).await.unwrap();
    assert_eq!(snapshot(&a.pool).await, snapshot(&f.pool).await);
    let ids = initial(&a.pool, owner).await;
    let sibling = initial(&b.pool, owner).await;
    let first = initial(&f.pool, owner).await;
    let second = initial(&g.pool, owner).await;
    assert_eq!(ids, sibling);
    assert_eq!(ids.len(), first.len());
    for (x, y) in first.iter().zip(&second) {
        assert_ne!(x, y);
        assert!(!ids.contains(x));
    }
    (a, b, ids)
}

async fn compare(owner: Baseline, migration: &Migrator) {
    let (a, b, ids) = pair(owner, migration).await;
    let reference = snapshot(&a.pool).await;
    assert_eq!(snapshot(&b.pool).await, reference);
    println!(
        "{owner:?}: {} metadata rows; {} cloned IDs equal, fresh IDs distinct",
        reference.len(),
        ids.len()
    );
    tokio::join!(write(&a, 1), write(&b, 2));
    tokio::join!(check(&a, 1), check(&b, 2));
    a.pool.close().await;
    drop(a);
    let c = clone_db(owner).await;
    assert_eq!(snapshot(&c.pool).await, reference);
    assert_eq!(initial(&c.pool, owner).await, ids);
    check(&b, 2).await;
}

pub(super) async fn verify() {
    compare(Baseline::Host, &HOST).await;
    compare(Baseline::Machines, &MACHINES).await;
    compare(Baseline::Filament, &FILAMENT).await;
    // No historical Filament, Machines or Host upgrade on this tree. Exercise an actual
    // two-step history from empty on PostgreSQL without changing Projects' fixture.
    let projects = sqlx::migrate!("../../apps/projects/service/migrations/postgres");
    let db = postgres().await;
    projects.run_to(1, &db.pool).await.unwrap();
    let revision: String =
        sqlx::query_scalar("select revision::text from project_storage_settings")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    let exists = "select to_regclass('project_managed_objects') is not null";
    assert!(
        !sqlx::query_scalar::<_, bool>(exists)
            .fetch_one(&db.pool)
            .await
            .unwrap()
    );
    projects.run(&db.pool).await.unwrap();
    assert!(
        sqlx::query_scalar::<_, bool>(exists)
            .fetch_one(&db.pool)
            .await
            .unwrap()
    );
    let after: String = sqlx::query_scalar("select revision::text from project_storage_settings")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(after, revision);
}
