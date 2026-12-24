use super::*;

use crate::printers::store;
use crate::test_database::Database;

async fn printer(pool: &Pool) -> Connection {
    let id = Uuid::new_v4();
    let add = Query::insert()
        .into_table(PRINTERS)
        .columns(["id", "name", "address"])
        .values_panic([
            Expr::val(id),
            Expr::val("Printer"),
            Expr::val("printer.test"),
        ])
        .take();
    query_pool!(pool, add, query_with, execute).unwrap();
    store::connection(pool, id).await.unwrap().unwrap()
}

fn webcam(uid: &str) -> Webcam {
    Webcam {
        uid: uid.into(),
        name: uid.into(),
        service: "mjpegstreamer".into(),
        enabled: true,
        url: Some(format!("http://192.0.2.1/{uid}")),
        signaling: None,
        peer: "192.0.2.1".parse().unwrap(),
        rotation: 0,
        flip_horizontal: false,
        flip_vertical: false,
        aspect_ratio: None,
    }
}

async fn select(pool: &Pool, id: Uuid, source: &str) -> ApiResult<()> {
    let mut tx = pool.begin().await.unwrap();
    save_camera(
        &mut tx,
        id,
        CameraEdit {
            primary: Some(Primary::Select(source.into())),
            kind: None,
            snapshot: None,
            moonraker: true,
        },
    )
    .await?;
    tx.commit().await.unwrap();
    Ok(())
}

#[tokio::test]
async fn repeated_reports_keep_the_revision_and_reordering_keeps_the_automatic_camera() {
    let db = Database::new().await;
    let pool = &db.pool;
    let p = printer(pool).await;
    select(pool, p.id, "automatic").await.unwrap();
    let reported = vec![webcam("first"), webcam("second")];
    record_webcams(pool, &p, Some(reported.clone()))
        .await
        .unwrap();
    let first = store::printer(pool, p.id).await.unwrap().unwrap();
    record_webcams(pool, &p, Some(reported)).await.unwrap();
    let same = store::printer(pool, p.id).await.unwrap().unwrap();
    assert_eq!(same.overlay_revision, first.overlay_revision);

    record_webcams(pool, &p, Some(vec![webcam("second"), webcam("first")]))
        .await
        .unwrap();
    let reordered = store::printer(pool, p.id).await.unwrap().unwrap();
    assert_ne!(reordered.overlay_revision, first.overlay_revision);
    assert_eq!(reordered.discovery.view().unwrap().shown, "first");
}

#[tokio::test]
async fn a_disappeared_camera_can_be_kept_but_not_newly_selected() {
    let db = Database::new().await;
    let pool = &db.pool;
    let p = printer(pool).await;
    record_webcams(pool, &p, Some(vec![webcam("first"), webcam("second")]))
        .await
        .unwrap();
    select(pool, p.id, "uid:first").await.unwrap();
    record_webcams(pool, &p, None).await.unwrap();
    let withdrawn = store::printer(pool, p.id).await.unwrap().unwrap();
    assert!(withdrawn.discovery.view().is_none());
    assert!(matches!(
        select(pool, p.id, "uid:second").await,
        Err(ApiError::Refused("camera"))
    ));
    select(pool, p.id, "uid:first").await.unwrap();
    let kept = store::printer(pool, p.id).await.unwrap().unwrap();
    assert_eq!(kept.overlay_revision, withdrawn.overlay_revision);
}
