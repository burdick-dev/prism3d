use super::*;
use crate::printers::timelapses;
use crate::test_database::Database;

async fn recording(pool: &Pool) -> (Uuid, Uuid) {
    let mut tx = pool.begin().await.unwrap();
    let job = Uuid::new_v4();
    let printer = Uuid::new_v4();
    let binding = Uuid::new_v4();
    let stmt = Query::insert()
        .into_table("printers")
        .columns(["id", "name", "timelapse_mode", "connection_revision"])
        .values([
            Expr::val(printer),
            Expr::val("Atlas"),
            Expr::val("layers"),
            Expr::val(binding),
        ])
        .unwrap()
        .take();
    query_tx!(&mut tx, stmt, query_with, execute).unwrap();
    let stmt = Query::insert()
        .into_table("jobs")
        .columns(["id", "printer_id", "observed_binding"])
        .values([Expr::val(job), Expr::val(printer), Expr::val(binding)])
        .unwrap()
        .take();
    query_tx!(&mut tx, stmt, query_with, execute).unwrap();
    assert!(timelapses::open(&mut tx, job).await.unwrap());
    tx.commit().await.unwrap();
    (job, printer)
}

async fn captured(pool: &Pool) -> (Option<i32>, i64, Vec<(i32, Vec<u8>)>) {
    let clip = Query::select()
        .columns(["layers", "frame_bytes"])
        .from("timelapses")
        .take();
    let (layers, bytes) = query_pool!(pool, clip, query_as_with, fetch_one).unwrap();
    let frames = Query::select()
        .columns(["layer", "jpeg"])
        .from("timelapse_frames")
        .order_by("layer", sea_query::Order::Asc)
        .take();
    let frames = query_pool!(pool, frames, query_as_with, fetch_all).unwrap();
    (layers, bytes, frames)
}

#[tokio::test]
async fn late_layers_and_frames_from_a_replaced_camera_cannot_spend_the_budget() {
    let db = Database::new().await;
    let (job, printer) = recording(&db.pool).await;
    assert!(
        save_frame(&db.pool, job, 2, &[0, 0xff, 0x80])
            .await
            .unwrap()
    );
    assert!(!save_frame(&db.pool, job, 1, b"late").await.unwrap());
    let stmt = Query::update()
        .table("printers")
        .value("still_revision", Uuid::new_v4())
        .and_where(Expr::col("id").eq(printer))
        .take();
    query_pool!(&db.pool, stmt, query_with, execute).unwrap();
    assert!(!save_frame(&db.pool, job, 3, b"stale").await.unwrap());
    assert_eq!(
        captured(&db.pool).await,
        (Some(1), 3, vec![(2, vec![0, 0xff, 0x80])])
    );
}

#[tokio::test]
async fn a_refused_frame_insert_rolls_back_the_accepted_byte_and_layer_counts() {
    let db = Database::new().await;
    let (job, _) = recording(&db.pool).await;
    let error = save_frame(&db.pool, job, 1, b"").await.unwrap_err();
    assert!(error.as_database_error().unwrap().is_check_violation());
    assert_eq!(captured(&db.pool).await, (None, 0, vec![]));
    assert!(save_frame(&db.pool, job, 1, b"ok").await.unwrap());
    assert_eq!(
        captured(&db.pool).await,
        (Some(1), 2, vec![(1, b"ok".to_vec())])
    );
}
