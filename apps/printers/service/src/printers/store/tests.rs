use super::*;

#[tokio::test]
async fn standby_status_cannot_make_a_printer_with_an_open_job_available_to_production() {
    let db = test_support::postgres().await;
    crate::migrate(&db.pool).await.unwrap();
    let (id, revision, bed): (Uuid, Uuid, Uuid) = sqlx::query_as(
        "insert into printers (id,name,address,model,status,job_state)
         values (gen_random_uuid(),'Fixture','fixture','H2D','connected','standby')
         returning id, connection_revision, bed_revision",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let mut conn = db.pool.acquire().await.unwrap();
    let idle = lock_idle(&mut conn, id).await.unwrap().unwrap();
    assert_eq!(
        (idle.revision, idle.model.as_deref(), idle.bed_revision),
        (revision, Some("H2D"), bed)
    );
    sqlx::query("insert into jobs (id,printer_id) values (gen_random_uuid(),$1)")
        .bind(id)
        .execute(&mut *conn)
        .await
        .unwrap();
    assert!(lock_idle(&mut conn, id).await.unwrap().is_none());
    sqlx::query("update printers set status = 'unavailable' where id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::query("update jobs set ended_at = now() where printer_id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await
        .unwrap();
    assert!(lock_idle(&mut conn, id).await.unwrap().is_none());
}

#[tokio::test]
async fn only_a_clear_for_the_current_finished_print_changes_the_saved_plate_state() {
    let db = test_support::postgres().await;
    crate::migrate(&db.pool).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "insert into printers (id,name,address,job_state,job_ended_at,plate_cleared)
         values (gen_random_uuid(),'Fixture','fixture','complete',to_timestamp(200),false)
         returning id",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let mut conn = db.pool.acquire().await.unwrap();
    assert!(!clear_plate(&mut conn, id, Some(100.0)).await.unwrap());
    assert!(!printer(&db.pool, id).await.unwrap().unwrap().plate_cleared);
    assert!(clear_plate(&mut conn, id, Some(200.0)).await.unwrap());
    assert!(printer(&db.pool, id).await.unwrap().unwrap().plate_cleared);
}

#[tokio::test]
async fn removing_an_unregistered_printer_preserves_its_assigned_jobs() {
    let db = test_support::postgres().await;
    crate::migrate(&db.pool).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "insert into printers (id,name) values (gen_random_uuid(),'Unregistered') returning id",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let job: Uuid = sqlx::query_scalar(
        "insert into jobs (id,printer_id) values (gen_random_uuid(),$1) returning id",
    )
    .bind(id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        remove(db.pool.begin().await.unwrap(), id).await.unwrap(),
        Removed::Missing
    );
    let owner: Uuid = sqlx::query_scalar("select printer_id from jobs where id = $1")
        .bind(job)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(owner, id);
}
