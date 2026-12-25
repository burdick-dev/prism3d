//! Exercise a real bucket policy while a sibling process uses the identical object key.

use std::process::Command;
use std::time::Duration;

use aws_sdk_s3::primitives::ByteStream;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::BucketFixture;

const PROBE: &str = "PRISM3D_BUCKET_PROBE";
const KEY: &str = "objects/shared.bin";
const DEADLINE: Duration = Duration::from_secs(60);

#[tokio::test]
async fn the_same_key_survives_policy_deletion_and_exit_in_another_process() {
    tokio::time::timeout(DEADLINE, async {
        let bucket = BucketFixture::fresh().await;
        if let Ok(port) = std::env::var(PROBE) {
            sibling(&bucket, port.parse().unwrap()).await;
        } else {
            parent(&bucket).await;
        }
    })
    .await
    .expect("bucket probe deadline");
}

async fn parent(bucket: &BucketFixture) {
    bucket.mutate(KEY, b"parent").await;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    bucket.server.lend(&mut command);
    command
        .args([
            "--exact",
            "s3::processes::the_same_key_survives_policy_deletion_and_exit_in_another_process",
        ])
        .env(PROBE, listener.local_addr().unwrap().port().to_string())
        .env("PROBE_ENDPOINT", &bucket.server.endpoint)
        .env("PROBE_BUCKET", &bucket.name);
    let mut child = tokio::process::Command::from(command)
        // Only the outer harness contributes libtest results to the owner report.
        .stdout(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    // Connection means the sibling's own write was denied. Hold its policy in
    // place through our replacement, then let the sibling clean up and exit.
    let mut barrier = tokio::select! {
        result = listener.accept() => result.unwrap().0,
        status = child.wait() => panic!("bucket probe exited before policy check: {status:?}"),
    };
    assert_value(bucket, b"parent").await;
    bucket.mutate(KEY, b"replacement").await;
    barrier.write_u8(1).await.unwrap();
    assert_eq!(child.wait().await.unwrap().code(), Some(0));
    assert_value(bucket, b"replacement").await;
    bucket.mutate(KEY, b"survivor").await;
    assert_value(bucket, b"survivor").await;
}

async fn sibling(bucket: &BucketFixture, port: u16) {
    assert_eq!(
        bucket.server.endpoint,
        std::env::var("PROBE_ENDPOINT").unwrap()
    );
    assert_ne!(bucket.name, std::env::var("PROBE_BUCKET").unwrap());
    assert_missing(bucket).await;
    bucket.mutate(KEY, b"sibling").await;
    bucket.deny_uploads(KEY).await;
    let denied = bucket
        .control
        .put_object()
        .bucket(&bucket.name)
        .key(KEY)
        .body(ByteStream::from_static(b"blocked"))
        .send()
        .await
        .unwrap_err();
    assert_eq!(denied.raw_response().unwrap().status().as_u16(), 403);
    let mut barrier = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    assert_eq!(barrier.read_u8().await.unwrap(), 1);
    assert_value(bucket, b"sibling").await;
    bucket
        .control
        .delete_bucket_policy()
        .bucket(&bucket.name)
        .send()
        .await
        .unwrap();
    bucket.mutate(KEY, b"recovered").await;
    assert_value(bucket, b"recovered").await;
    bucket
        .control
        .delete_object()
        .bucket(&bucket.name)
        .key(KEY)
        .send()
        .await
        .unwrap();
    assert_missing(bucket).await;
    bucket
        .control
        .delete_bucket()
        .bucket(&bucket.name)
        .send()
        .await
        .unwrap();
}

async fn assert_value(bucket: &BucketFixture, expected: &[u8]) {
    let result = bucket
        .control
        .get_object()
        .bucket(&bucket.name)
        .key(KEY)
        .send()
        .await
        .unwrap();
    assert_eq!(result.body.collect().await.unwrap().into_bytes(), expected);
}

async fn assert_missing(bucket: &BucketFixture) {
    let error = bucket
        .control
        .get_object()
        .bucket(&bucket.name)
        .key(KEY)
        .send()
        .await
        .unwrap_err();
    assert!(error.into_service_error().is_no_such_key());
}
