//! Exercise both Bambu camera transports against real loopback TLS peers.

use std::io;

use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;

use super::*;
use crate::machines_sql;

#[derive(Clone, Copy)]
enum Transport {
    Rtsp,
    Jpeg,
}

impl Transport {
    fn model(self) -> &'static str {
        match self {
            Self::Rtsp => "bambu-h3c",
            Self::Jpeg => "bambu-a1",
        }
    }

    async fn expect_certificate_failure(self, app: &App, id: Uuid) {
        match self {
            Self::Rtsp => {
                let mut socket = watch(app, id).await;
                assert_eq!(
                    next(&mut socket).await,
                    Message::Text(r#"{"error":"certificate"}"#.into())
                );
            }
            Self::Jpeg => {
                assert_eq!(image(app, id).await, (502, json!({"error": "certificate"})));
            }
        }
    }
}

struct Peer(Arc<TcpListener>);

impl Peer {
    async fn bind() -> Self {
        Self(Arc::new(TcpListener::bind("127.0.0.1:0").await.unwrap()))
    }

    fn port(&self) -> u16 {
        self.0.local_addr().unwrap().port()
    }

    /// Takes one connection with this certificate, so the next one can use a different leaf.
    fn serve(&self, tls: TlsAcceptor, transport: Transport) -> JoinHandle<io::Result<()>> {
        let listener = self.0.clone();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await?;
            let stream = tls.accept(tcp).await?;
            match transport {
                Transport::Rtsp => {
                    let address = listener.local_addr()?.to_string();
                    connection(stream, address, Order::Shown, true).await;
                }
                Transport::Jpeg => chamber_frames(stream, ACCESS_CODE).await,
            }
            Ok(())
        })
    }
}

const TRANSPORTS: [Transport; 2] = [Transport::Rtsp, Transport::Jpeg];
const WRONG_SERIAL: &str = "0938AC5B0600335";

async fn expect_jpeg(app: &App, id: Uuid) {
    let response = snapshot(app, id).await;
    assert_eq!(response.status(), 200);
    assert!(response.bytes().await.unwrap().starts_with(b"\xff\xd8"));
}

async fn expect_tls_rejection(serving: JoinHandle<io::Result<()>>) {
    let error = within(Duration::from_secs(5), serving)
        .await
        .unwrap()
        .expect_err("the peer must not reach the credential-bearing camera protocol");
    assert!(
        matches!(
            error
                .get_ref()
                .and_then(|e| e.downcast_ref::<rustls::Error>()),
            Some(rustls::Error::AlertReceived(_))
        ),
        "expected a TLS alert before any application bytes, got {error:?}"
    );
}

#[tokio::test]
async fn both_bambu_camera_transports_allow_renewal_for_the_same_printer() {
    let db = common::database().await;
    for transport in TRANSPORTS {
        let peer = Peer::bind().await;
        let (app, id) = bambu_printer(&db, transport.model(), peer.port()).await;
        for _ in 0..2 {
            let serving = peer.serve(bambu_tls(), transport);
            expect_jpeg(&app, id).await;
            // Wait for the feed to close before presenting a fresh certificate and private key.
            within(Duration::from_secs(5), serving)
                .await
                .unwrap()
                .unwrap();
        }
    }
}

#[tokio::test]
async fn both_camera_transports_require_a_valid_chain_even_when_the_peer_omits_its_issuer() {
    let db = common::database().await;
    let issuer = test_support::bambu_ca().intermediate();
    let chain = [issuer.certificate_der()];
    for transport in TRANSPORTS {
        let peer = Peer::bind().await;
        let (app, id) = bambu_printer(&db, transport.model(), peer.port()).await;

        let incomplete = peer.serve(tls_acceptor(issuer.issue(SERIAL), &[]), transport);
        transport.expect_certificate_failure(&app, id).await;
        expect_tls_rejection(incomplete).await;

        // A valid connection supplies an intermediate for a later leaf-only handshake.
        for intermediates in [chain.as_slice(), &[]] {
            let serving = peer.serve(tls_acceptor(issuer.issue(SERIAL), intermediates), transport);
            expect_jpeg(&app, id).await;
            within(Duration::from_secs(5), serving)
                .await
                .unwrap()
                .unwrap();
        }
    }
}

#[tokio::test]
async fn both_bambu_camera_transports_reject_a_trusted_certificate_for_a_different_serial() {
    let db = common::database().await;
    for transport in TRANSPORTS {
        let peer = Peer::bind().await;
        let (app, id) = bambu_printer(&db, transport.model(), peer.port()).await;
        let leaf = test_support::bambu_ca().issue(WRONG_SERIAL);
        let serving = peer.serve(tls_acceptor(leaf, &[]), transport);
        transport.expect_certificate_failure(&app, id).await;
        expect_tls_rejection(serving).await;
    }
}

#[tokio::test]
async fn both_bambu_camera_transports_reject_an_untrusted_certificate_for_the_right_serial() {
    let db = common::database().await;
    for transport in TRANSPORTS {
        let peer = Peer::bind().await;
        let (app, id) = bambu_printer(&db, transport.model(), peer.port()).await;
        let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, SERIAL);
        let signing_key = rcgen::KeyPair::generate().unwrap();
        let cert = params.self_signed(&signing_key).unwrap();
        let leaf = rcgen::CertifiedKey { cert, signing_key };
        let serving = peer.serve(tls_acceptor(leaf, &[]), transport);
        transport.expect_certificate_failure(&app, id).await;
        expect_tls_rejection(serving).await;
    }
}

#[tokio::test]
async fn a_bambu_camera_is_not_opened_without_a_saved_serial() {
    let db = common::database().await;
    let peer = Peer::bind().await;
    let (app, id) = bambu_printer(&db, Transport::Jpeg.model(), peer.port()).await;
    machines_sql!(
        &db.pool,
        sqlx::query("update printers set serial = null where id = $1").bind(id),
        execute
    )
    .unwrap();
    Transport::Jpeg.expect_certificate_failure(&app, id).await;
    assert!(
        tokio::time::timeout(Duration::from_millis(50), peer.0.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_bambu_camera_does_not_share_a_feed_or_failure_with_another_identity_or_access_code() {
    let db = common::database().await;
    let camera = chamber_camera(ACCESS_CODE).await;
    let port = camera.rsplit_once(':').unwrap().1.parse().unwrap();
    let (app, id) = bambu_printer(&db, "bambu-a1", port).await;
    let live = reqwest::get(format!("{}/api/printers/{id}/camera/mjpeg", app.url))
        .await
        .unwrap();
    assert_eq!(live.status(), 200);

    credentials(&db, id, WRONG_SERIAL, ACCESS_CODE).await;
    assert_snapshot_failure(&app, id, "certificate").await;
    assert_eq!(
        camera_failure(&app, id).await,
        json!({"error": "certificate"})
    );

    credentials(&db, id, WRONG_SERIAL, "87654321").await;
    assert_eq!(camera_failure(&app, id).await, Value::Null);

    credentials(&db, id, SERIAL, "87654321").await;
    assert_snapshot_failure(&app, id, "unreachable").await;

    credentials(&db, id, WRONG_SERIAL, ACCESS_CODE).await;
    assert_eq!(
        camera_failure(&app, id).await,
        json!({"error": "certificate"})
    );
    credentials(&db, id, SERIAL, ACCESS_CODE).await;
    expect_jpeg(&app, id).await;
    drop(live);
}

async fn credentials(db: &common::Database, id: Uuid, serial: &str, access_code: &str) {
    machines_sql!(
        &db.pool,
        sqlx::query("update printers set serial = $2, access_token = $3 where id = $1")
            .bind(id)
            .bind(serial)
            .bind(access_code),
        execute
    )
    .unwrap();
}

async fn assert_snapshot_failure(app: &App, id: Uuid, code: &str) {
    let response = snapshot(app, id).await;
    assert_eq!(response.status(), 502);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"error": code})
    );
}
