use super::*;

const BROKEN_VIDEO: &[u8] = b"not a video";

async fn saved_clip() -> (test_support::Postgres, Uuid, Uuid) {
    let db = test_support::postgres().await;
    crate::migrate(&db.pool).await.unwrap();
    let (clip, revision) = sqlx::query_as(
        "with job as (insert into jobs(id) values(gen_random_uuid()) returning id)
         insert into timelapses(job_id,printer_id,printer_name,name,kind,state,video,duration)
         select id,gen_random_uuid(),'Studio','Vase','layers','ready',$1,2 from job returning id,revision",
    )
    .bind(BROKEN_VIDEO)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    (db, clip, revision)
}

#[tokio::test]
async fn timelapse_worker_resumes_a_running_edit_but_preserves_an_unreadable_original() {
    let (db, clip, revision) = saved_clip().await;
    sqlx::query(
        "insert into timelapse_renders(clip_id,state,progress,replace_original,music)
         values($1,'running',64,true,$2)",
    )
    .bind(clip)
    .bind([1_u8, 2].as_slice())
    .execute(&db.pool)
    .await
    .unwrap();

    let sessions = Sessions::new(Duration::from_secs(1));
    assert!(next(&db.pool, &sessions).await.unwrap());
    let state: (String, i32, Option<Vec<u8>>) =
        sqlx::query_as("select state,progress,music from timelapse_renders where clip_id=$1")
            .bind(clip)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(state, ("failed".into(), 0, None));
    assert!(!next(&db.pool, &sessions).await.unwrap());
    assert_original(&db.pool, clip, revision).await;
}

#[tokio::test]
async fn timelapse_worker_does_not_restart_an_edit_canceled_after_selection() {
    let (db, clip, revision) = saved_clip().await;
    let render: Uuid = sqlx::query_scalar(
        "insert into timelapse_renders(clip_id,state,replace_original)
         values($1,'queued',true) returning id",
    )
    .bind(clip)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    sqlx::query("delete from timelapse_renders where id=$1")
        .bind(render)
        .execute(&db.pool)
        .await
        .unwrap();

    edit(&db.pool, clip, render).await.unwrap();
    let renders: i64 = sqlx::query_scalar("select count(*) from timelapse_renders")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(renders, 0);
    assert_original(&db.pool, clip, revision).await;
}

async fn assert_original(pool: &PgPool, clip: Uuid, revision: Uuid) {
    let original: (Uuid, String, Vec<u8>) =
        sqlx::query_as("select revision,kind,video from timelapses where id=$1")
            .bind(clip)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(original, (revision, "layers".into(), BROKEN_VIDEO.to_vec()));
    let clips: i64 = sqlx::query_scalar("select count(*) from timelapses")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(clips, 1);
}
