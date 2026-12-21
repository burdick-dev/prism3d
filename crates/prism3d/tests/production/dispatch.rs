//! The fixture accepts only a single server-generated filename. Test both
//! the one-way start boundary and subsequent independent observations.
use super::*;
use project_service::retention::State as Hold;
use u1::StartReply;

impl Fixture {
    pub(super) async fn hold(&self) -> Hold {
        sqlx::query_scalar("select state from project_production_references where id=$1")
            .bind(self.job.id)
            .fetch_one(&self.projects.db.pool)
            .await
            .unwrap()
    }

    async fn authorized() -> (Self, StartAuthorization) {
        let f = Self::new().await;
        f.stage().await;
        let ticket = f.confirm(&f.cleared().await).await.unwrap();
        assert_eq!(f.hold().await, Hold::Pending);
        assert_eq!(f.device.starts.load(Ordering::SeqCst), 0);
        (f, ticket)
    }

    fn observe(&self, native: &str, time: f64, size: usize) {
        let file = self
            .device
            .stored
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .0
            .clone();
        *self.device.history.lock().unwrap() = Some(json!({
            "count":1, "jobs":[{"job_id":native, "status":"in_progress",
            "start_time":time,"exists":true,"metadata":{"size":size},"filename":file}]
        }));
        *self.device.active.lock().unwrap() = Some(file);
    }

    async fn attempted_at(&self) -> f64 {
        sqlx::query_scalar(
            "select extract(epoch from coalesce(sending_at,attempted_at))::float8 from production_start_authorizations where job_id=$1",
        ).bind(self.job.id).fetch_one(&self.w.db.pool).await.unwrap()
    }

    /// The next history read follows the previous poll's database writes.
    /// Allow for one already delivered notification and an in-flight poll.
    async fn assert_unlinked(&self, id: Uuid) {
        for _ in 0..3 {
            tokio::time::timeout(Duration::from_secs(7), self.device.history_read.notified())
                .await
                .unwrap();
        }
        let unlinked: bool =
            sqlx::query_scalar("select dispatch_review_id is null from jobs where id=$1")
                .bind(id)
                .fetch_one(&self.w.db.pool)
                .await
                .unwrap();
        assert!(unlinked);
    }

    async fn wait_for_job(&self, native: &str, linked: bool) -> Uuid {
        tokio::time::timeout(Duration::from_secs(8), self.find_job(native, linked))
            .await
            .expect("matching observed job")
    }

    async fn find_job(&self, native: &str, linked: bool) -> Uuid {
        loop {
            let id = sqlx::query_scalar(
                "select id from jobs where printer_id=$1 and printer_job_id=$2
                     and ended_at is null and (dispatch_review_id is not null)=$3",
            )
            .bind(self.job.printer_id)
            .bind(native)
            .bind(linked)
            .fetch_optional(&self.w.db.pool)
            .await
            .unwrap();
            if let Some(id) = id {
                return id;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }
}

#[tokio::test]
async fn the_hold_is_live_and_the_marker_committed_before_the_only_post() {
    let (f, ticket) = Fixture::authorized().await;
    *f.device.start_reply.lock().unwrap() = StartReply::Pause;
    let inspect = async {
        f.device.starting.notified().await;
        assert_eq!(f.hold().await, Hold::Live);
        assert_eq!(f.projects.holds().await, 1);
        assert!(matches!(
            f.state().await,
            Some(StartState::Uncertain { .. })
        ));
        let reference = Reference {
            id: f.job.id,
            profile: f.w.owner,
            target: Target::Artifact(f.artifact),
        };
        assert!(
            reference
                .apply(&f.projects.db.pool, Change::Cancel)
                .await
                .is_err()
        );
        f.device.continue_start.notify_one();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(f.consume(&ticket), inspect)
    })
    .await
    .unwrap();
    result.unwrap();
    assert_eq!(
        f.state().await,
        Some(StartState::Reconciled(StartResult::Started))
    );
    assert_eq!(f.device.starts.load(Ordering::SeqCst), 1);
    assert_eq!(f.hold().await, Hold::Live);
    assert_eq!(f.w.queue().await[0]["completed"], 0);
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn only_a_fresh_matching_native_job_links_and_a_reprint_is_external() {
    let (f, ticket) = Fixture::authorized().await;
    f.consume(&ticket).await.unwrap();
    let time = f.attempted_at().await + 0.01;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("select count(*) from jobs")
            .fetch_one(&f.w.db.pool)
            .await
            .unwrap(),
        0
    );
    f.observe("00002B", time, u1::GCODE.len());
    let observed = f.wait_for_job("00002B", true).await;
    let exact: bool = sqlx::query_scalar(
        "select artifact_id=$2 and production_job_id=$3 and operator_id=$4 and printer_id=$5
                and request_id=$6 and submission_id is not null and recording_threshold='first_flow'
         from recorded_prints where id=$1",
    )
    .bind(observed)
    .bind(f.artifact)
    .bind(f.job.id)
    .bind(f.w.owner)
    .bind(f.job.printer_id)
    .bind(f.job.request_id)
    .fetch_one(&f.w.db.pool)
    .await
    .unwrap();
    assert!(exact);
    f.observe("00002C", time + 1.0, u1::GCODE.len());
    let external = f.wait_for_job("00002C", false).await;
    assert_ne!(observed, external);
    let unowned: bool = sqlx::query_scalar(
        "select production_job_id is null and artifact_id is null and operator_id is null
         from recorded_prints where id=$1",
    )
    .bind(external)
    .fetch_one(&f.w.db.pool)
    .await
    .unwrap();
    assert!(unowned);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "select count(*) from jobs where dispatch_review_id is not null"
        )
        .fetch_one(&f.w.db.pool)
        .await
        .unwrap(),
        1
    );
    assert_eq!(f.w.queue().await[0]["completed"], 0);
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn delayed_history_after_session_restart_needs_the_right_size_and_time() {
    let (mut f, ticket) = Fixture::authorized().await;
    *f.device.history.lock().unwrap() = Some(json!({"count":0,"jobs":[]}));
    f.consume(&ticket).await.unwrap();
    let time = f.attempted_at().await + 0.01;
    f.w.app.state.sessions.stop(f.job.printer_id);
    f.w.app = serve(&f.w.db).await;
    f.observe("000001", time - 60.0, u1::GCODE.len());
    prism3d::resume(&f.w.db.pool, &f.w.app.state.http, &f.w.app.state.sessions)
        .await
        .unwrap();
    let id = f.wait_for_job("000001", false).await;
    f.assert_unlinked(id).await;
    f.observe("000001", time, 1);
    f.assert_unlinked(id).await;
    f.observe("000001", time, u1::GCODE.len());
    assert_eq!(id, f.wait_for_job("000001", true).await);
    assert_eq!(f.device.starts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_redirect_or_lost_reply_cannot_establish_ownership_even_with_matching_history() {
    let (f, ticket) = Fixture::authorized().await;
    *f.device.start_reply.lock().unwrap() = StartReply::Redirect;
    assert!(matches!(
        f.consume(&ticket).await,
        Err(Error::StartUncertain)
    ));
    assert_eq!(f.hold().await, Hold::Uncertain);
    assert!(matches!(
        f.consume(&ticket).await,
        Err(Error::StartAttempted)
    ));
    f.observe("00002B", f.attempted_at().await + 0.01, u1::GCODE.len());
    f.assert_unlinked(f.wait_for_job("00002B", false).await)
        .await;
    assert_eq!(f.device.starts.load(Ordering::SeqCst), 1);
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn interrupted_session_after_sending_retains_a_live_hold_without_replay() {
    let (f, ticket) = Fixture::authorized().await;
    *f.device.start_reply.lock().unwrap() = StartReply::Pause;
    let interrupt = async {
        f.device.starting.notified().await;
        f.w.app.state.sessions.stop(f.job.printer_id);
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(f.consume(&ticket), interrupt)
    })
    .await
    .unwrap();
    assert!(result.is_err());
    f.device.continue_start.notify_one();
    assert_eq!(f.hold().await, Hold::Live);
    assert!(matches!(
        f.state().await,
        Some(StartState::Uncertain { .. })
    ));
    assert!(matches!(
        f.consume(&ticket).await,
        Err(Error::StartAttempted)
    ));
    assert_eq!(f.device.starts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn an_invalid_history_baseline_blocks_the_post_and_preserves_the_marker() {
    let (f, ticket) = Fixture::authorized().await;
    *f.device.history.lock().unwrap() = Some(json!({"count":1,"jobs":[{
        "job_id":"00002A","status":"in_progress","filename":"external.gcode"
    }]}));
    assert!(matches!(
        f.consume(&ticket).await,
        Err(Error::StartUncertain)
    ));
    assert_eq!(f.device.starts.load(Ordering::SeqCst), 0);
    assert_eq!(f.hold().await, Hold::Uncertain);
    assert!(matches!(
        f.state().await,
        Some(StartState::Uncertain { .. })
    ));
}

#[tokio::test]
async fn an_operator_stop_during_preflight_must_not_be_followed_by_a_start() {
    let (f, ticket) = Fixture::authorized().await;
    *f.device.reply.lock().unwrap() = Reply::PauseHistory;
    let stop = async {
        f.device.probing.notified().await;
        let response = common::client()
            .post(format!(
                "{}/api/printers/{}/controls",
                f.w.app.url, f.job.printer_id
            ))
            .headers(f.w.admin.clone())
            .json(&json!({"control":"stop"}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 204);
        assert_eq!(f.device.stops.load(Ordering::SeqCst), 1);
        f.device.resume.notify_one();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(f.consume(&ticket), stop)
    })
    .await
    .unwrap();
    assert_eq!(f.device.starts.load(Ordering::SeqCst), 0);
    assert!(matches!(result, Err(Error::StartUncertain)));
}

#[tokio::test]
async fn revocation_during_the_handoff_prevents_even_the_first_post() {
    let (f, ticket) = Fixture::authorized().await;
    *f.device.reply.lock().unwrap() = Reply::PauseHistory;
    let revoke = async {
        f.device.probing.notified().await;
        assert_eq!(f.hold().await, Hold::Live);
        sqlx::query("update profiles set access_version=access_version+1 where id=$1")
            .bind(f.w.owner)
            .execute(&f.w.db.pool)
            .await
            .unwrap();
        f.device.resume.notify_one();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(f.consume(&ticket), revoke)
    })
    .await
    .unwrap();
    assert!(matches!(result, Err(Error::StartUncertain)));
    assert_eq!(f.device.starts.load(Ordering::SeqCst), 0);
    assert_eq!(f.hold().await, Hold::Uncertain);
}

#[tokio::test]
async fn failure_to_save_an_acknowledgement_never_reissues_the_post() {
    let (f, ticket) = Fixture::authorized().await;
    sqlx::query("alter table production_start_authorizations add check (acknowledged_at is null)")
        .execute(&f.w.db.pool)
        .await
        .unwrap();
    assert!(matches!(
        f.consume(&ticket).await,
        Err(Error::StartUncertain)
    ));
    assert!(matches!(
        f.state().await,
        Some(StartState::Uncertain { .. })
    ));
    assert!(matches!(
        f.consume(&ticket).await,
        Err(Error::StartAttempted)
    ));
    assert_eq!(f.device.starts.load(Ordering::SeqCst), 1);
    assert_eq!(f.hold().await, Hold::Uncertain);
}
