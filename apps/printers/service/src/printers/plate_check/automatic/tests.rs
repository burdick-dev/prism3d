use super::*;
use crate::database::query_pool;
use crate::printers::{bambu, camera, jobs::Jobs, store as printers};
use crate::test_database::Database;
use sea_query::{Expr, ExprTrait, Query};
use serde_json::json;
use std::time::Duration;

async fn fixture(pool: &Pool, protocol: &str, model: &str, enabled: bool) -> Uuid {
    let id = Uuid::new_v4();
    let query = Query::insert()
        .into_table("printers")
        .columns([
            "id",
            "name",
            "address",
            "protocol",
            "model",
            "plate_check_area",
            "pre_print_enabled",
        ])
        .values_panic([
            Expr::val(id),
            Expr::val("Bench"),
            Expr::val("printer.invalid"),
            Expr::val(protocol),
            Expr::val(model),
            Expr::val(json!([[0, 0], [1, 0], [1, 1], [0, 1]])),
            Expr::val(enabled),
        ])
        .take();
    query_pool!(pool, query, query_with, execute).unwrap();
    id
}

#[cfg(unix)]
#[tokio::test]
async fn a_review_probe_requires_opt_in_and_expires_with_its_calibration() {
    let db = Database::new().await;
    let pool = &db.pool;
    let id = fixture(pool, "moonraker", "snapmaker-u1", false).await;
    let mut reference = Vec::new();
    image::DynamicImage::new_rgb8(8, 8)
        .write_with_encoder(image::codecs::jpeg::JpegEncoder::new(&mut reference))
        .unwrap();
    let initial = store::read(pool.begin().await.unwrap(), id).await.unwrap();
    let initial = store::save(
        pool.begin().await.unwrap(),
        id,
        initial.revision,
        store::Update::Add(initial.area.unwrap(), "Empty".into(), reference.clone()),
    )
    .await
    .unwrap();
    assert_eq!(initial.references.len(), 1);
    assert_eq!(initial.references[0].image, reference);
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

    let query = Query::update()
        .table("printers")
        .value("camera_rotation", 90_i16)
        .and_where(Expr::col("id").eq(id))
        .take();
    query_pool!(pool, query, query_with, execute).unwrap();
    let mut review = pool.begin().await.unwrap();
    assert!(
        !Probe::current(&mut review, id, probe.revision())
            .await
            .unwrap()
    );
    assert!(Probe::configured(&mut review, id).await.unwrap().is_none());
    let reset = store::read(review, id).await.unwrap();
    assert!(reset.area.is_none());
    assert!(reset.references.is_empty());
}

#[tokio::test]
async fn a_late_verdict_cannot_follow_a_reprint_or_the_first_layer() {
    let db = Database::new().await;
    let pool = &db.pool;
    let id = fixture(pool, "bambu", "bambu-x1c", true).await;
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
        let mut tx = pool.begin().await.unwrap();
        assert!(
            store::claim(&mut tx, id, binding, job, revision)
                .await
                .unwrap()
        );
        tx.commit().await.unwrap();
        active = Some((job, revision));
    }
    let (job, revision) = active.unwrap();
    printers::record(pool, &printer, &report(2, 1))
        .await
        .unwrap();
    reject_late(pool, id, binding, job, revision).await;
    let mut tx = pool.begin().await.unwrap();
    assert!(
        !store::claim(&mut tx, id, binding, job, revision)
            .await
            .unwrap()
    );
    tx.commit().await.unwrap();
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

async fn reject_late(pool: &Pool, id: Uuid, binding: Uuid, job: Uuid, revision: Uuid) {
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
