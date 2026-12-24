use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::permissions::{Action, Job, hold};
use prism3d_host::HostTransaction;
use prism3d_identity::cookie::{Session, Way};
use sqlx::PgConnection;
use uuid::Uuid;

fn epoch_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[tokio::test]
async fn a_caller_expiring_while_waiting_for_the_profile_cannot_operate() {
    let db = test_support::host_database().await;
    let profile = Uuid::new_v4();
    let link = sqlx::query_scalar(
        "with saved as (
            insert into profiles(id, name, workshop_role) values ($1, 'Ada', 'admin') returning id
         )
         insert into profile_sign_ins(profile_id, issuer, subject, provider_name)
         select id, 'https://test.invalid', 'ada', 'Test' from saved
         returning link_id",
    )
    .bind(profile)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let mut grant_change = db.pool.begin().await.unwrap();
    sqlx::query("select id from profiles where id=$1 for update")
        .bind(profile)
        .execute(&mut *grant_change)
        .await
        .unwrap();
    let mut operation = db.pool.begin().await.unwrap();
    let pid: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *operation)
        .await
        .unwrap();
    let mut operation = HostTransaction::Postgres(operation);
    let exp = epoch_seconds() + 4;
    let caller = Session {
        way: Way::Linked {
            provider: Uuid::new_v4(),
            link,
        },
        profile_id: profile,
        version: 0,
        exp,
    };
    let action = Action::Operate {
        printer: Uuid::new_v4(),
        job: Job::Observed,
    };
    let decision =
        tokio::spawn(async move { hold(&mut operation, &caller, action).await.unwrap() });
    tokio::time::timeout(
        Duration::from_secs(2),
        wait_for_lock(&mut grant_change, pid),
    )
    .await
    .expect("permission check is waiting on the profile");
    tokio::time::sleep(Duration::from_secs(exp.saturating_sub(epoch_seconds()))).await;
    grant_change.rollback().await.unwrap();
    assert!(!decision.await.unwrap());
}

async fn wait_for_lock(db: &mut PgConnection, pid: i32) {
    loop {
        let waiting: bool = sqlx::query_scalar("select cardinality(pg_blocking_pids($1)) > 0")
            .bind(pid)
            .fetch_one(&mut *db)
            .await
            .unwrap();
        if waiting {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
