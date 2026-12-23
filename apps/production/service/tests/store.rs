use production_service::{StartError, Store};

#[tokio::test]
async fn opening_another_owners_database_refuses_before_creating_tables() {
    let db = test_support::postgres().await;
    sqlx::query("create table files(id uuid primary key)")
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(matches!(
        Store::connect(&db.url).await,
        Err(StartError::NotDedicated)
    ));
    let touched: bool =
        sqlx::query_scalar("select to_regclass('public._sqlx_migrations') is not null")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(!touched);
}

#[tokio::test]
async fn only_one_reservation_can_hold_a_physical_machine_at_once() {
    let db = test_support::postgres().await;
    let _store = Store::connect(&db.url).await.unwrap();
    let requests: Vec<uuid::Uuid> = sqlx::query_scalar(
        "with a as (
            insert into submissions(submitter,grant_revision,submission_key)
            values(gen_random_uuid(),gen_random_uuid(),gen_random_uuid()) returning id
         )
         insert into plate_requests(id,submission_id,artifact_id,copies,requirements)
         select gen_random_uuid(),a.id,gen_random_uuid(),1,'{\"format\":\"gcode\"}'
         from a cross join generate_series(1,2) returning id",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    let machine = uuid::Uuid::new_v4();
    let reserve = |request| {
        sqlx::query("insert into reservations(id,request_id,printer_id) values(gen_random_uuid(),$1,$2) on conflict do nothing")
            .bind(request)
            .bind(machine)
            .execute(&db.pool)
    };
    let (a, b) = tokio::try_join!(reserve(requests[0]), reserve(requests[1])).unwrap();
    assert_eq!(a.rows_affected() + b.rows_affected(), 1);
}
