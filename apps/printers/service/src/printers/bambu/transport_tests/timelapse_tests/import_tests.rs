//! Exercise the printer job, FTPS directory snapshot, stable-file check,
//! authenticated transfer and gallery publication as one workflow.
use super::*;
use chrono::{DateTime, Utc};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::types::Json;

use crate::database::{Pool, query_pool, query_tx};
use crate::printers::{Sessions, timelapses};
use crate::test_database::Database;

async fn workshop(pool: &Pool) {
    let mut tx = pool.begin().await.unwrap();
    let printer = Uuid::new_v4();
    let binding = Uuid::new_v4();
    let job = Uuid::new_v4();
    let printer_row = Query::insert()
        .into_table("printers")
        .columns([
            "id",
            "connection_revision",
            "name",
            "address",
            "protocol",
            "model",
            "serial",
            "access_token",
            "timelapse_mode",
        ])
        .values([
            Expr::val(printer),
            Expr::val(binding),
            Expr::val("Atlas"),
            Expr::val("127.0.0.1:8883"),
            Expr::val("bambu"),
            Expr::val("bambu-x1c"),
            Expr::val(SERIAL),
            Expr::val(CODE),
            Expr::val("bambu"),
        ])
        .unwrap()
        .take();
    query_tx!(&mut tx, printer_row, query_with, execute).unwrap();
    let job_row = Query::insert()
        .into_table("jobs")
        .columns([
            "id",
            "name",
            "printer_id",
            "observed_printer_id",
            "observed_binding",
            "started_at",
        ])
        .values([
            Expr::val(job),
            Expr::val(r"sd:/prints\plates/vase.3mf"),
            Expr::val(printer),
            Expr::val(printer),
            Expr::val(binding),
            Expr::val(DateTime::from_timestamp(1_704_067_200, 999_999_000).unwrap()),
        ])
        .unwrap()
        .take();
    query_tx!(&mut tx, job_row, query_with, execute).unwrap();
    assert!(!timelapses::open(&mut tx, job).await.unwrap());
    tx.commit().await.unwrap();
}

async fn wait_for(pool: &Pool, predicate: Expr) {
    let stmt = Query::select().expr(predicate).from("timelapses").take();
    loop {
        let reached: bool = query_pool!(pool, stmt, query_scalar_with, fetch_one).unwrap();
        if reached {
            break;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

async fn record(pool: &Pool, control: &TcpListener, listing: &[u8]) {
    let tls = acceptor(SERIAL);
    let mut peer = files_peer(control, &tls).await;
    transfer(&mut peer, &tls, MLSD, b"", 226).await;
    wait_for(pool, Expr::col("baseline").is_not_null()).await;
    let confirmed = Query::update()
        .table("timelapses")
        .value("confirmed_end", true)
        .take();
    query_pool!(pool, confirmed, query_with, execute).unwrap();
    end_job(pool, DateTime::from_timestamp_secs(1_704_067_300).unwrap()).await;
    for pass in 0..2 {
        let mut peer = files_peer(control, &tls).await;
        transfer(&mut peer, &tls, MLSD, listing, 226).await;
        if pass == 0 {
            wait_for(pool, Expr::col("attempts").eq(1)).await;
            let due = Query::update()
                .table("timelapses")
                .value("available_at", Utc::now())
                .take();
            query_pool!(pool, due, query_with, execute).unwrap();
        }
    }
}

async fn end_job(pool: &Pool, ended: DateTime<Utc>) {
    let stmt = Query::update()
        .table("jobs")
        .value("ended_at", ended)
        .take();
    query_pool!(pool, stmt, query_with, execute).unwrap();
}

async fn start(pool: &Pool, port: u16) -> tokio::task::JoinHandle<()> {
    workshop(pool).await;
    let sessions = Sessions::with_bambu_files_port(WAIT, port).trusting_bambu(trust());
    tokio::spawn(crate::run_timelapses(pool.clone(), sessions))
}

#[tokio::test]
async fn a_failed_listing_retries_after_the_print_and_eventually_reports_failure() {
    let db = Database::new().await;
    let (control, port) = listener().await;
    let task = start(&db.pool, port.unwrap()).await;
    timeout(Duration::from_secs(15), async {
        // The first control connection closes before the welcome line.
        drop(control.accept().await.unwrap());
        wait_for(
            &db.pool,
            Expr::col("available_at")
                .gt(Utc::now() + chrono::TimeDelta::seconds(1))
                .and(Expr::col("attempts").eq(0)),
        )
        .await;
        end_job(&db.pool, Utc::now()).await;
        let due = Query::update()
            .table("timelapses")
            .value("attempts", 5)
            .value("available_at", Utc::now())
            .take();
        query_pool!(&db.pool, due, query_with, execute).unwrap();
        drop(control.accept().await.unwrap());
        wait_for(
            &db.pool,
            Expr::col("state")
                .eq("failed")
                .and(Expr::col("video").is_null()),
        )
        .await;
    })
    .await
    .unwrap();
    task.abort();
}

#[tokio::test]
async fn two_stable_files_stay_in_review_without_downloading_either() {
    let db = Database::new().await;
    let (control, port) = listener().await;
    let task = start(&db.pool, port.unwrap()).await;
    timeout(Duration::from_secs(20), async {
        let listing = [
            LISTING,
            b"type=file;size=8;modify=20240101000003; other.mp4\r\n",
        ]
        .concat();
        record(&db.pool, &control, &listing).await;
        wait_for(&db.pool, Expr::col("state").eq("review")).await;
        let stmt = Query::select()
            .column("choices")
            .expr(Expr::col("video").is_null())
            .from("timelapses")
            .take();
        let (choices, no_video): (Json<Vec<serde_json::Value>>, bool) =
            query_pool!(&db.pool, stmt, query_as_with, fetch_one).unwrap();
        assert!(no_video);
        assert_eq!(
            choices
                .iter()
                .map(|choice| choice["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            [CLIP, "other.mp4"]
        );
    })
    .await
    .unwrap();
    task.abort();
}

#[tokio::test]
async fn a_native_recording_that_disappears_before_download_clears_the_selection() {
    let db = Database::new().await;
    let (control, port) = listener().await;
    let task = start(&db.pool, port.unwrap()).await;
    timeout(Duration::from_secs(20), async {
        record(&db.pool, &control, LISTING).await;
        let tls = acceptor(SERIAL);
        let mut peer = files_peer(&control, &tls).await;
        // The two earlier listings agreed, but the recording is gone on the fresh control session.
        transfer(&mut peer, &tls, MLSD, b"", 226).await;
        wait_for(&db.pool, Expr::col("state").eq("failed")).await;
        let stmt = Query::select()
            .expr(Expr::col("selected_file").is_null())
            .column("confirmed_end")
            .expr(Expr::col("video").is_null())
            .from("timelapses")
            .take();
        let row: (bool, bool, bool) =
            query_pool!(&db.pool, stmt, query_as_with, fetch_one).unwrap();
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
    let db = Database::new().await;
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
        wait_for(&db.pool, Expr::col("state").is_in(["ready", "failed"])).await;
        let stmt = Query::select()
            .columns(["state", "error", "video"])
            .from("timelapses")
            .and_where(Expr::col("job_id").equals("id"))
            .and_where(Expr::col("kind").eq("bambu"))
            .and_where(Expr::col("name").eq("vase.3mf"))
            .take();
        let (state, err, video): (String, Option<String>, Option<Vec<u8>>) =
            query_pool!(&db.pool, stmt, query_as_with, fetch_one).unwrap();
        assert_eq!(state, "ready", "{err:?}");
        assert_eq!(&video.unwrap()[4..8], b"ftyp");
    })
    .await
    .unwrap();
    task.abort();
}
