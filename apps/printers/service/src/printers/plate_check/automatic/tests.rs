use super::*;
use crate::printers::{bambu, camera, jobs::Jobs, store as printers};
use std::time::Duration;

#[cfg(unix)]
#[tokio::test]
async fn a_review_probe_requires_opt_in_and_expires_with_its_calibration() {
    let db = test_support::machines_database().await;
    let pool = &db.pool;
    let id: Uuid = sqlx::query_scalar(
        "insert into printers(id,name,address,protocol,model,plate_check_area)
         values(gen_random_uuid(),'Bench','printer.invalid','moonraker','snapmaker-u1',
                '[[0,0],[1,0],[1,1],[0,1]]') returning id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let mut reference = Vec::new();
    image::DynamicImage::new_rgb8(8, 8)
        .write_with_encoder(image::codecs::jpeg::JpegEncoder::new(&mut reference))
        .unwrap();
    sqlx::query("insert into plate_references(printer_id,name,image) values($1,'Empty',$2)")
        .bind(id)
        .bind(reference)
        .execute(pool)
        .await
        .unwrap();

    let initial = store::read(pool.begin().await.unwrap(), id).await.unwrap();
    let mut review = pool.begin().await.unwrap();
    assert!(Probe::configured(&mut review, id).await.unwrap().is_none());
    assert!(
        !Probe::current(&mut review, id, initial.revision)
            .await
            .unwrap()
    );
    review.commit().await.unwrap();

    let enabled = store::save(
        pool.begin().await.unwrap(),
        id,
        initial.revision,
        store::Update::Automatic(true),
    )
    .await
    .unwrap();
    let mut review = pool.begin().await.unwrap();
    let probe = Probe::configured(&mut review, id).await.unwrap().unwrap();
    assert_eq!(probe.revision(), enabled.revision);
    assert_eq!(probe.calibration.trigger.as_deref(), Some("review"));
    assert!(
        !Probe::current(&mut review, id, initial.revision)
            .await
            .unwrap()
    );
    assert!(
        Probe::current(&mut review, id, probe.revision())
            .await
            .unwrap()
    );
    review.commit().await.unwrap();

    sqlx::query("update printers set camera_rotation=90 where id=$1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    let mut review = pool.begin().await.unwrap();
    assert!(
        !Probe::current(&mut review, id, probe.revision())
            .await
            .unwrap()
    );
    assert!(Probe::configured(&mut review, id).await.unwrap().is_none());
}

#[tokio::test]
async fn a_late_verdict_cannot_follow_a_reprint_or_the_first_layer() {
    let db = test_support::postgres().await;
    crate::migrate(&db.pool).await.unwrap();
    let pool = &db.pool;
    let id: Uuid = sqlx::query_scalar(
        "insert into printers(id,name,address,protocol,model,plate_check_area,pre_print_enabled)
         values(gen_random_uuid(),'Atlas','printer.invalid','bambu','bambu-x1c',
                '[[0,0],[1,0],[1,1],[0,1]]',true) returning id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let printer = printers::connection(pool, id).await.unwrap().unwrap();
    let binding = printer.revision;
    let mut jobs = Jobs::new(id);
    let report = |native, layer| {
        bambu::parse_report(&serde_json::json!({
            "print":{"gcode_state":"RUNNING","subtask_id":native,"subtask_name":"same","layer_num":layer,"stg_cur":2}
        }))
    };
    let mut active = None;
    for native in [1, 2] {
        let update = report(native, 0);
        printers::record(pool, &printer, &update).await.unwrap();
        // The card is published before the session opens the replacement job.
        if let Some((job, revision)) = active {
            reject_late(pool, id, binding, job, revision).await;
        }
        jobs.observe(pool, &update).await.unwrap();
        let (job, revision) = jobs.take_preparation().unwrap();
        let mut connection = pool.acquire().await.unwrap();
        assert!(
            store::claim(&mut connection, id, binding, job, revision)
                .await
                .unwrap()
        );
        active = Some((job, revision));
    }
    let (job, revision) = active.unwrap();
    printers::record(pool, &printer, &report(2, 1))
        .await
        .unwrap();
    reject_late(pool, id, binding, job, revision).await;
    // A queued worker may not open a camera after the observation expires.
    preparation(
        pool,
        &Cameras::new(Duration::ZERO),
        id,
        binding,
        job,
        revision,
    )
    .await
    .unwrap();
    reject_late(pool, id, binding, job, revision).await;
}

async fn reject_late(pool: &PgPool, id: Uuid, binding: Uuid, job: Uuid, revision: Uuid) {
    store::publish(pool, id, binding, job, revision, PlateAdvisory::Match)
        .await
        .unwrap();
    let source = printers::camera(pool, id).await.unwrap().unwrap();
    assert_ne!(source.automatic_context, job);
    assert!(
        camera::fresh_frame(
            pool,
            &Cameras::new(Duration::ZERO),
            id,
            source.external.still_revision,
            Some((revision, job))
        )
        .await
        .is_none()
    );
    assert!(
        printers::printer(pool, id)
            .await
            .unwrap()
            .unwrap()
            .preparation_result
            .is_none()
    );
}
