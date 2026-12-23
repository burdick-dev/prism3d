use super::*;

async fn fixture() -> (test_support::Postgres, Uuid) {
    let db = test_support::postgres().await;
    crate::migrate(&db.pool).await.unwrap();
    let clip=sqlx::query_scalar(
        "with job as (insert into jobs(id) values(gen_random_uuid()) returning id)
         insert into timelapses(job_id,printer_id,printer_name,name,kind,state,video,duration)
         select id,gen_random_uuid(),'Studio','Vase','layers','ready','original',1 from job returning id"
    ).fetch_one(&db.pool).await.unwrap();
    (db, clip)
}

#[tokio::test]
async fn canceled_results_cannot_replace_a_newer_render_or_the_original() {
    let (db, clip) = fixture().await;
    let current:Uuid=sqlx::query_scalar(
        "insert into timelapse_renders(clip_id,state,music) values($1,'running','audio') returning id"
    ).bind(clip).fetch_one(&db.pool).await.unwrap();
    let movie = Movie {
        bytes: b"discarded".to_vec(),
        duration: 2.0,
    };
    edit(&db.pool, clip, Uuid::new_v4(), true, Ok(movie))
        .await
        .unwrap();
    let state: (String, Vec<u8>) = sqlx::query_as(
        "select r.state,t.video from timelapse_renders r join timelapses t on t.id=r.clip_id",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(state, ("running".into(), b"original".to_vec()));
    edit(&db.pool, clip, current, true, Err("Unreadable track"))
        .await
        .unwrap();
    let failed:bool=sqlx::query_scalar("select state='failed' and music is null and error='Unreadable track' from timelapse_renders")
        .fetch_one(&db.pool).await.unwrap();
    assert!(failed);
}

#[tokio::test]
async fn a_changed_native_recording_must_be_rediscovered_and_reviewed() {
    let (db, clip) = fixture().await;
    sqlx::query(
        "update timelapses set kind='bambu', state='processing',video=null,
        confirmed_end=true,selected_file='{\"name\":\"old.avi\"}'",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    original(&db.pool, clip, Err("recording_changed"))
        .await
        .unwrap();
    let review: bool = sqlx::query_scalar(
        "select state='failed' and selected_file is null and not confirmed_end from timelapses",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert!(review);
}
