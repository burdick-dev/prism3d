use super::*;
use crate::printers::{bambu, camera, jobs::Jobs, store as printers};
use std::time::Duration;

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
