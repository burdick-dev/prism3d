//! Exercise the printer job, FTPS directory snapshot, stable-file check,
//! authenticated transfer and gallery publication as one workflow.
use super::*;
use crate::printers::{Sessions, timelapses};
use sqlx::PgPool;

async fn workshop(pool: &PgPool) -> Uuid {
    let mut tx = pool.begin().await.unwrap();
    let job = Uuid::new_v4();
    sqlx::query(
        "with printer as (
            insert into printers(id,name,address,protocol,model,serial,access_token,timelapse_mode)
            values(gen_random_uuid(),'Atlas','127.0.0.1:8883','bambu','bambu-x1c',$1,$2,'bambu')
            returning id,connection_revision
         )
         insert into jobs(id,name,printer_id,observed_printer_id,observed_binding,started_at)
         select $3,'vase.3mf',id,id,connection_revision,to_timestamp(1704067200) from printer",
    )
    .bind(SERIAL)
    .bind(CODE)
    .bind(job)
    .execute(&mut *tx)
    .await
    .unwrap();
    timelapses::open(&mut tx, job).await.unwrap();
    tx.commit().await.unwrap();
    job
}

async fn wait_for(pool: &PgPool, query: &'static str) {
    while !sqlx::query_scalar::<_, bool>(query)
        .fetch_one(pool)
        .await
        .unwrap()
    {
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

async fn record(pool: &PgPool, control: &TcpListener, listing: &[u8]) {
    let tls = acceptor(SERIAL);
    let mut peer = files_peer(control, &tls).await;
    transfer(&mut peer, &tls, MLSD, b"", 226).await;
    wait_for(pool, "select baseline is not null from timelapses").await;
    sqlx::query("update timelapses set confirmed_end=true")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("update jobs set ended_at=to_timestamp(1704067300)")
        .execute(pool)
        .await
        .unwrap();
    for _ in 0..2 {
        let mut peer = files_peer(control, &tls).await;
        transfer(&mut peer, &tls, MLSD, listing, 226).await;
        wait_for(pool, "select attempts>0 from timelapses").await;
        sqlx::query("update timelapses set available_at=now()")
            .execute(pool)
            .await
            .unwrap();
    }
}

async fn start(pool: &PgPool, port: u16) -> tokio::task::JoinHandle<()> {
    crate::migrate(pool).await.unwrap();
    workshop(pool).await;
    let sessions = Sessions::with_bambu_files_port(WAIT, port).trusting_bambu(trust());
    tokio::spawn(crate::run_timelapses(pool.clone(), sessions))
}

#[tokio::test]
async fn a_failed_listing_retries_after_the_print_and_eventually_reports_failure() {
    let db = test_support::postgres().await;
    let (control, port) = listener().await;
    let task = start(&db.pool, port.unwrap()).await;
    timeout(Duration::from_secs(15), async {
        // The first control connection closes before the welcome line.
        drop(control.accept().await.unwrap());
        wait_for(
            &db.pool,
            "select available_at>now() and attempts=0 from timelapses",
        )
        .await;
        sqlx::query("update jobs set ended_at=now()")
            .execute(&db.pool)
            .await
            .unwrap();
        sqlx::query("update timelapses set attempts=5,available_at=now()")
            .execute(&db.pool)
            .await
            .unwrap();
        drop(control.accept().await.unwrap());
        wait_for(
            &db.pool,
            "select state='failed' and video is null from timelapses",
        )
        .await;
    })
    .await
    .unwrap();
    task.abort();
}

#[tokio::test]
async fn two_stable_files_stay_in_review_without_downloading_either() {
    let db = test_support::postgres().await;
    let (control, port) = listener().await;
    let task = start(&db.pool, port.unwrap()).await;
    timeout(Duration::from_secs(20), async {
        let listing = [
            LISTING,
            b"type=file;size=8;modify=20240101000003; other.mp4\r\n",
        ]
        .concat();
        record(&db.pool, &control, &listing).await;
        wait_for(
            &db.pool,
            "select state='review' and jsonb_array_length(choices)=2 and video is null from timelapses",
        )
        .await;
    })
    .await
    .unwrap();
    task.abort();
}

#[tokio::test]
async fn a_native_recording_that_disappears_before_download_clears_the_selection() {
    let db = test_support::postgres().await;
    let (control, port) = listener().await;
    let task = start(&db.pool, port.unwrap()).await;
    timeout(Duration::from_secs(20), async {
        record(&db.pool, &control, LISTING).await;
        let tls = acceptor(SERIAL);
        let mut peer = files_peer(&control, &tls).await;
        // The two earlier listings agreed, but the recording is gone on the fresh control session.
        transfer(&mut peer, &tls, MLSD, b"", 226).await;
        wait_for(&db.pool, "select state='failed' from timelapses").await;
        let row: (bool, bool, bool) = sqlx::query_as(
            "select selected_file is null,confirmed_end,video is null from timelapses",
        )
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert_eq!(row, (true, false, true));
    })
    .await
    .unwrap();
    task.abort();
}

#[tokio::test]
async fn imports_one_new_bambu_video_and_keeps_it_with_the_print() {
    let Ok(sample) = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=blue:size=32x24:rate=24",
            "-frames:v",
            "12",
            "-c:v",
            "mpeg4",
            "-f",
            "avi",
            "pipe:1",
        ])
        .output()
    else {
        return;
    };
    assert!(sample.status.success());
    let db = test_support::postgres().await;
    let (control, port) = listener().await;
    let task = start(&db.pool, port.unwrap()).await;
    timeout(Duration::from_secs(25), async {
        let listing = format!(
            "type=file;size={};modify=20240101000001; {CLIP}\r\n",
            sample.stdout.len()
        );
        record(&db.pool, &control, listing.as_bytes()).await;
        let tls = acceptor(SERIAL);
        let mut peer = files_peer(&control, &tls).await;
        transfer(&mut peer, &tls, MLSD, listing.as_bytes(), 226).await;
        let command = format!("RETR /timelapse/{CLIP}");
        transfer(&mut peer, &tls, &command, &sample.stdout, 226).await;
        wait_for(
            &db.pool,
            "select state in ('ready','failed') from timelapses",
        )
        .await;
        let (state, err, video): (String, Option<String>, Option<Vec<u8>>) = sqlx::query_as(
            "select state,error,video from timelapses
             where job_id=id and kind='bambu' and name='vase.3mf'",
        )
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert_eq!(state, "ready", "{err:?}");
        assert_eq!(&video.unwrap()[4..8], b"ftyp");
    })
    .await
    .unwrap();
    task.abort();
}
