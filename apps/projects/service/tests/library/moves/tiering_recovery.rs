use super::*;

#[path = "tiering_locks.rs"]
mod locks;

// The copy journal commits outside the switching transaction. Change the
// project at that boundary, never by racing a timer against a transfer.
macro_rules! during_copy {
    ($fixture:expr, $change:literal) => {{
        let pool = $fixture.case.api.pool();
        let sql = match pool.engine() {
            project_service::Engine::Postgres => concat!(
                "create function during_copy() returns trigger language plpgsql as $$ begin ",
                $change,
                "; return new; end; $$;
                 create trigger during_copy after update of object_id on project_managed_objects
                 for each row execute function during_copy();"
            ),
            project_service::Engine::Sqlite => concat!(
                "create trigger during_copy after update of object_id on project_managed_objects begin ",
                $change,
                "; end;"
            ),
        };
        owner_sql!(pool, sqlx::raw_sql(sql), execute).unwrap();
    }};
}

#[tokio::test]
async fn a_policy_edit_during_destination_reservation_invalidates_the_final_switch() {
    let m = ManagedMove::start().await;
    m.approve(PRESSURE).await;
    // The disposable registry is PostgreSQL in both Projects layouts.
    sqlx::raw_sql(
        "create function edit_policy() returns trigger language plpgsql as $$
         begin update storage_policies set revision=gen_random_uuid(); return new; end; $$;
         create trigger edit_policy after insert on storage_writes
         for each row execute function edit_policy();",
    )
    .execute(&m.storage_db.pool)
    .await
    .unwrap();
    assert_eq!(
        m.tiers().run_once(m.project(), UNIX_EPOCH).await,
        Ok(Outcome::Blocked {
            step: Step::Switch,
            reason: StorageError::Conflict,
        })
    );
    let visible = m.case.detail(m.case.writer).await;
    assert_eq!(
        visible["location_revision"],
        m.case.project["location_revision"]
    );
    originals::assert_bytes(&m.case.api, m.case.writer, &visible, &fixture()).await;
    assert_eq!(
        m.tiers().run_once(m.project(), UNIX_EPOCH).await,
        Ok(Outcome::Blocked {
            step: Step::Preview,
            reason: StorageError::Conflict,
        })
    );
    assert_eq!(m.charges().await, (5 * 4096, 0));
}

#[tokio::test]
async fn a_missing_approval_receipt_cannot_be_recreated_by_a_late_copy() {
    let m = ManagedMove::start().await;
    m.approve(PRESSURE).await;
    during_copy!(m, "delete from project_tier_moves");
    let tiers = m.tiers();
    assert_eq!(
        tiers.run_once(m.project(), UNIX_EPOCH).await,
        Ok(Outcome::Blocked {
            step: Step::Switch,
            reason: StorageError::Conflict,
        })
    );
    assert_eq!(tiers.status(m.case.writer, m.project()).await, Ok(None));
    assert_eq!(
        tiers.run_once(m.project(), UNIX_EPOCH).await,
        Ok(Outcome::Stay)
    );
    assert_eq!(
        m.case.detail(m.case.writer).await["location_id"],
        m.case.project["location_id"]
    );
}

#[tokio::test]
async fn a_broken_source_inventory_cannot_be_approved_or_moved() {
    let m = ManagedMove::start().await;
    let tiers = m.tiers();
    let id = m.project();
    let approved = m.approve(PRESSURE).await;
    let pool = m.case.api.pool();
    owner_sql!(
        pool,
        sqlx::query("update project_managed_objects set size=size+1"),
        execute
    )
    .unwrap();
    assert_eq!(
        tiers.preview(m.case.writer, id, UNIX_EPOCH).await,
        Err(StorageError::Unverified)
    );
    owner_sql!(
        pool,
        sqlx::query("update project_managed_objects set object_id=null"),
        execute
    )
    .unwrap();
    assert_eq!(
        tiers.run_once(id, UNIX_EPOCH).await,
        Ok(Outcome::Blocked {
            step: Step::Selection,
            reason: StorageError::Unverified,
        })
    );
    owner_sql!(
        pool,
        sqlx::query("delete from project_managed_storage"),
        execute
    )
    .unwrap();
    assert_eq!(
        tiers
            .approve(
                m.case.writer,
                id,
                m.revision(),
                Some(approved),
                approved.policy
            )
            .await,
        Err(StorageError::Uncertain)
    );
    assert_eq!(m.charges().await, (0, 0));
}

#[tokio::test]
async fn losing_the_approving_writer_during_copy_prevents_the_switch() {
    let m = ManagedMove::start().await;
    m.approve(PRESSURE).await;
    during_copy!(m, "update project_members set access='read'");
    assert_eq!(
        m.tiers().run_once(m.project(), UNIX_EPOCH).await,
        Ok(Outcome::Blocked {
            step: Step::Switch,
            reason: StorageError::Missing
        })
    );
    let visible = m.case.detail(m.case.writer).await;
    assert_eq!(visible["can_move"], false);
    assert_eq!(visible["location_id"], m.case.project["location_id"]);
    originals::assert_bytes(&m.case.api, m.case.writer, &visible, &fixture()).await;
}

#[tokio::test]
async fn changed_pin_needs_a_fresh_approval_and_stale_work_cannot_retarget_it() {
    let m = ManagedMove::start().await;
    let approved = m.approve(PRESSURE).await;
    during_copy!(m, "update project_file_revisions set pinned=true");
    let tiers = m.tiers();
    let id = m.project();
    assert_eq!(
        tiers.run_once(id, UNIX_EPOCH).await,
        Ok(Outcome::Blocked {
            step: Step::Switch,
            reason: StorageError::Conflict,
        })
    );
    assert_eq!(
        tiers.run_once(id, UNIX_EPOCH).await,
        Ok(Outcome::Blocked {
            step: Step::Selection,
            reason: StorageError::Conflict,
        })
    );
    assert_eq!(
        m.case.detail(m.case.writer).await["location_id"],
        m.case.project["location_id"]
    );
    let next = tiers
        .approve(
            m.case.writer,
            id,
            m.revision(),
            Some(approved),
            approved.policy,
        )
        .await
        .unwrap();
    assert_ne!(next.revision, approved.revision);
    assert_eq!(
        tiers.withdraw(m.case.writer, approved).await,
        Err(StorageError::Conflict)
    );
    assert_eq!(tiers.run_once(id, UNIX_EPOCH).await, Ok(Outcome::Switched));
    assert_eq!(m.charges().await, (5 * 4096, 0));
}

pub(super) async fn interrupted() -> ManagedMove {
    let m = ManagedMove::with_archive_quota(Some(5 * 4096)).await;
    m.approve(PRESSURE).await;
    let sql = match m.case.api.pool().engine() {
        project_service::Engine::Postgres => {
            "create function skip_switch() returns trigger language plpgsql as $$
             begin return null; end; $$;
             create trigger skip_switch before update of location_id on projects
             for each row execute function skip_switch();"
        }
        project_service::Engine::Sqlite => {
            "create trigger skip_switch before update of location_id on projects
             begin select raise(ignore); end;"
        }
    };
    owner_sql!(m.case.api.pool(), sqlx::raw_sql(sql), execute).unwrap();
    assert_eq!(
        m.tiers().run_once(m.project(), UNIX_EPOCH).await,
        Ok(Outcome::Blocked {
            step: Step::Switch,
            reason: StorageError::Conflict,
        })
    );
    let drop = match m.case.api.pool().engine() {
        project_service::Engine::Postgres => "drop trigger skip_switch on projects",
        project_service::Engine::Sqlite => "drop trigger skip_switch",
    };
    owner_sql!(m.case.api.pool(), sqlx::query(drop), execute).unwrap();
    assert_eq!(
        m.case.detail(m.case.writer).await["location_revision"],
        m.case.project["location_revision"]
    );
    assert_eq!(m.charges().await, (5 * 4096, 0));
    m
}

#[tokio::test]
async fn a_withdrawal_interrupted_after_storage_releases_only_its_own_holds() {
    use prism3d_contracts::storage::objects_v1::bind_owner;
    let mut m = interrupted().await;
    let writer = m.case.writer;
    let id = m.project();
    let approved = m.tiers().assignment(writer, id).await.unwrap().unwrap();
    // Storage completed the first leg; the owner transaction never committed.
    let (grant, access) = bind_owner(project_service::PROJECTS_OWNER.into());
    m.registry
        .objects(access)
        .unassign_policy(&grant, approved)
        .await
        .unwrap();
    m.restart().await;
    let tiers = m.tiers();
    assert_eq!(tiers.assignment(writer, id).await, Ok(None));
    let other = PolicyAssignment {
        revision: Uuid::new_v4(),
        ..approved
    };
    assert_eq!(
        tiers.withdraw(writer, other).await,
        Err(StorageError::Conflict)
    );
    let holds = async || -> i64 {
        owner_sql!(
            m.case.api.pool(),
            sqlx::query_scalar("select count(*) from project_tier_inputs"),
            fetch_one
        )
        .unwrap()
    };
    assert_eq!(holds().await, 5);
    tiers.withdraw(writer, approved).await.unwrap();
    assert_eq!(holds().await, 0);
    assert_eq!(tiers.status(writer, id).await, Ok(None));
    let next = tiers
        .approve(writer, id, m.revision(), None, approved.policy)
        .await
        .unwrap();
    assert_eq!(
        tiers.withdraw(writer, approved).await,
        Err(StorageError::Conflict)
    );
    assert_eq!(tiers.assignment(writer, id).await, Ok(Some(next)));
}

#[tokio::test]
async fn a_stalled_policy_lookup_records_the_deadline_and_can_retry() {
    let m = ManagedMove::start().await;
    m.approve(PRESSURE).await;
    // Stop the real policy lookup, not the Projects journal that must
    // record the timeout. Only this fixture uses this Storage database.
    let catalog = &m.storage_db.pool;
    let mut lock = catalog.begin().await.unwrap();
    sqlx::query("lock table storage_policy_assignments in access exclusive mode")
        .execute(&mut *lock)
        .await
        .unwrap();
    let tiers = m.tiers();
    let id = m.project();
    let attempt = tiers.run_once(id, UNIX_EPOCH);
    tokio::pin!(attempt);
    let waiting = async {
        while !sqlx::query_scalar::<_, bool>(
            "select exists(select from pg_locks where not granted
             and database = (select oid from pg_database where datname = current_database())
             and relation = 'storage_policy_assignments'::regclass)",
        )
        .fetch_one(catalog)
        .await
        .unwrap()
        {
            tokio::task::yield_now().await;
        }
    };
    tokio::select! {
        result = &mut attempt => panic!("lookup should be blocked: {result:?}"),
        result = tokio::time::timeout(Duration::from_secs(30), waiting) => result.unwrap(),
    }
    tokio::time::pause();
    tokio::time::advance(Duration::from_hours(25)).await;
    tokio::time::resume();
    assert_eq!(
        attempt.await,
        Ok(Outcome::Blocked {
            step: Step::Preview,
            reason: StorageError::Unavailable,
        })
    );
    lock.rollback().await.unwrap();
    let status = tiers.status(m.case.writer, id).await.unwrap().unwrap();
    assert_eq!(status.blocked_step, Some(Step::Preview));
    assert_eq!(status.destination, None);
    assert_eq!(m.charges().await, (0, 0));
    assert_eq!(tiers.run_once(id, UNIX_EPOCH).await, Ok(Outcome::Switched));
}

#[tokio::test]
async fn restored_writer_access_clears_the_blocked_step_without_bypassing_age() {
    let m = ManagedMove::start().await;
    let id = m.project();
    let tiers = m.tiers();
    let writer = m.case.writer;
    let approved = m.approve(TierTrigger::Age(Duration::from_hours(24))).await;
    let access = async |role: &'static str| {
        owner_sql!(
            m.case.api.pool(),
            sqlx::query(
                "update project_members set access=$1 where project_id=$2 and profile_id=$3"
            )
            .bind(role)
            .bind(id)
            .bind(writer),
            execute
        )
        .unwrap()
    };
    assert_eq!(access("read").await, 1);
    assert_eq!(
        tiers.run_once(id, UNIX_EPOCH).await,
        Ok(Outcome::Blocked {
            step: Step::Selection,
            reason: StorageError::Missing,
        })
    );
    assert_eq!(access("write").await, 1);
    assert_eq!(
        tiers
            .status(writer, id)
            .await
            .unwrap()
            .unwrap()
            .blocked_step,
        Some(Step::Selection)
    );
    assert_eq!(tiers.run_once(id, UNIX_EPOCH).await, Ok(Outcome::Stay));
    let status = tiers.status(writer, id).await.unwrap().unwrap();
    assert_eq!(status.assignment, approved);
    assert_eq!(status.blocked_step, None);
    assert_eq!(status.destination, None);
    assert_eq!(m.charges().await, (0, 0));
}

#[tokio::test]
async fn a_restored_destination_must_match_the_policy_before_retrying_copy() {
    let mut m = interrupted().await;
    let id = m.project();
    let wrong = Uuid::new_v4();
    owner_sql!(
        m.case.api.pool(),
        sqlx::query("update project_tier_moves set destination_id=$1 where project_id=$2")
            .bind(wrong)
            .bind(id),
        execute
    )
    .unwrap();
    m.restart().await;
    assert_eq!(
        m.tiers().run_once(id, UNIX_EPOCH).await,
        Ok(Outcome::Blocked {
            step: Step::Preview,
            reason: StorageError::Conflict,
        })
    );
    let visible = m.case.detail(m.case.writer).await;
    assert_eq!(
        visible["location_revision"],
        m.case.project["location_revision"]
    );
    assert_eq!(m.charges().await, (5 * 4096, 0));
}

#[tokio::test]
async fn restart_reuses_verified_publications_even_when_they_filled_the_destination() {
    let mut m = interrupted().await;
    let id = m.project();
    let writer = m.case.writer;
    let before = m.tiers().status(writer, id).await.unwrap().unwrap();
    assert_eq!(before.blocked_step, Some(Step::Switch));
    m.restart().await;
    // A long outage can outlast the normal grace period for abandoned
    // copies. This operation still owns its destination reservations.
    owner_sql!(
        m.case.api.pool(),
        sqlx::query("update project_storage_cleanup set due_at='2000-01-01T00:00:00.000000Z'"),
        execute
    )
    .unwrap();
    m.case.api.cleanup.pass().await;
    assert_eq!(
        m.tiers().run_once(id, UNIX_EPOCH).await,
        Ok(Outcome::Switched)
    );
    let after = m.tiers().status(writer, id).await.unwrap().unwrap();
    assert_eq!(after.assignment, before.assignment);
    assert!(after.switched);
    assert_eq!(after.blocked_step, None);
    assert_eq!(m.charges().await, (5 * 4096, 0));
    let moved = m.case.detail(writer).await;
    assert_eq!(moved["location_id"], m.case.archive);
    originals::assert_bytes(&m.case.api, writer, &moved, &fixture()).await;
}

#[tokio::test]
async fn a_corrupt_previously_published_destination_blocks_resume() {
    let mut m = interrupted().await;
    let path = m
        .dest
        .read_dir()
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .strip_prefix(".prism3d-stage-")
                .is_some()
        })
        .unwrap();
    std::fs::write(path, b"broken").unwrap();
    m.restart().await;
    assert_eq!(
        m.tiers().run_once(m.project(), UNIX_EPOCH).await,
        Ok(Outcome::Blocked {
            step: Step::Copy,
            reason: StorageError::Unavailable,
        })
    );
    assert_eq!(m.charges().await, (5 * 4096, 0));
    let visible = m.case.detail(m.case.writer).await;
    assert_eq!(
        visible["location_revision"],
        m.case.project["location_revision"]
    );
    originals::assert_bytes(&m.case.api, m.case.writer, &visible, &fixture()).await;
}
