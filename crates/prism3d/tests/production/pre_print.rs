use super::*;
use crate::plate_camera::Camera;
use prism3d::production::PlateAdvisory;

async fn configured() -> (Fixture, Arc<Camera>) {
    let (camera, cameras, url) = Camera::serve().await;
    let f = Fixture::with_options(common::Options {
        cameras,
        ..Default::default()
    })
    .await;
    Camera::configure(&f.w.db.pool, f.job.printer_id, &url).await;
    (f, camera)
}

#[tokio::test]
async fn only_a_verified_review_checks_the_camera_and_never_supplies_an_answer() {
    let (f, camera) = configured().await;
    assert!(matches!(f.review().await, Err(Error::ReviewRequired)));
    f.stage().await;
    let wrong = f
        .projects
        .stage
        .review_bed(&f.w.app.state, &f.w.admin, f.job.id)
        .await;
    assert!(matches!(wrong, Err(Error::Forbidden)));
    assert_eq!(camera.count.load(Ordering::SeqCst), 0);
    for (scene, expected) in [
        (0, PlateAdvisory::Match),
        (1, PlateAdvisory::Change),
        (2, PlateAdvisory::Lighting),
        (4, PlateAdvisory::Unavailable),
    ] {
        camera.scene.store(scene, Ordering::SeqCst);
        let review = f.review().await.unwrap();
        assert_eq!(review.plate_advisory(), Some(expected));
        assert_eq!(f.evidence().await, 0);
        assert!(matches!(
            f.answer(&f.w.member, &review, BedCheck::NotClear).await,
            Err(Error::BedNotClear)
        ));
    }
    assert_eq!(camera.count.load(Ordering::SeqCst), 4);
    assert_eq!(f.device.starts.load(Ordering::SeqCst), 0);
    f.device.assert_transfers(1);
    let review = f.review().await.unwrap();
    f.clear(&review).await.unwrap();
    assert_eq!(f.evidence().await, 1);
    assert_eq!(camera.count.load(Ordering::SeqCst), 5);
}

#[tokio::test]
async fn a_slow_camera_holds_no_job_lock_and_cannot_supersede_a_new_review() {
    let (f, camera) = configured().await;
    f.stage().await;
    camera.scene.store(3, Ordering::SeqCst);
    let replace = async {
        camera.waiting.notified().await;
        sqlx::query("update printers set pre_print_enabled=false, plate_check_revision=gen_random_uuid() where id=$1")
            .bind(f.job.printer_id).execute(&f.w.db.pool).await.unwrap();
        let new = f.review().await.unwrap();
        assert_eq!(new.plate_advisory(), None);
        camera.release.notify_one();
        new
    };
    let (late, new) = tokio::time::timeout(Duration::from_secs(8), async {
        tokio::join!(f.review(), replace)
    })
    .await
    .unwrap();
    assert!(matches!(late, Err(Error::ReviewRequired)));
    f.clear(&new).await.unwrap();
    assert_eq!(camera.count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_camera_change_discards_a_late_comparison_without_claiming_clearance() {
    let (f, camera) = configured().await;
    f.stage().await;
    camera.scene.store(3, Ordering::SeqCst);
    let rotate = async {
        camera.waiting.notified().await;
        sqlx::query("update printers set camera_rotation=180 where id=$1")
            .bind(f.job.printer_id)
            .execute(&f.w.db.pool)
            .await
            .unwrap();
        camera.release.notify_one();
    };
    let (review, ()) = tokio::time::timeout(Duration::from_secs(8), async {
        tokio::join!(f.review(), rotate)
    })
    .await
    .unwrap();
    assert_eq!(
        review.unwrap().plate_advisory(),
        Some(PlateAdvisory::Unavailable)
    );
    assert_eq!(f.evidence().await, 0);
}
