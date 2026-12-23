use super::*;

#[tokio::test]
async fn ftps_rejects_line_breaks_locally_and_uses_only_the_final_matching_size_line() {
    timeout(WAIT, async {
        let (mut files, mut peer) = signed_in_files().await;
        tokio::join!(
            async {
                for path in ["/file\rQUIT", "/file\nQUIT"] {
                    assert_eq!(files.size(path).await, None);
                }
                assert_eq!(files.size("/file").await, Some(4096));
                assert_eq!(files.size("/next").await, Some(17));
            },
            async {
                reply(&mut peer, "SIZE /file", "213-123\r\n200 456\r\n213 4096").await;
                reply(&mut peer, "SIZE /next", "213 17").await;
            }
        );
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn ftps_accepts_sizes_at_the_reply_limits_but_not_one_byte_or_line_over() {
    timeout(WAIT, async {
        // A 1024-byte line includes its CRLF. After the opening line, the closing
        // line must fit within the next 64, even when every line is short.
        let padding = 1024 - "213 42\r\n".len();
        for (response, expected) in [
            (format!("213 42{}", " ".repeat(padding)), Some(42)),
            (format!("213 42{}", " ".repeat(padding + 1)), None),
            (
                format!("213-size\r\n{}213 42", "more\r\n".repeat(63)),
                Some(42),
            ),
            (format!("213-size\r\n{}213 42", "more\r\n".repeat(64)), None),
        ] {
            let (mut files, mut peer) = signed_in_files().await;
            let (size, ()) = tokio::join!(
                files.size("/file"),
                reply(&mut peer, "SIZE /file", &response)
            );
            assert_eq!(size, expected);
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn ftps_refused_transfers_leave_the_control_channel_ready_without_starting_data_tls() {
    timeout(WAIT, async {
        let (mut files, mut peer) = signed_in_files().await;
        let data = TcpListener::bind("127.0.0.1:0").await.unwrap();
        tokio::join!(
            async {
                assert_eq!(files.read("/file", 0, 8).await, None);
                assert_eq!(files.read("/file", 2, 8).await, None);
                assert_eq!(files.read("/file", 4, 8).await, None);
                assert_eq!(files.size("/next").await, Some(12));
            },
            async {
                // Neither a port on a failure reply nor a malformed success permits REST.
                passive(&mut peer, &data, 425).await;
                reply(&mut peer, "PASV", "227 (127,0,0,1,not-a-port,1)").await;
                passive(&mut peer, &data, 227).await;
                let (mut tcp, _) = data.accept().await.unwrap();
                reply(&mut peer, "REST 4", "350 restarting").await;
                reply(&mut peer, "RETR /file", "550 missing").await;
                assert_eq!(tcp.read(&mut [0; 1]).await.unwrap(), 0);
                reply(&mut peer, "SIZE /next", "213 12").await;
            }
        );
    })
    .await
    .unwrap();
}
