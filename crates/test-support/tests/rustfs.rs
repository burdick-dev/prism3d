use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use test_support::RustfsServer;

const CHILD: &str = "PRISM3D_RUSTFS_PROBE";
const JOB: &str = "PRISM3D_TEST_RUSTFS";

#[tokio::test]
async fn only_the_live_disposable_server_can_be_borrowed_without_disclosing_keys() {
    let server = RustfsServer::shared().await;
    if let Ok(endpoint) = std::env::var(CHILD) {
        assert_eq!(server.endpoint, endpoint);
        return;
    }
    let peer = RustfsServer::shared().await;
    assert!(Arc::ptr_eq(&peer, &server));
    drop(peer);
    let debug = format!("{server:?}");
    for key in [&server.access, &server.secret] {
        // allow-text-assert: debug output must never disclose credentials.
        assert!(!debug.contains(key));
    }
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.env(CHILD, &server.endpoint);
    server.lend(&mut command);
    let setting = command
        .get_envs()
        .find(|(name, _)| *name == JOB)
        .unwrap()
        .1
        .unwrap()
        .to_owned();
    let (id, nonce) = setting.to_str().unwrap().split_once(':').unwrap();
    let wrong = u128::from_str_radix(nonce, 16).unwrap() ^ 1;
    let stale = format!("{id}:{wrong:032x}");
    let mut child = tokio::process::Command::from(command);
    child.kill_on_drop(true);
    probe(&mut child, &server, 0).await;
    for invalid in ["", "http://localhost:9000", "partial", &stale] {
        probe(child.env(JOB, invalid), &server, 101).await;
    }
    child
        .env(JOB, format!("{id}:{nonce}"))
        .env("PRISM3D_TEST_RUSTFS_LABEL", nonce);
    probe(&mut child, &server, 101).await;
}

async fn probe(child: &mut tokio::process::Command, server: &RustfsServer, status: i32) {
    let result = tokio::time::timeout(Duration::from_secs(30), child.output())
        .await
        .expect("fixture child deadline")
        .unwrap();
    for stream in [result.stdout, result.stderr] {
        for key in [&server.access, &server.secret] {
            // allow-text-assert: a refused job must never disclose credentials.
            assert!(!String::from_utf8_lossy(&stream).contains(key));
        }
    }
    assert_eq!(result.status.code(), Some(status));
}
