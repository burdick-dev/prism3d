//! The human bed check is separate from both a file transfer and the card's
//! acknowledgement of an earlier, observed print.
use prism3d::production::u1::{Blocker, Surface};
use prism3d::production::{BedCheck, BedReview};

use super::*;

#[path = "pre_print.rs"]
mod pre_print;
#[path = "start.rs"]
mod start;

struct Fixture {
    w: Workshop,
    device: Arc<Device>,
    projects: Projects,
    job: Claim,
    artifact: Uuid,
}

impl Fixture {
    async fn new() -> Self {
        Self::with_options(common::Options::default()).await
    }

    async fn with_options(options: common::Options) -> Self {
        let w = Workshop::with_options(options).await;
        let (printer, device) = u1::machine(&w).await;
        let projects = Projects::new().await;
        let mut plate = projects.upload_bytes(w.owner, printer, u1::GCODE).await;
        let artifact = plate.artifact;
        plate.requirements.model = Some("snapmaker-u1".into());
        plate.requirements.materials = vec!["PETG".into()];
        let job = projects
            .stage
            .prepare(&w.app.state, &w.member, plate)
            .await
            .unwrap();
        Self {
            w,
            device,
            projects,
            job,
            artifact,
        }
    }

    async fn stage(&self) {
        let outcome = self
            .projects
            .stage
            .stage(&self.w.app.state, &self.w.member, self.job.id)
            .await;
        assert_eq!(outcome.unwrap(), Staged::Uploaded);
    }

    async fn review(&self) -> Result<BedReview, Error> {
        self.projects
            .stage
            .review_bed(&self.w.app.state, &self.w.member, self.job.id)
            .await
    }

    async fn answer(
        &self,
        actor: &HeaderMap,
        review: &BedReview,
        check: BedCheck,
    ) -> Result<(), Error> {
        self.projects
            .stage
            .clear_bed(&self.w.app.state, actor, review, check)
            .await
    }

    async fn clear(&self, review: &BedReview) -> Result<(), Error> {
        self.answer(
            &self.w.member,
            review,
            BedCheck::Clear {
                printer: self.job.printer_id,
                installed: Surface::TexturedPei,
            },
        )
        .await
    }

    async fn evidence(&self) -> i64 {
        sqlx::query_scalar(
            "select count(*) from production_bed_reviews where cleared_at is not null",
        )
        .fetch_one(&self.w.db.pool)
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn bed_clearance_is_explicit_once_per_review_and_never_a_start_or_a_card_update() {
    let f = Fixture::new().await;
    assert!(matches!(f.review().await, Err(Error::ReviewRequired)));
    f.device.assert_transfers(0);
    f.stage().await;
    let review = f.review().await.unwrap();
    assert_eq!(review.job(), f.job.id);
    assert_eq!(review.printer(), f.job.printer_id);
    assert_eq!(review.surface(), Surface::TexturedPei);
    assert_eq!(review.tool(), 2);
    assert_eq!(f.evidence().await, 0);
    let (first, second) = tokio::join!(f.clear(&review), f.clear(&review));
    assert!(matches!(
        (first, second),
        (Ok(()), Err(Error::ReviewRequired)) | (Err(Error::ReviewRequired), Ok(()))
    ));
    assert_eq!(f.evidence().await, 1);
    let recorded: bool = sqlx::query_scalar(
        "select b.operator_id=$1 and b.artifact_id=$2 and b.surface='textured_pei'
            and b.tool=2 and b.original_sha256=r.original_sha256 and b.transfer_id=j.transfer_id
            and b.printer_revision=p.connection_revision and not p.plate_cleared
            and j.outcome is null and not exists(select from jobs)
         from production_bed_reviews b join production_jobs j on j.id=b.job_id
         join production_requests r on r.id=b.request_id join printers p on p.id=b.printer_id
         where j.id=$3 and b.cleared_at is not null",
    )
    .bind(f.w.owner)
    .bind(f.artifact)
    .bind(f.job.id)
    .fetch_one(&f.w.db.pool)
    .await
    .unwrap();
    assert!(recorded);
    assert_eq!(f.projects.holds().await, 2);
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn only_the_submitter_can_attest_to_the_exact_installed_surface_and_printer() {
    let f = Fixture::new().await;
    f.stage().await;
    let review = f.review().await.unwrap();
    let check = || BedCheck::Clear {
        printer: f.job.printer_id,
        installed: Surface::TexturedPei,
    };
    for actor in [&f.w.admin, &f.w.other] {
        assert!(matches!(
            f.answer(actor, &review, check()).await,
            Err(Error::Forbidden)
        ));
    }
    assert!(matches!(
        f.answer(&HeaderMap::new(), &review, check()).await,
        Err(Error::Unauthorized)
    ));
    assert!(matches!(
        f.answer(&f.w.member, &review, BedCheck::NotClear).await,
        Err(Error::BedNotClear)
    ));
    assert!(matches!(f.clear(&review).await, Err(Error::ReviewRequired)));
    let wrong = BedCheck::Clear {
        printer: Uuid::new_v4(),
        installed: Surface::TexturedPei,
    };
    assert!(matches!(
        f.answer(&f.w.member, &f.review().await.unwrap(), wrong)
            .await,
        Err(Error::ReviewRequired)
    ));
    let smooth = BedCheck::Clear {
        printer: f.job.printer_id,
        installed: Surface::SmoothPei,
    };
    assert!(matches!(
        f.answer(&f.w.member, &f.review().await.unwrap(), smooth)
            .await,
        Err(Error::Preflight(Blocker::SurfaceMismatch))
    ));
    assert_eq!(f.evidence().await, 0);
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn a_new_review_or_an_intervening_print_or_outage_invalidates_the_prior_check() {
    let f = Fixture::new().await;
    f.stage().await;
    let old = f.review().await.unwrap();
    let mut review = f.review().await.unwrap();
    assert!(matches!(f.clear(&old).await, Err(Error::ReviewRequired)));
    for (status, job) in [("connected", "printing"), ("unavailable", "standby")] {
        let mut tx = f.w.db.pool.begin().await.unwrap();
        for (s, j) in [(status, job), ("connected", "standby")] {
            sqlx::query("update printers set status=$2,job_state=$3 where id=$1")
                .bind(f.job.printer_id)
                .bind(s)
                .bind(j)
                .execute(&mut *tx)
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
        assert!(matches!(f.clear(&review).await, Err(Error::ReviewRequired)));
        review = f.review().await.unwrap();
    }
    assert_eq!(f.evidence().await, 0);
    f.clear(&review).await.unwrap();
    assert_eq!(f.evidence().await, 1);
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn a_busy_probe_consumes_the_answer_even_if_the_next_probe_would_be_idle() {
    let f = Fixture::new().await;
    f.stage().await;
    let review = f.review().await.unwrap();
    *f.device.reply.lock().unwrap() = Reply::Busy;
    assert!(matches!(f.clear(&review).await, Err(Error::Conflict)));
    *f.device.reply.lock().unwrap() = Reply::Normal;
    assert!(matches!(f.clear(&review).await, Err(Error::ReviewRequired)));
    assert_eq!(f.evidence().await, 0);
    f.clear(&f.review().await.unwrap()).await.unwrap();
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn losing_the_verified_destination_during_clearance_never_uploads_a_replacement() {
    let f = Fixture::new().await;
    f.stage().await;
    let review = f.review().await.unwrap();
    *f.device.reply.lock().unwrap() = Reply::PauseProbe;
    let lose = async {
        f.device.probing.notified().await;
        sqlx::query(
            "update production_jobs set transfer_receipt=null, transfer_id=null where id=$1",
        )
        .bind(f.job.id)
        .execute(&f.w.db.pool)
        .await
        .unwrap();
        f.device.resume.notify_one();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(f.clear(&review), lose)
    })
    .await
    .unwrap();
    assert!(matches!(result, Err(Error::ReviewRequired)));
    assert_eq!(f.evidence().await, 0);
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn expiry_during_the_live_check_cannot_be_extended_by_retry() {
    let f = Fixture::new().await;
    f.stage().await;
    let review = f.review().await.unwrap();
    *f.device.reply.lock().unwrap() = Reply::PauseProbe;
    let expire = async {
        f.device.probing.notified().await;
        sqlx::query("update production_bed_reviews set reviewed_at=clock_timestamp()-interval '121 seconds'")
            .execute(&f.w.db.pool).await.unwrap();
        *f.device.reply.lock().unwrap() = Reply::Normal;
        f.device.resume.notify_one();
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(f.clear(&review), expire)
    })
    .await
    .unwrap();
    assert!(matches!(result, Err(Error::ReviewRequired)));
    assert!(matches!(f.clear(&review).await, Err(Error::ReviewRequired)));
    assert_eq!(f.evidence().await, 0);
    f.device.assert_transfers(1);
}

#[tokio::test]
async fn bed_clearance_rechecks_both_copies_and_the_current_grant() {
    let f = Fixture::new().await;
    f.stage().await;
    let review = f.review().await.unwrap();
    let stored = f.device.stored.lock().unwrap().take();
    assert!(matches!(f.clear(&review).await, Err(Error::Unverified)));
    *f.device.stored.lock().unwrap() = stored;
    let review = f.review().await.unwrap();
    let hold = Reference {
        id: f.job.id,
        profile: f.w.owner,
        target: Target::Artifact(f.artifact),
    };
    hold.apply(&f.projects.db.pool, Change::Cancel)
        .await
        .unwrap();
    assert!(matches!(f.clear(&review).await, Err(Error::Conflict)));
    sqlx::query("update profiles set access_version=access_version+1 where id=$1")
        .bind(f.w.owner)
        .execute(&f.w.db.pool)
        .await
        .unwrap();
    assert!(matches!(f.clear(&review).await, Err(Error::Unauthorized)));
    assert_eq!(f.evidence().await, 0);
    f.device.assert_transfers(1);
}
