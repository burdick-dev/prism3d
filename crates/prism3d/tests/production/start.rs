//! Exercise the entire authorized path, including the loopback-only start.
use prism3d::production::{
    StartAuthorization, StartResult, StartState, reconcile_start, start_state,
};

use super::*;

#[path = "dispatch.rs"]
mod dispatch;

impl Fixture {
    async fn cleared(&self) -> BedReview {
        let review = self.review().await.unwrap();
        self.clear(&review).await.unwrap();
        review
    }

    async fn confirm(&self, review: &BedReview) -> Result<StartAuthorization, Error> {
        self.projects
            .stage
            .confirm_start(
                &self.w.app.state,
                &self.w.member,
                review,
                self.job.printer_id,
            )
            .await
    }

    async fn consume(&self, ticket: &StartAuthorization) -> Result<(), Error> {
        self.projects
            .stage
            .start_print(&self.w.app.state, &self.w.member, ticket)
            .await
    }

    async fn state(&self) -> Option<StartState> {
        start_state(&self.w.db.pool, self.job.id).await.unwrap()
    }
}

#[tokio::test]
async fn clearance_alone_is_not_consent_and_only_the_submitter_can_confirm() {
    let f = Fixture::new().await;
    f.stage().await;
    let review = f.review().await.unwrap();
    assert!(matches!(
        f.confirm(&review).await,
        Err(Error::ReviewRequired)
    ));
    f.clear(&review).await.unwrap();
    assert_eq!(f.state().await, None);
    let api = &f.projects.stage;
    let state = &f.w.app.state;
    for actor in [&f.w.admin, &f.w.other] {
        assert!(matches!(
            api.confirm_start(state, actor, &review, f.job.printer_id)
                .await,
            Err(Error::Forbidden)
        ));
    }
    assert!(matches!(
        api.confirm_start(state, &f.w.member, &review, Uuid::new_v4())
            .await,
        Err(Error::ReviewRequired)
    ));
    assert_eq!(f.state().await, None);
    let ticket = f.confirm(&review).await.unwrap();
    assert_eq!(f.state().await, Some(StartState::Confirmed));
    assert!(matches!(
        api.start_print(state, &f.w.admin, &ticket).await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        api.start_print(state, &HeaderMap::new(), &ticket).await,
        Err(Error::Unauthorized)
    ));
    let bound: bool = sqlx::query_scalar(
        "select a.expires_at<=b.reviewed_at+interval '2 minutes'
            and a.expires_at<=b.start_requested_at+interval '30 seconds'
            and b.cleared_at<=b.start_requested_at and b.operator_id=$2
            and b.artifact_id=$3 and b.tool=2 and b.surface='textured_pei'
            and b.requirements=r.requirements and b.original_sha256=r.original_sha256
            and b.transfer_id=j.transfer_id and b.printer_id=j.printer_id
            and a.attempted_at is null and not exists(select from jobs)
         from production_start_authorizations a join production_bed_reviews b on b.id=a.review_id
         join production_jobs j on j.id=a.job_id join production_requests r on r.id=b.request_id
         where a.job_id=$1",
    )
    .bind(f.job.id)
    .bind(f.w.owner)
    .bind(f.artifact)
    .fetch_one(&f.w.db.pool)
    .await
    .unwrap();
    assert!(bound);
    assert_eq!(f.device.starts.load(Ordering::SeqCst), 0);
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn competing_confirmations_and_consumers_have_only_one_winner() {
    let f = Fixture::new().await;
    f.stage().await;
    let review = f.cleared().await;
    let ticket = match tokio::join!(f.confirm(&review), f.confirm(&review)) {
        (Ok(ticket), Err(Error::ReviewRequired)) | (Err(Error::ReviewRequired), Ok(ticket)) => {
            ticket
        }
        _ => panic!("expected precisely one authorized confirmation"),
    };
    let (one, two) = tokio::join!(f.consume(&ticket), f.consume(&ticket));
    assert!(matches!(
        (one, two),
        (Ok(()), Err(Error::ReviewRequired | Error::StartAttempted))
            | (Err(Error::ReviewRequired | Error::StartAttempted), Ok(()))
    ));
    assert!(matches!(
        f.state().await,
        Some(StartState::Reconciled(StartResult::Started))
    ));
    assert_eq!(f.device.starts.load(Ordering::SeqCst), 1);
    assert!(matches!(
        f.consume(&ticket).await,
        Err(Error::StartAttempted)
    ));
    assert!(matches!(f.review().await, Err(Error::StartAttempted)));
    assert_eq!(f.w.queue().await[0]["claimed"], 1);
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn a_lost_attempt_receipt_survives_restart_and_requires_explicit_reconciliation() {
    let mut f = Fixture::new().await;
    f.stage().await;
    let ticket = f.confirm(&f.cleared().await).await.unwrap();
    *f.device.start_reply.lock().unwrap() = u1::StartReply::Lost;
    assert!(matches!(
        f.consume(&ticket).await,
        Err(Error::StartUncertain)
    ));
    assert_eq!(f.device.starts.load(Ordering::SeqCst), 1);
    assert_eq!(f.hold().await, project_service::retention::State::Uncertain);
    f.w.app.state.printer.sessions().stop(f.job.printer_id);
    f.w.app = serve(&f.w.db).await;
    let Some(StartState::Uncertain { attempt }) = f.state().await else {
        panic!("a restart cannot make a possible start retryable");
    };
    let pool = &f.w.db.pool;
    let job = f.job.id;
    for outcome in [Outcome::Cancelled, Outcome::Failed, Outcome::Accepted] {
        assert!(matches!(
            decide(pool, job, outcome, None).await,
            Err(Error::StartAttempted)
        ));
    }
    assert!(matches!(
        reconcile_start(pool, job, Uuid::new_v4(), StartResult::Started).await,
        Err(Error::Conflict)
    ));
    sqlx::query("update profiles set access_version=access_version+1 where id=$1")
        .bind(f.w.owner)
        .execute(pool)
        .await
        .unwrap();
    for _ in 0..2 {
        reconcile_start(pool, job, attempt, StartResult::Started)
            .await
            .unwrap();
    }
    assert!(matches!(
        reconcile_start(pool, job, attempt, StartResult::NotStarted).await,
        Err(Error::Conflict)
    ));
    assert_eq!(
        f.state().await,
        Some(StartState::Reconciled(StartResult::Started))
    );
    assert_eq!(f.w.queue().await[0]["completed"], 0);
    f.w.result(f.job, Outcome::Failed).await;
    assert_eq!(f.w.queue().await[0]["claimed"], 0);
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn a_verified_non_start_cannot_be_credited_or_tried_again_on_the_same_job() {
    let f = Fixture::new().await;
    f.stage().await;
    let ticket = f.confirm(&f.cleared().await).await.unwrap();
    *f.device.start_reply.lock().unwrap() = u1::StartReply::Refused;
    assert!(matches!(
        f.consume(&ticket).await,
        Err(Error::StartUncertain)
    ));
    let Some(StartState::Uncertain { attempt }) = f.state().await else {
        panic!()
    };
    let pool = &f.w.db.pool;
    reconcile_start(pool, f.job.id, attempt, StartResult::NotStarted)
        .await
        .unwrap();
    assert!(matches!(
        decide(pool, f.job.id, Outcome::Accepted, None).await,
        Err(Error::Conflict)
    ));
    assert!(matches!(f.review().await, Err(Error::StartAttempted)));
    f.w.result(f.job, Outcome::Cancelled).await;
    assert_eq!(
        f.state().await,
        Some(StartState::Reconciled(StartResult::NotStarted))
    );
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn failed_checks_spend_the_decision_and_do_not_publish_an_attempt() {
    let f = Fixture::new().await;
    f.stage().await;
    let review = f.cleared().await;
    let copy = f.device.stored.lock().unwrap().take();
    assert!(matches!(f.confirm(&review).await, Err(Error::Unverified)));
    *f.device.stored.lock().unwrap() = copy;
    assert!(matches!(
        f.confirm(&review).await,
        Err(Error::ReviewRequired)
    ));
    assert_eq!(f.state().await, None);
    let ticket = f.confirm(&f.cleared().await).await.unwrap();
    *f.device.reply.lock().unwrap() = Reply::Busy;
    assert!(matches!(f.consume(&ticket).await, Err(Error::Conflict)));
    *f.device.reply.lock().unwrap() = Reply::Normal;
    assert_eq!(f.state().await, Some(StartState::Claimed));
    assert!(matches!(
        f.consume(&ticket).await,
        Err(Error::ReviewRequired)
    ));
    let fresh = f.cleared().await;
    assert_eq!(f.state().await, Some(StartState::Expired));
    let ticket = f.confirm(&fresh).await.unwrap();
    let hold = Reference {
        id: f.job.id,
        profile: f.w.owner,
        target: Target::Artifact(f.artifact),
    };
    hold.apply(&f.projects.db.pool, Change::Cancel)
        .await
        .unwrap();
    assert!(matches!(f.consume(&ticket).await, Err(Error::Conflict)));
    assert_eq!(f.state().await, Some(StartState::Claimed));
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn expiry_and_supersession_require_fresh_clearance() {
    let f = Fixture::new().await;
    f.stage().await;
    let review = f.cleared().await;
    sqlx::query(
        "update production_bed_reviews set reviewed_at=clock_timestamp()-interval '121 seconds'",
    )
    .execute(&f.w.db.pool)
    .await
    .unwrap();
    assert!(matches!(
        f.confirm(&review).await,
        Err(Error::ReviewRequired)
    ));
    let ticket = f.confirm(&f.cleared().await).await.unwrap();
    let fresh = f.cleared().await;
    assert!(matches!(
        f.consume(&ticket).await,
        Err(Error::ReviewRequired)
    ));
    let ticket = f.confirm(&fresh).await.unwrap();
    *f.device.reply.lock().unwrap() = Reply::PauseProbe;
    let expire = async {
        f.device.probing.notified().await;
        sqlx::query(
            "update production_start_authorizations set confirmed_at=confirmed_at-interval '31 seconds',
             claimed_at=claimed_at-interval '31 seconds', expires_at=expires_at-interval '31 seconds'
             where claimed_at is not null",
        ).execute(&f.w.db.pool).await.unwrap();
        f.device.resume.notify_one();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(f.consume(&ticket), expire)
    })
    .await
    .unwrap();
    assert!(matches!(result, Err(Error::ReviewRequired)));
    assert_eq!(f.state().await, Some(StartState::Expired));
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn authorization_never_borrows_time_from_a_slow_confirmation_probe() {
    let f = Fixture::new().await;
    f.stage().await;
    let review = f.cleared().await;
    *f.device.reply.lock().unwrap() = Reply::PauseProbe;
    let expire = async {
        f.device.probing.notified().await;
        sqlx::query(
            "update production_bed_reviews set start_requested_at=clock_timestamp()-interval '31 seconds'",
        ).execute(&f.w.db.pool).await.unwrap();
        *f.device.reply.lock().unwrap() = Reply::Normal;
        f.device.resume.notify_one();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(f.confirm(&review), expire)
    })
    .await
    .unwrap();
    assert!(matches!(result, Err(Error::ReviewRequired)));
    assert_eq!(f.state().await, None);
    assert!(matches!(
        f.confirm(&review).await,
        Err(Error::ReviewRequired)
    ));
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn consumption_rechecks_the_exact_printer_copy_and_the_grant_after_the_probe() {
    let f = Fixture::new().await;
    f.stage().await;
    let ticket = f.confirm(&f.cleared().await).await.unwrap();
    let copy = f.device.stored.lock().unwrap().take();
    assert!(matches!(f.consume(&ticket).await, Err(Error::Unverified)));
    *f.device.stored.lock().unwrap() = copy;
    assert!(matches!(
        f.consume(&ticket).await,
        Err(Error::ReviewRequired)
    ));
    let ticket = f.confirm(&f.cleared().await).await.unwrap();
    *f.device.reply.lock().unwrap() = Reply::PauseProbe;
    let revoke = async {
        f.device.probing.notified().await;
        sqlx::query("update profiles set access_version=access_version+1 where id=$1")
            .bind(f.w.owner)
            .execute(&f.w.db.pool)
            .await
            .unwrap();
        f.device.resume.notify_one();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(f.consume(&ticket), revoke)
    })
    .await
    .unwrap();
    assert!(matches!(result, Err(Error::Forbidden)));
    assert_eq!(f.state().await, Some(StartState::Claimed));
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn a_file_changed_during_the_last_idle_probe_cannot_cross_the_attempt_boundary() {
    let f = Fixture::new().await;
    f.stage().await;
    let ticket = f.confirm(&f.cleared().await).await.unwrap();
    *f.device.reply.lock().unwrap() = Reply::PauseProbe;
    let change = async {
        f.device.probing.notified().await;
        f.device.stored.lock().unwrap().as_mut().unwrap().1 = Bytes::from_static(b"changed");
        f.device.resume.notify_one();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(f.consume(&ticket), change)
    })
    .await
    .unwrap();
    assert!(matches!(result, Err(Error::Unverified)));
    assert_eq!(f.state().await, Some(StartState::Claimed));
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn failure_to_commit_the_pre_send_marker_never_reopens_the_claim() {
    let f = Fixture::new().await;
    f.stage().await;
    let ticket = f.confirm(&f.cleared().await).await.unwrap();
    let pool = &f.w.db.pool;
    sqlx::query(
        "alter table production_start_authorizations add constraint fail_attempt check (attempted_at is null)",
    ).execute(pool).await.unwrap();
    assert!(matches!(f.consume(&ticket).await, Err(Error::Database(_))));
    sqlx::query("alter table production_start_authorizations drop constraint fail_attempt")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(f.state().await, Some(StartState::Claimed));
    assert!(matches!(
        f.consume(&ticket).await,
        Err(Error::ReviewRequired)
    ));
    let fresh = f.confirm(&f.cleared().await).await.unwrap();
    f.consume(&fresh).await.unwrap();
    assert!(matches!(
        f.state().await,
        Some(StartState::Reconciled(StartResult::Started))
    ));
    assert_eq!(f.device.starts.load(Ordering::SeqCst), 1);
    f.device.assert_transfers(1);
}
