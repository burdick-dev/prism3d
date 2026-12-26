use super::*;

// All catalogs here are disposable PostgreSQL databases. Observe the real
// lock wait before advancing the deadline or cancelling the caller.
async fn waiting(pool: &sqlx::PgPool, kind: &str) {
    let wait = async {
        while !sqlx::query_scalar::<_, bool>(
            "select exists(select from pg_locks where not granted and locktype=$1
             and database = (select oid from pg_database where datname=current_database()))",
        )
        .bind(kind)
        .fetch_one(pool)
        .await
        .unwrap()
        {
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(Duration::from_secs(30), wait)
        .await
        .unwrap();
}

async fn stalled<T: std::fmt::Debug>(
    pool: &sqlx::PgPool,
    operation: impl Future<Output = Result<T, StorageError>>,
) {
    tokio::pin!(operation);
    tokio::select! {
        result = &mut operation => panic!("expected a blocked statement: {result:?}"),
        () = waiting(pool, "relation") => (),
    }
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(181)).await;
    assert!(matches!(
        futures_util::poll!(&mut operation),
        std::task::Poll::Ready(Err(StorageError::Uncertain))
    ));
    tokio::time::resume();
}

#[tokio::test]
async fn stalled_approval_and_withdrawal_release_the_projects_writer() {
    let m = ManagedMove::start().await;
    let assignment = m.approve(PRESSURE).await;
    let tiers = m.tiers();
    let catalog = &m.storage_db.pool;
    let writer = m.case.writer;
    let mut lock = catalog.begin().await.unwrap();
    sqlx::query("lock table storage_policy_assignments in access exclusive mode")
        .execute(&mut *lock)
        .await
        .unwrap();
    stalled(
        catalog,
        tiers.approve(
            writer,
            m.project(),
            m.revision(),
            Some(assignment),
            assignment.policy,
        ),
    )
    .await;
    lock.rollback().await.unwrap();
    // The accepted policy may have committed even though the reply was lost.
    let current = tiers
        .assignment(writer, m.project())
        .await
        .unwrap()
        .unwrap();
    let mut lock = catalog.begin().await.unwrap();
    sqlx::query("lock table storage_policy_assignments in access exclusive mode")
        .execute(&mut *lock)
        .await
        .unwrap();
    stalled(catalog, tiers.withdraw(writer, current)).await;
    lock.rollback().await.unwrap();
    assert_eq!(
        tiers
            .status(writer, m.project())
            .await
            .unwrap()
            .unwrap()
            .assignment,
        assignment
    );
    assert_eq!(m.charges().await, (0, 0));
}

#[tokio::test]
async fn a_stalled_journal_load_has_a_deadline_before_selection() {
    let m = ManagedMove::start().await;
    let Some(pool) = m.case.api.pool().postgres() else {
        return;
    };
    m.approve(PRESSURE).await;
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("lock table project_tier_moves in access exclusive mode")
        .execute(&mut *lock)
        .await
        .unwrap();
    stalled(pool, m.tiers().run_once(m.project(), UNIX_EPOCH)).await;
    lock.rollback().await.unwrap();
    assert_eq!(m.charges().await, (0, 0));
    assert_eq!(
        m.tiers().run_once(m.project(), UNIX_EPOCH).await,
        Ok(Outcome::Switched)
    );
}

#[tokio::test]
async fn a_stalled_blocked_report_does_not_stall_the_worker() {
    let m = ManagedMove::with_archive_quota(Some(4096)).await;
    let Some(pool) = m.case.api.pool().postgres() else {
        return;
    };
    m.approve(PRESSURE).await;
    // Let the initial SELECT through but block the UPDATE of blocked_step.
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("lock table project_tier_moves in share mode")
        .execute(&mut *lock)
        .await
        .unwrap();
    let tiers = m.tiers();
    let attempt = tiers.run_once(m.project(), UNIX_EPOCH);
    tokio::pin!(attempt);
    tokio::select! {
        result = &mut attempt => panic!("expected a blocked report: {result:?}"),
        () = waiting(pool, "relation") => (),
    }
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(181)).await;
    tokio::time::resume();
    // The deadline still permits a separate read to reconcile any switch.
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(10), &mut attempt)
            .await
            .unwrap(),
        Err(StorageError::Uncertain)
    );
    lock.rollback().await.unwrap();
    assert_eq!(
        tiers.run_once(m.project(), UNIX_EPOCH).await,
        Ok(Outcome::Blocked {
            step: Step::Preview,
            reason: StorageError::Capacity,
        })
    );
    assert_eq!(m.charges().await, (0, 0));
}

#[tokio::test]
async fn cancellation_during_owner_commit_keeps_the_storage_policy_fenced() {
    let m = ManagedMove::start().await;
    let Some(pool) = m.case.api.pool().postgres() else {
        return;
    };
    let assignment = m.approve(PRESSURE).await;
    sqlx::raw_sql(
        "create function wait_at_commit() returns trigger language plpgsql as $$
         begin perform pg_advisory_xact_lock(974); return new; end; $$;
         create constraint trigger guard_commit after update on projects
         deferrable initially deferred for each row execute function wait_at_commit()",
    )
    .execute(pool)
    .await
    .unwrap();
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("select pg_advisory_xact_lock(974)")
        .execute(&mut *lock)
        .await
        .unwrap();
    let tiers = m.tiers();
    let id = m.project();
    let task = tokio::spawn(async move { tiers.run_once(id, UNIX_EPOCH).await });
    waiting(pool, "advisory").await;
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    let error =
        sqlx::query("select 1 from storage_policy_assignments where revision=$1 for update nowait")
            .bind(assignment.revision)
            .execute(&m.storage_db.pool)
            .await
            .unwrap_err();
    assert_eq!(
        error.as_database_error().unwrap().code().as_deref(),
        Some("55P03")
    );
    lock.rollback().await.unwrap();
    sqlx::query("select 1 from projects where id=$1 for update")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(
        m.case.detail(m.case.writer).await["location_id"],
        m.case.archive
    );
    m.tiers().withdraw(m.case.writer, assignment).await.unwrap();
}
