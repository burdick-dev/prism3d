use super::*;
use crate::printers::timelapses::fixtures;
use crate::test_database::Database;
use chrono::DateTime;
use serde_json::json;

#[tokio::test]
async fn gallery_projects_only_public_choice_and_render_fields_in_exact_capture_order() {
    let db = Database::new().await;
    let (older, _) = fixtures::clip(&db.pool, b"original").await;
    let (review, _) = fixtures::clip(&db.pool, b"original").await;
    let render = fixtures::render(&db.pool, older, "running", 63, Some(b"private music")).await;
    let choice = Uuid::new_v4();
    let set_time = |id, micros| {
        Query::update()
            .table("timelapses")
            .value(
                "created_at",
                DateTime::from_timestamp(1_704_067_200, micros).unwrap(),
            )
            .and_where(Expr::col("id").eq(id))
            .take()
    };
    query_pool!(&db.pool, set_time(older, 1000), query_with, execute).unwrap();
    let stmt = set_time(review, 2000)
        .value("state", "review")
        .value(
            "choices",
            json!([{
                "id": choice, "name": "one.avi", "size": 42, "modified": 1_704_067_200
            }]),
        )
        .take();
    query_pool!(&db.pool, stmt, query_with, execute).unwrap();
    let result = serde_json::to_value(library(&db.pool).await.unwrap()).unwrap();
    let clips = result["clips"].as_array().unwrap();
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0]["id"], json!(review));
    assert_eq!(clips[0]["created_at"], json!(1_704_067_200.000_002));
    assert_eq!(
        clips[0]["choices"],
        json!([{ "id": choice, "name": "one.avi" }])
    );
    assert_eq!(clips[0]["render"], serde_json::Value::Null);
    assert_eq!(clips[1]["id"], json!(older));
    assert_eq!(clips[1]["choices"], json!([]));
    assert_eq!(
        clips[1]["render"],
        json!({"id": render, "progress": 63, "state": "running", "error": null})
    );
}

#[tokio::test]
async fn capture_preferences_keep_each_mode_paired_with_its_locked_printer() {
    let db = Database::new().await;
    let (bambu, other) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let stmt = Query::insert()
        .into_table("printers")
        .columns(["id", "name", "protocol", "address"])
        .values([
            Expr::val(bambu),
            Expr::val("A"),
            Expr::val("bambu"),
            Expr::val("127.0.0.1"),
        ])
        .unwrap()
        .values([
            Expr::val(other),
            Expr::val("B"),
            Expr::val("moonraker"),
            Expr::val("127.0.0.2"),
        ])
        .unwrap()
        .take();
    query_pool!(&db.pool, stmt, query_with, execute).unwrap();

    let mut tx = db.pool.begin().await.unwrap();
    let ids = [other, bambu];
    assert_eq!(
        lock_printers(&mut tx, &ids).await.unwrap(),
        [(bambu, true, "off".into()), (other, false, "off".into())]
    );
    save(&mut tx, &ids, &["layers".into(), "bambu".into()])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let library = library(&db.pool).await.unwrap();
    let modes: Vec<_> = library
        .printers
        .iter()
        .map(|printer| (printer.id, printer.mode.as_str()))
        .collect();
    assert_eq!(modes, [(bambu, "bambu"), (other, "layers")]);
}
