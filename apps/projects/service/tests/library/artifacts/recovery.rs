use super::*;

// Observe the actual wait on the uncommitted receipt, not a timing guess.
async fn wait_for_retry(api: &Api) {
    sqlx::query(
        "do $wait$
         declare deadline timestamptz := clock_timestamp() + interval '10 seconds';
         begin
             loop
                 perform pg_stat_clear_snapshot();
                 exit when exists (
                    select from pg_stat_activity a
                    join pg_locks waiting on waiting.pid=a.pid
                    join pg_locks holder on holder.relation=waiting.relation
                        and holder.pid=any(pg_blocking_pids(a.pid))
                    where a.datname=current_database() and a.wait_event_type='Lock'
                      and waiting.relation='project_artifacts'::regclass
                      and waiting.mode='RowExclusiveLock' and waiting.granted
                      and holder.mode='RowExclusiveLock' and holder.granted);
                 if clock_timestamp() >= deadline then
                     raise exception 'retry did not wait for artifact receipt';
                 end if;
                 perform pg_sleep(0.01);
             end loop;
         end; $wait$",
    )
    .execute(api.pool())
    .await
    .unwrap();
}

async fn count(api: &Api) -> i64 {
    sqlx::query_scalar("select count(*) from project_artifacts")
        .fetch_one(api.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_partial_package_write_does_not_publish_a_receipt_even_to_a_waiting_retry() {
    let storage = Rustfs::start().await;
    let (relay, task, writing, resume) =
        settings::gated_rustfs_relay(storage.server.endpoint.clone(), reqwest::Method::PUT).await;
    let api = Api::start(storage.config_at(&relay)).await;
    let writer = Uuid::new_v4();
    let location = local::location(&api, writer).await;
    let upload = Uuid::new_v4();
    let bytes = package(&[("Metadata/plate_1.gcode", TOOLPATH)]);
    let form = || selection(upload, location, FILE_NAME, &bytes);
    // Parts can be written, but reuse of the damaged original must fail.
    let key = blob_key(&bytes);
    overwrite_blob(&storage, &key, ByteStream::from_static(b"damaged")).await;
    let (first, second) = tokio::join!(send(&api, writer, form()), async {
        tokio::time::timeout(Duration::from_secs(10), writing.notified())
            .await
            .unwrap();
        assert!(object_keys(&storage).await.len() > 1);
        let (retry, ()) = tokio::join!(send(&api, writer, form()), async {
            wait_for_retry(&api).await;
            assert_eq!(count(&api).await, 0);
            resume.notify_one();
        });
        retry
    });
    response_json(first, 503).await;
    response_json(second, 503).await;
    assert_eq!(count(&api).await, 0);
    storage
        .s3
        .delete_object()
        .bucket(&storage.bucket)
        .key(key)
        .send()
        .await
        .unwrap();
    let saved = response_json(send(&api, writer, form()).await, 201).await;
    assert_eq!(count(&api).await, 1);
    check_original(&api, writer, &saved, &bytes).await;
    task.abort();
}
