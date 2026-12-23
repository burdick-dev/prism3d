mod files_tests;
mod timelapse_tests;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bytes::BytesMut;
use rumqttc::{ConnAck, ConnectReturnCode, Packet, Publish, QoS};
use rustls::pki_types::PrivateKeyDer;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use tracing::instrument::WithSubscriber;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

use super::{Live, ftps, probe};
use crate::BambuTrust;
use crate::printers::protocol::{ControlError, ProbeError, StatusError, Target};

const SERIAL: &str = "00M09A350100123";
const OTHER: &str = "01P00A000000000";
const CODE: &str = "12345678";
const WAIT: Duration = Duration::from_secs(3);

fn trust() -> BambuTrust {
    BambuTrust::from_roots([test_support::bambu_ca().certificate_der().into()]).unwrap()
}

fn acceptor(serial: &str) -> TlsAcceptor {
    let leaf = test_support::bambu_ca().issue(serial);
    let key = PrivateKeyDer::Pkcs8(leaf.signing_key.serialize_der().into());
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS12])
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![leaf.cert.der().clone()], key)
        .unwrap();
    TlsAcceptor::from(Arc::new(config))
}

fn target(address: &str) -> Target<'_> {
    Target {
        address,
        username: None,
        secret: Some(CODE),
        serial: Some(SERIAL),
    }
}

async fn rejected(listener: &TcpListener, acceptor: TlsAcceptor) {
    let (tcp, _) = listener.accept().await.unwrap();
    let error = match acceptor.accept(tcp).await {
        Ok(_) => panic!("the peer must not establish TLS and accept any application bytes"),
        Err(error) => error,
    };
    // A TLS alert from the client proves it reached this server and rejected the certificate.
    assert!(
        matches!(
            error
                .get_ref()
                .and_then(|e| e.downcast_ref::<rustls::Error>()),
            Some(rustls::Error::AlertReceived(
                rustls::AlertDescription::BadCertificate
                    | rustls::AlertDescription::UnknownCA
                    | rustls::AlertDescription::AccessDenied
            ))
        ),
        "{error}"
    );
}

#[tokio::test]
async fn mqtt_rejects_an_untrusted_leaf_or_wrong_serial_before_sending_connect() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    for (serial, trust) in [(SERIAL, BambuTrust::default()), (OTHER, trust())] {
        let (checked, ()) = timeout(WAIT, async {
            tokio::join!(
                probe(target(&address), &trust),
                rejected(&listener, acceptor(serial))
            )
        })
        .await
        .unwrap();
        assert_eq!(checked, Err(ProbeError::BambuCertificate));
    }
}

async fn packet(tls: &mut TlsStream<TcpStream>, buffer: &mut BytesMut) -> Packet {
    loop {
        match Packet::read(buffer, 1024) {
            Ok(packet) => return packet,
            Err(rumqttc::Error::InsufficientBytes(_)) => {
                assert_ne!(tls.read_buf(buffer).await.unwrap(), 0);
            }
            Err(error) => panic!("fixture received invalid MQTT: {error}"),
        }
    }
}

/// A new key and certificate for the same serial on every accept; no shared server session cache.
async fn mqtt_connect(
    listener: &TcpListener,
    result: ConnectReturnCode,
) -> (TlsStream<TcpStream>, BytesMut) {
    mqtt_connect_as(listener, acceptor(SERIAL), result).await
}

async fn mqtt_connect_as(
    listener: &TcpListener,
    acceptor: TlsAcceptor,
    result: ConnectReturnCode,
) -> (TlsStream<TcpStream>, BytesMut) {
    let (tcp, _) = listener.accept().await.unwrap();
    let mut tls = acceptor.accept(tcp).await.unwrap();
    let mut buffer = BytesMut::new();
    let Packet::Connect(connect) = packet(&mut tls, &mut buffer).await else {
        panic!("expected MQTT CONNECT after TLS");
    };
    assert_eq!(connect.login, Some(rumqttc::Login::new("bblp", CODE)));
    let mut reply = BytesMut::new();
    ConnAck::new(result, false).write(&mut reply).unwrap();
    tls.write_all(&reply).await.unwrap();
    (tls, buffer)
}

async fn mqtt_peer(listener: &TcpListener) -> TlsStream<TcpStream> {
    let (mut tls, mut buffer) = mqtt_connect(listener, ConnectReturnCode::Success).await;
    assert!(matches!(
        packet(&mut tls, &mut buffer).await,
        Packet::Subscribe(_)
    ));
    assert!(matches!(
        packet(&mut tls, &mut buffer).await,
        Packet::Publish(_)
    ));
    let mut reply = BytesMut::new();
    Publish::new(
        format!("device/{SERIAL}/report"),
        QoS::AtMostOnce,
        br#"{"print":{"gcode_state":"RUNNING","fun":"41C18FFF"}}"#.as_slice(),
    )
    .write(&mut reply)
    .unwrap();
    tls.write_all(&reply).await.unwrap();
    tls
}

#[tokio::test]
async fn mqtt_login_refusal_is_a_bad_token_for_probe_but_unreachable_for_control() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let target = target(&address);
    let trust = trust();
    let refused = ConnectReturnCode::BadUserNamePassword;
    timeout(WAIT, async {
        let (checked, _peer) =
            tokio::join!(probe(target, &trust), mqtt_connect(&listener, refused));
        assert_eq!(checked, Err(ProbeError::BadToken));

        let mut live = Live::new(trust);
        let (control, _peer) = tokio::join!(
            live.refresh_before_control(target),
            mqtt_connect(&listener, refused)
        );
        assert_eq!(control, Err(ControlError::Unreachable));
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn mqtt_sends_the_access_code_to_a_printer_with_a_version_1_leaf() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let trust = trust();
    let leaf = test_support::bambu_ca().issue_v1(SERIAL);
    let peer = mqtt_connect_as(
        &listener,
        super::tls::legacy_acceptor(&leaf, &leaf.signing_key),
        ConnectReturnCode::BadUserNamePassword,
    );
    let (checked, (tls, _)) = timeout(WAIT, async {
        tokio::join!(probe(target(&address), &trust), peer)
    })
    .await
    .unwrap();
    // The fixture read the code, so the leaf was accepted; its refusal is all that is left.
    assert_eq!(checked, Err(ProbeError::BadToken));
    assert_eq!(
        tls.get_ref().1.protocol_version(),
        Some(rustls::ProtocolVersion::TLSv1_3)
    );
}

#[tokio::test]
async fn mqtt_reconnect_refuses_the_wrong_certificate_then_accepts_normal_renewal() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let target = target(&address);
    let mut live = Live::new(trust());
    timeout(WAIT, async {
        let (status, peer) = tokio::join!(live.status(target), mqtt_peer(&listener));
        assert!(status.is_ok());
        drop(peer);
        while live.link.as_ref().is_some_and(super::Link::is_alive) {
            tokio::task::yield_now().await;
        }

        let (status, ()) = tokio::join!(live.status(target), rejected(&listener, acceptor(OTHER)));
        assert!(matches!(status, Err(StatusError::BambuCertificate)));
        let (control, ()) = tokio::join!(
            live.refresh_before_control(target),
            rejected(&listener, acceptor(OTHER))
        );
        assert_eq!(control, Err(ControlError::BambuCertificate));

        let (status, _peer) = tokio::join!(live.status(target), mqtt_peer(&listener));
        assert!(status.is_ok());
    })
    .await
    .unwrap();
}

/// The module the FTPS warning is logged from.
const FTPS_TARGET: &str = concat!(env!("CARGO_CRATE_NAME"), "::printers::bambu::ftps");

struct FtpsWarning(Arc<AtomicBool>);

impl<S: tracing::Subscriber> Layer<S> for FtpsWarning {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        let metadata = event.metadata();
        if *metadata.level() != tracing::Level::WARN || metadata.target() != FTPS_TARGET {
            return;
        }
        event.record(
            &mut |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
                let text = format!("{value:?}");
                assert!(!text.contains(CODE), "FTPS warning exposed the access code");
                if field.name() == "message" {
                    assert_eq!(text, "Bambu FTPS certificate could not be verified");
                    self.0.store(true, Ordering::Relaxed);
                }
            },
        );
    }
}

async fn open_files_and_capture_warning(
    listener: &TcpListener,
    peer: impl Future<Output = ()>,
) -> (Option<ftps::Files>, bool) {
    let port = listener.local_addr().unwrap().port();
    let warned = Arc::new(AtomicBool::new(false));
    let subscriber = tracing_subscriber::registry().with(FtpsWarning(warned.clone()));
    let trust = trust();
    let (files, ()) = timeout(WAIT, async {
        tokio::join!(ftps::Files::open(target("127.0.0.1"), &trust, port), peer)
    })
    .with_subscriber(subscriber)
    .await
    .unwrap();
    (files, warned.load(Ordering::Relaxed))
}

#[tokio::test]
async fn ftps_does_not_send_user_or_pass_when_the_control_handshake_is_rejected() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (files, warned) =
        open_files_and_capture_warning(&listener, rejected(&listener, acceptor(OTHER))).await;
    assert!(files.is_none());
    assert!(warned);
}

#[tokio::test]
async fn ftps_disconnect_during_tls_does_not_warn_about_the_certificate() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (files, warned) = open_files_and_capture_warning(&listener, async {
        let (mut tcp, _) = listener.accept().await.unwrap();
        // Let the client start TLS, then close before presenting any certificate.
        assert_ne!(tcp.read(&mut [0; 512]).await.unwrap(), 0);
        tcp.shutdown().await.unwrap();
    })
    .await;
    assert!(files.is_none());
    assert!(!warned);
}

type FilesPeer = BufReader<TlsStream<TcpStream>>;

async fn reply(stream: &mut FilesPeer, command: &str, response: &str) {
    let mut line = String::new();
    stream.read_line(&mut line).await.unwrap();
    assert_eq!(line, format!("{command}\r\n"));
    stream
        .get_mut()
        .write_all(format!("{response}\r\n").as_bytes())
        .await
        .unwrap();
}

async fn signed_in_files() -> (ftps::Files, FilesPeer) {
    let control = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = control.local_addr().unwrap().port();
    let trust = trust();
    let tls = acceptor(SERIAL);
    let (files, peer) = tokio::join!(
        ftps::Files::open(target("127.0.0.1"), &trust, port),
        files_peer(&control, &tls)
    );
    (files.expect("trusted control channel must sign in"), peer)
}

async fn files_peer(control: &TcpListener, tls: &TlsAcceptor) -> FilesPeer {
    let (tcp, _) = control.accept().await.unwrap();
    let mut stream = BufReader::new(tls.accept(tcp).await.unwrap());
    stream
        .get_mut()
        .write_all(b"220 Bambu FTP\r\n")
        .await
        .unwrap();
    reply(&mut stream, "USER bblp", "331 password").await;
    reply(&mut stream, &format!("PASS {CODE}"), "230 signed in").await;
    reply(&mut stream, "PBSZ 0", "200 ok").await;
    reply(&mut stream, "PROT P", "200 ok").await;
    reply(&mut stream, "TYPE I", "200 ok").await;
    stream
}

async fn passive(peer: &mut FilesPeer, data: &TcpListener, code: u16) {
    let port = data.local_addr().unwrap().port();
    let address = format!("{code} (10,9,9,9,{},{})", port / 256, port % 256);
    reply(peer, "PASV", &address).await;
}

#[tokio::test]
async fn ftps_rejects_a_data_peer_with_a_different_serial() {
    let data = TcpListener::bind("127.0.0.1:0").await.unwrap();
    timeout(WAIT, async {
        let (mut files, mut peer) = signed_in_files().await;
        let (bytes, ()) = tokio::join!(files.read("/file", 0, 8), async {
            passive(&mut peer, &data, 227).await;
            reply(&mut peer, "REST 0", "350 restarting").await;
            reply(&mut peer, "RETR /file", "150 sending").await;
            // A different session cache forces a full handshake on the data channel.
            rejected(&data, acceptor(OTHER)).await;
        });
        assert!(bytes.is_none());
    })
    .await
    .unwrap();
}
