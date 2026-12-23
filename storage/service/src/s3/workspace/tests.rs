use std::time::Duration;

use tokio::time::{Instant, sleep};

use super::*;

fn object(bytes: Vec<u8>) -> GetObjectOutput {
    GetObjectOutput::builder()
        .content_length(i64::try_from(bytes.len()).unwrap())
        .body(ByteStream::from(bytes))
        .build()
}

#[tokio::test(start_paused = true)]
async fn a_large_workspace_copy_can_finish_after_the_base_deadline() {
    let bytes = vec![0x7b; 2 * 1024 * 1024];
    let size = u64::try_from(bytes.len()).unwrap();
    let (mut read, mut write) = tokio::io::duplex(32 * 1024);
    let copy_file = async move { copy(object(bytes), size, &mut write).await };
    let drain = async {
        sleep(Duration::from_secs(61)).await;
        let mut bytes = Vec::new();
        read.read_to_end(&mut bytes).await.unwrap();
        bytes
    };
    let (hash, output) = tokio::join!(copy_file, drain);
    assert_eq!(hash.unwrap(), <[u8; 32]>::from(Sha256::digest(&output)));
    assert_eq!(output, vec![0x7b; 2 * 1024 * 1024]);
}

#[tokio::test(start_paused = true)]
async fn a_stalled_workspace_copy_stops_at_its_size_adjusted_deadline() {
    let bytes = vec![0x7b; 2 * 1024 * 1024];
    let (mut read, mut write) = tokio::io::duplex(1);
    let started = Instant::now();
    assert_eq!(
        copy(object(bytes), 2 * 1024 * 1024, &mut write).await,
        Err(StorageError::Unavailable)
    );
    assert_eq!(started.elapsed(), Duration::from_secs(62));
    assert_eq!(read.read_u8().await.unwrap(), 0x7b);
}
