use super::*;
use chrono::{DateTime, Utc};

use crate::test_database::Database;

async fn saved_job(db: &mut Transaction<'_>, owner: Uuid) -> Uuid {
    let id = Uuid::new_v4();
    let add = Query::insert()
        .into_table("jobs")
        .columns(["id", "printer_id"])
        .values_panic([Expr::val(id), Expr::val(owner)])
        .take();
    query_tx!(db, add, query_with, execute).unwrap();
    id
}

#[tokio::test]
async fn standby_status_cannot_make_a_printer_with_an_open_job_available_to_production() {
    let db = Database::new().await;
    let id = Uuid::new_v4();
    let register = Query::insert()
        .into_table(PRINTERS)
        .columns(["id", "name", "address", "model", "status", "job_state"])
        .values_panic([
            Expr::val(id),
            Expr::val("Fixture"),
            Expr::val("fixture"),
            Expr::val("H2D"),
            Expr::val("connected"),
            Expr::val("standby"),
        ])
        .returning(Query::returning().columns(["connection_revision", "bed_revision"]))
        .take();
    let (revision, bed): (Uuid, Uuid) =
        query_pool!(&db.pool, register, query_as_with, fetch_one).unwrap();
    let mut tx = db.pool.begin().await.unwrap();
    let idle = lock_idle(&mut tx, id).await.unwrap().unwrap();
    assert_eq!(
        (idle.revision, idle.model.as_deref(), idle.bed_revision),
        (revision, Some("H2D"), bed)
    );
    let job = saved_job(&mut tx, id).await;
    assert!(lock_idle(&mut tx, id).await.unwrap().is_none());
    let unavailable = Query::update()
        .table(PRINTERS)
        .value("status", "unavailable")
        .and_where(Expr::col("id").eq(id))
        .take();
    query_tx!(&mut tx, unavailable, query_with, execute).unwrap();
    let ended = Query::update()
        .table("jobs")
        .value("ended_at", tx.now())
        .and_where(Expr::col("id").eq(job))
        .take();
    query_tx!(&mut tx, ended, query_with, execute).unwrap();
    assert!(lock_idle(&mut tx, id).await.unwrap().is_none());
}

#[tokio::test]
async fn only_a_clear_for_the_current_finished_print_changes_the_saved_plate_state() {
    let db = Database::new().await;
    let id = Uuid::new_v4();
    let ended = DateTime::<Utc>::from_timestamp_micros(200_000_152).unwrap();
    let register = Query::insert()
        .into_table(PRINTERS)
        .columns([
            "id",
            "name",
            "address",
            "job_state",
            "job_ended_at",
            "plate_cleared",
        ])
        .values_panic([
            Expr::val(id),
            Expr::val("Fixture"),
            Expr::val("fixture"),
            Expr::val("complete"),
            Expr::val(ended),
            Expr::val(false),
        ])
        .take();
    query_pool!(&db.pool, register, query_with, execute).unwrap();
    let mut tx = db.pool.begin().await.unwrap();
    assert!(!clear_plate(&mut tx, id, Some(200.000_151)).await.unwrap());
    tx.commit().await.unwrap();
    assert!(!printer(&db.pool, id).await.unwrap().unwrap().plate_cleared);
    let card = printer(&db.pool, id).await.unwrap().unwrap();
    assert_eq!(card.job_ended_at, Some(200.000_152));
    let mut tx = db.pool.begin().await.unwrap();
    assert!(clear_plate(&mut tx, id, card.job_ended_at).await.unwrap());
    tx.commit().await.unwrap();
    assert!(printer(&db.pool, id).await.unwrap().unwrap().plate_cleared);
}

#[tokio::test]
async fn removing_an_unregistered_printer_preserves_its_assigned_jobs() {
    let db = Database::new().await;
    let id = Uuid::new_v4();
    let register = Query::insert()
        .into_table(PRINTERS)
        .columns(["id", "name"])
        .values_panic([Expr::val(id), Expr::val("Unregistered")])
        .take();
    let mut tx = db.pool.begin().await.unwrap();
    query_tx!(&mut tx, register, query_with, execute).unwrap();
    let job = saved_job(&mut tx, id).await;
    tx.commit().await.unwrap();
    assert_eq!(
        remove(db.pool.begin().await.unwrap(), id).await.unwrap(),
        Removed::Missing
    );
    let saved = Query::select()
        .column("printer_id")
        .from("jobs")
        .and_where(Expr::col("id").eq(job))
        .take();
    let owner: Uuid = query_pool!(&db.pool, saved, query_scalar_with, fetch_one).unwrap();
    assert_eq!(owner, id);
}
