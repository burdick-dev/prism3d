//! Each fake issuer has its own loopback address and trust anchor.

use std::net::{Ipv4Addr, SocketAddr};

use axum::{Router, serve::Listener};
use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsAcceptor, server::TlsStream};

pub async fn serve(router: Router) -> (SocketAddr, reqwest::Certificate) {
    let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let address = tcp.local_addr().unwrap();
    let key = rcgen::generate_simple_self_signed(vec![address.ip().to_string()]).unwrap();
    let cert = key.cert.der().clone();
    let root = reqwest::Certificate::from_der(&cert).unwrap();
    let private = PrivatePkcs8KeyDer::from(key.signing_key.serialize_der());
    // Workspace builds enable two providers. Select ring until prism3d switches to AWS-LC.
    #[expect(deprecated, reason = "ring lacks post-quantum exchange; loopback only")]
    let provider = rustls::crypto::ring::default_provider();
    let config = ServerConfig::builder_with_provider(provider.into())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert], private.into())
        .unwrap();
    let listener = TlsListener {
        tcp,
        tls: TlsAcceptor::from(std::sync::Arc::new(config)),
    };
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (address, root)
}

struct TlsListener {
    tcp: TcpListener,
    tls: TlsAcceptor,
}

impl Listener for TlsListener {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (stream, peer) = Listener::accept(&mut self.tcp).await;
            if let Ok(stream) = self.tls.accept(stream).await {
                return (stream, peer);
            }
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        self.tcp.local_addr()
    }
}
