use super::*;
use crate::printers::store;

/// Seed an acknowledgement from the Production side without linking its release.
async fn accepted_dispatch(pool: &PgPool, printer: Uuid) -> (Uuid, Uuid) {
    sqlx::query_as(
        "with
         submission as (
           insert into production_submissions (submitter,grant_version,submission_key)
           values (gen_random_uuid(),1,gen_random_uuid()) returning id,submitter
         ), request as (
           insert into production_requests (id,submission_id,artifact_id,copies,requirements)
           select gen_random_uuid(),id,gen_random_uuid(),1,'{\"format\":\"gcode\"}' from submission
           returning id,artifact_id,requirements
         ), claim as (
           insert into production_jobs (id,request_id,printer_id)
           select gen_random_uuid(),id,$1 from request returning id
         ), review as (
           insert into production_bed_reviews
             (job_id,request_id,artifact_id,original_sha256,transfer_id,printer_id,
              printer_revision,bed_revision,operator_id,grant_version,requirements,tool,surface)
           select claim.id,request.id,artifact_id,decode(repeat('ab',32),'hex'),
                  gen_random_uuid(),p.id,p.connection_revision,p.bed_revision,
                  submitter,1,requirements,0,'textured_pei'
           from claim,request,submission,printers p where p.id=$1 returning id,job_id,transfer_id
         ), accepted as (
           insert into production_start_authorizations
             (review_id,job_id,confirmed_at,expires_at,claimed_at,attempted_at,result,
              reconciled_at,sending_at,acknowledged_at,expected_printer_job,original_size)
           select id,job_id,to_timestamp(100),to_timestamp(130),to_timestamp(101),
                  to_timestamp(102),'started',to_timestamp(105),to_timestamp(103),
                  to_timestamp(105),'42',456 from review returning review_id
         )
         select review.id,transfer_id from review join accepted on accepted.review_id=review.id",
    )
    .bind(printer)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn only_a_matching_native_observation_can_be_linked_to_an_acknowledged_dispatch() {
    let db = test_support::postgres().await;
    crate::migrate(&db.pool).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "insert into printers (id,name,protocol,address,model)
         values (gen_random_uuid(),'Fixture','moonraker','fixture','snapmaker-u1') returning id",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let printer = store::connection(&db.pool, id).await.unwrap().unwrap();
    let (review, transfer) = accepted_dispatch(&db.pool, id).await;
    let job: Uuid = sqlx::query_scalar(
        "insert into jobs (id,printer_id,printer_job_id,name,started_at)
         values (gen_random_uuid(),$1,'42','fixture.gcode',to_timestamp(104)) returning id",
    )
    .bind(id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let saved = "select dispatch_review_id from jobs where id=$1";
    for (started, size, expected) in [
        (108.0, 456, None),         // Reuse of native ID outside the accepted window.
        (104.0, 455, None),         // Another file of the same name.
        (104.0, 456, Some(review)), // The exact acknowledged dispatch.
    ] {
        let evidence = DispatchEvidence {
            file: "fixture.gcode".into(),
            transfer,
            started,
            size,
            native_id: "42".into(),
        };
        correlate(&db.pool, &printer, &evidence).await.unwrap();
        let linked: Option<Uuid> = sqlx::query_scalar(saved)
            .bind(job)
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert_eq!(linked, expected);
    }
}
