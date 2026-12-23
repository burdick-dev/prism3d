use super::*;
use crate::printers::bambu::timelapse::{Recording, fetch, list};
use crate::printers::models;
use crate::printers::protocol::Protocol;
use crate::printers::store::Connection;
use uuid::Uuid;

mod import_tests;

const MLSD: &str = "MLSD /timelapse";
const CLIP: &str = "timelapse_2024-01-01_00-00-01.avi";
const LISTING: &[u8] =
    b"type=file;size=4;modify=20240101000001; timelapse_2024-01-01_00-00-01.avi\r\n";

fn printer() -> Connection {
    Connection {
        id: Uuid::new_v4(),
        revision: Uuid::new_v4(),
        bambu_observation_version: 0,
        protocol: Protocol::Bambu,
        address: "127.0.0.1:8883".into(),
        username: None,
        token: Some(CODE.into()),
        serial: Some(SERIAL.into()),
        model: models::resolve(Some("bambu-x1c")),
    }
}

fn recording() -> Recording {
    Recording {
        name: CLIP.into(),
        size: 4,
        modified: Some(1_704_067_201),
    }
}

async fn listener() -> (TcpListener, Option<u16>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, Some(port))
}

async fn transfer(
    peer: &mut FilesPeer,
    tls: &TlsAcceptor,
    command: &str,
    payload: &[u8],
    end: u16,
) {
    let (data, _) = listener().await;
    passive(peer, &data, 227).await;
    reply(peer, command, "150 sending").await;
    let (tcp, _) = data.accept().await.unwrap();
    let mut stream = tls.accept(tcp).await.unwrap();
    assert_eq!(
        stream.get_ref().1.handshake_kind(),
        Some(rustls::HandshakeKind::Resumed)
    );
    stream.write_all(payload).await.unwrap();
    stream.shutdown().await.unwrap();
    peer.get_mut()
        .write_all(format!("{end} done\r\n").as_bytes())
        .await
        .unwrap();
}

#[tokio::test]
async fn a_selected_clip_is_listed_again_and_read_on_private_resumed_channels() {
    let (control, port) = listener().await;
    let (printer, trust, tls) = (printer(), trust(), acceptor(SERIAL));
    timeout(WAIT, async {
        let (recordings, ()) = tokio::join!(list(&printer, &trust, port), async {
            let mut peer = files_peer(&control, &tls).await;
            transfer(&mut peer, &tls, MLSD, LISTING, 226).await;
        });
        let recordings = recordings.unwrap();
        assert_eq!(recordings, [recording()]);
        let (bytes, ()) = tokio::join!(fetch(&printer, &trust, port, &recordings[0]), async {
            let mut peer = files_peer(&control, &tls).await;
            transfer(&mut peer, &tls, MLSD, LISTING, 226).await;
            let command = format!("RETR /timelapse/{CLIP}");
            transfer(&mut peer, &tls, &command, b"RIFF", 226).await;
        });
        assert_eq!(bytes.unwrap(), b"RIFF");
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn unsupported_mlsd_uses_a_fresh_passive_connection_for_list() {
    let (control, port) = listener().await;
    let (printer, trust, tls) = (printer(), trust(), acceptor(SERIAL));
    let (recordings, ()) = timeout(WAIT, async {
        tokio::join!(list(&printer, &trust, port), async {
            let mut peer = files_peer(&control, &tls).await;
            let (data, _) = listener().await;
            passive(&mut peer, &data, 227).await;
            reply(&mut peer, MLSD, "502 unknown command").await;
            let (mut unused, _) = data.accept().await.unwrap();
            assert_eq!(unused.read(&mut [0]).await.unwrap(), 0);
            let listing = format!("-rw-r--r-- 1 root root 4 Jan  1 00:00 {CLIP}\r\n");
            transfer(&mut peer, &tls, "LIST /timelapse", listing.as_bytes(), 226).await;
        })
    })
    .await
    .unwrap();
    assert_eq!(
        recordings.unwrap(),
        [Recording {
            modified: None,
            ..recording()
        }]
    );
}

#[tokio::test]
async fn a_failed_or_over_limit_listing_never_returns_a_partial_baseline() {
    let (control, port) = listener().await;
    let (printer, trust, tls) = (printer(), trust(), acceptor(SERIAL));
    // A syntactically complete 1 MiB prefix must not pass when more bytes follow.
    let row = format!("type=dir; {}\r\n", "a".repeat(244));
    assert_eq!(row.len(), 256);
    let oversized = row.repeat(4096) + "x";
    timeout(WAIT, async {
        for (bytes, end) in [
            (LISTING, 426),
            (oversized.as_bytes(), 226),
            (&[0xff][..], 226),
        ] {
            let (result, ()) = tokio::join!(list(&printer, &trust, port), async {
                let mut peer = files_peer(&control, &tls).await;
                transfer(&mut peer, &tls, MLSD, bytes, end).await;
            });
            assert_eq!(result, Err("listing_failed"));
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_changed_size_or_time_stops_fetch_before_retr() {
    let (control, port) = listener().await;
    let (printer, trust, tls) = (printer(), trust(), acceptor(SERIAL));
    timeout(WAIT, async {
        for stale in [
            Recording {
                size: 5,
                ..recording()
            },
            Recording {
                modified: Some(0),
                ..recording()
            },
        ] {
            let (result, ()) = tokio::join!(fetch(&printer, &trust, port, &stale), async {
                let mut peer = files_peer(&control, &tls).await;
                transfer(&mut peer, &tls, MLSD, LISTING, 226).await;
            });
            assert_eq!(result, Err("recording_changed"));
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_short_long_or_aborted_clip_is_never_returned() {
    let (control, port) = listener().await;
    let (printer, trust, tls) = (printer(), trust(), acceptor(SERIAL));
    let clip = recording();
    timeout(WAIT, async {
        for (payload, code) in [("abc", 226), ("abcde", 226), ("abcd", 426)] {
            let (result, ()) = tokio::join!(fetch(&printer, &trust, port, &clip), async {
                let mut peer = files_peer(&control, &tls).await;
                transfer(&mut peer, &tls, MLSD, LISTING, 226).await;
                let command = format!("RETR /timelapse/{CLIP}");
                transfer(&mut peer, &tls, &command, payload.as_bytes(), code).await;
            });
            assert_eq!(result, Err("download_failed"));
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn invalid_saved_selections_and_other_printers_are_refused_locally() {
    let (_control, port) = listener().await;
    let (mut printer, trust) = (printer(), trust());
    for bad in [
        Recording {
            name: "../outside.avi".into(),
            ..recording()
        },
        Recording {
            size: u64::MAX,
            ..recording()
        },
    ] {
        assert_eq!(
            fetch(&printer, &trust, port, &bad).await,
            Err("invalid_recording")
        );
    }
    printer.protocol = Protocol::Moonraker;
    assert_eq!(
        list(&printer, &trust, port).await,
        Err("unsupported_printer")
    );
}

#[tokio::test]
async fn listing_verifies_the_saved_serial_before_sending_the_access_code() {
    let (control, port) = listener().await;
    let (printer, trust) = (printer(), trust());
    let (result, ()) = timeout(WAIT, async {
        tokio::join!(
            list(&printer, &trust, port),
            rejected(&control, acceptor(OTHER))
        )
    })
    .await
    .unwrap();
    assert_eq!(result, Err("connection_failed"));
}

#[tokio::test]
async fn listing_deadline_includes_a_stalled_control_handshake() {
    let (control, port) = listener().await;
    let (printer, trust) = (printer(), trust());
    let (result, _stalled) = timeout(Duration::from_secs(30), async {
        tokio::join!(list(&printer, &trust, port), async {
            let (mut tcp, _) = control.accept().await.unwrap();
            assert_ne!(tcp.read(&mut [0; 512]).await.unwrap(), 0);
            tokio::time::pause();
            tcp
        })
    })
    .await
    .unwrap();
    assert_eq!(result, Err("timeout"));
}

#[tokio::test]
async fn a_stalled_download_has_its_own_deadline() {
    let (control, port) = listener().await;
    let (printer, trust, tls) = (printer(), trust(), acceptor(SERIAL));
    let clip = recording();
    let (result, _stalled) = timeout(Duration::from_secs(150), async {
        tokio::join!(fetch(&printer, &trust, port, &clip), async {
            let mut peer = files_peer(&control, &tls).await;
            transfer(&mut peer, &tls, MLSD, LISTING, 226).await;
            let (data, _) = listener().await;
            passive(&mut peer, &data, 227).await;
            reply(&mut peer, &format!("RETR /timelapse/{CLIP}"), "150 sending").await;
            let (tcp, _) = data.accept().await.unwrap();
            let stream = tls.accept(tcp).await.unwrap();
            tokio::time::pause();
            (peer, stream)
        })
    })
    .await
    .unwrap();
    assert_eq!(result, Err("timeout"));
}
